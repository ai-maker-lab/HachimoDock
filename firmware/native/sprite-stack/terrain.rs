//! Draw a bounded repeating height field with Mirui's TerrainView.
use alloc::boxed::Box;
use core::{ptr, slice};
use mirui::types::{Fixed, Fixed64};
use mirui_sprite_stack::raster::{
    Frame, Projection, RollMapping, Workspace,
    terrain::{TerrainColumn, TerrainRow, TerrainSurface, TerrainView},
};

use super::scene::{self, Assets, Decoration, Request};

const PANEL_WIDTH: usize = 640;
const PANEL_HEIGHT: usize = 480;
const MID_WIDTH: usize = 240;
const PIVOT: Fixed = Fixed::from_int(82);
const PALETTE_LEN: usize = 17;
const PLANE_BYTES: usize = 4096;
const CLOUD_BYTES: usize = 1024;

#[repr(C)]
pub(super) struct Terrain {
    planes: u32,
    palette: u32,
    camera_x_q8: i32,
    camera_y_q8: i32,
    altitude_q8: i32,
    pub(super) sin_yaw_q12: i32,
    cos_yaw_q12: i32,
    sin_roll_q12: i32,
    cos_roll_q12: i32,
    scale_q8: i32,
    pub(super) perspective_q16: i32,
    slope_q8: i32,
    center_x_q8: i32,
    center_y_q8: i32,
}

struct Scratch {
    storage: Option<(Frame, Workspace)>,
    geometry: super::GeometryScratch,
}

impl Scratch {
    fn ensure(
        &mut self,
        extent: [usize; 2],
        mapping_size: [usize; 2],
        rolled: bool,
    ) -> Option<(&mut Frame, &mut Workspace, &mut super::GeometryScratch)> {
        let fits = self.storage.as_ref().is_some_and(|(frame, _)| {
            extent[0] <= frame.width && extent[0] * extent[1] <= frame.width * frame.height
        });
        if !fits {
            let (cur_w, cur_h) = self.storage.as_ref().map_or((0, 0), |(f, _)| (f.width, f.height));
            // Drop the old workspace before allocating a larger one so peak PSRAM never doubles.
            self.storage = None;
            let want = if rolled { mapping_size } else { extent };
            let mut size = [want[0].max(cur_w), want[1].max(cur_h)];
            loop {
                if let (Ok(frame), Ok(workspace)) = (Frame::new(size[0], size[1]), Workspace::new(size[0], size[1])) {
                    self.storage = Some((frame, workspace));
                    break;
                }
                if size == extent { break; }
                size = extent;
            }
        }
        let geometry = &mut self.geometry;
        self.storage.as_mut().map(|(frame, workspace)| (frame, workspace, geometry))
    }
}

struct Landscape<'a> {
    planes: &'a [u8],
    palette: [[u32; 2]; PALETTE_LEN],
    fog: u8,
    clouds: bool,
    fog_theme: Option<scene::Fog>,
    distance_fog: u32,
    grain_shift: u32,
}

fn color(rgb: [u8; 3]) -> u32 {
    u32::from_le_bytes([rgb[0], rgb[1], rgb[2], 255])
}

impl TerrainSurface for Landscape<'_> {
    type Sample = usize;

    fn begin_row(&mut self, row: TerrainRow) {
        self.distance_fog = self.fog_theme.map_or(0, |fog| fog.at(row.depth));
        self.grain_shift = if row.pixel_width > Fixed::from_int(4) { 4 } else { 2 };
        self.fog = ((row.depth.to_int() - 255) / 4).clamp(0, 116) as u8;
        self.clouds = row.depth > Fixed::from_int(76) && row.depth < Fixed::from_int(520);
    }

    #[inline]
    fn height_at(&self, position: [Fixed; 2]) -> Option<(Fixed, usize)> {
        let [x, y] = position.map(Fixed::to_int);
        let index = (((y >> 4 & 63) << 6) + (x >> 4 & 63)) as usize;
        Some((Fixed::from_int(i32::from(self.planes[index].min(63))), index))
    }

    #[inline]
    fn colors(&self, position: [Fixed; 2], height: Fixed, index: usize) -> [u32; 2] {
        let material = usize::from(self.planes[PLANE_BYTES + index]).min(PALETTE_LEN - 1);
        let colors = self.palette[material];
        if self.fog_theme.is_none() { return colors; }
        let [x, y] = position.map(Fixed::to_int);
        let east = (index & !63) | ((index + 1) & 63);
        let north = (index + PLANE_BYTES - 64) & (PLANE_BYTES - 1);
        let next_x = i32::from(self.planes[east].min(63));
        let next_y = i32::from(self.planes[north].min(63));
        let incline = (height.to_int() * 2 - next_x - next_y).clamp(-14, 14);
        let aggregate = scene::grain(x >> self.grain_shift, y >> self.grain_shift) as i32;
        let light = (215 + incline * 2 + aggregate).clamp(170, 256);
        [scene::modulate(colors[0], light as u32),
         scene::modulate(colors[1], (light - (height.to_int() & 3) * 7) as u32)]
    }

    #[inline]
    fn shade(&self, packed: u32) -> u32 {
        if let Some(theme) = self.fog_theme { return theme.shade(packed, self.distance_fog); }
        let fog = u32::from(self.fog);
        if fog == 0 { return packed; }
        const HAZE: u32 = u32::from_le_bytes([147, 181, 224, 0]);
        const RB: u32 = 0x00ff_00ff;
        const G: u32 = 0x0000_ff00;
        let shade = 256 - fog;
        let rb = (((packed & RB) * shade + (HAZE & RB) * fog) >> 8) & RB;
        let g = (((packed & G) * shade + (HAZE & G) * fog) >> 8) & G;
        0xff00_0000 | rb | g
    }

    fn overlay(&self, position: [Fixed; 2], column: &mut TerrainColumn<'_, '_, '_>) {
        if !self.clouds { return; }
        let [x, y] = position.map(Fixed::to_int);
        let sample = (((y >> 4 & 31) << 5) + (x >> 4 & 31)) as usize;
        let density = self.planes[PLANE_BYTES * 2 + sample] & 15;
        if density > 2 {
            column.slab(
                Fixed::from_int(40 + i32::from(density)), Fixed::ONE,
                self.shade(0xfffae8d8), self.shade(0xffd7c4ad),
                core::iter::empty(),
            );
        }
    }
}

#[unsafe(no_mangle)]
extern "C" fn pet_terrain_create_native() -> *mut Scratch {
    let Some(geometry) = super::GeometryScratch::new() else { return ptr::null_mut() };
    Box::into_raw(Box::new(Scratch { storage: None, geometry }))
}

#[unsafe(no_mangle)]
unsafe extern "C" fn pet_terrain_destroy(context: *mut Scratch) {
    if !context.is_null() {
        drop(unsafe { Box::from_raw(context) });
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn pet_terrain_render(
    context: *mut Scratch, terrain: *const Terrain, planes: *const u8,
    palette: *const u8, screen: *mut u16,
) -> i32 {
    unsafe { pet_world_render(context, terrain, planes, palette, ptr::null(), 0, screen, ptr::null_mut()) }
}

#[cfg(target_os = "none")]
fn tick_us() -> u32 {
    unsafe extern "C" { fn pet_world_tick_us() -> u32; }
    unsafe { pet_world_tick_us() }
}

#[cfg(not(target_os = "none"))]
fn tick_us() -> u32 { 0 }

struct Resolve {
    // The inverse roll transform in the same Q8 precision as RollMapping.
    x: i32, y: i32, cos: i32, sin: i32,
    bounds: [i32; 4],
    rolled: bool,
}

impl Resolve {
    fn new(mapping: &RollMapping, roll: [i32; 2], [width, height]: [usize; 2], pivot: Fixed) -> Option<Self> {
        let mut resolve = Self {
            x: 128, y: 128, cos: 256, sin: 0,
            bounds: mapping.bounds,
            rolled: mapping.rolled,
        };
        if mapping.rolled {
            let [sin, cos] = [-roll[0] / 16, roll[1] / 16];
            let half = mapping.size[0] as i32 / 2 * 256 + 128;
            let cx = width as i32 / 2;
            let cy_q8 = (pivot * 256).to_int();
            resolve.x = half - cos * cx + ((sin * cy_q8) >> 8);
            resolve.y = half - sin * cx - ((cos * cy_q8) >> 8);
            resolve.cos = cos;
            resolve.sin = sin;
            let mut bounds = [i32::MAX, i32::MAX, i32::MIN, i32::MIN];
            for y in [0, height as i32 - 1] {
                for x in [0, width as i32 - 1] {
                    let sx = (resolve.x + cos * x - sin * y) >> 8;
                    let sy = (resolve.y + sin * x + cos * y) >> 8;
                    bounds[0] = bounds[0].min(sx);
                    bounds[1] = bounds[1].min(sy);
                    bounds[2] = bounds[2].max(sx + 1);
                    bounds[3] = bounds[3].max(sy + 1);
                }
            }
            if bounds[0] < 0 || bounds[1] < 0 ||
                bounds[2] > mapping.size[0] as i32 || bounds[3] > mapping.size[1] as i32
            { return None; }
            resolve.bounds = bounds;
        }
        Some(resolve)
    }

    fn write(&self, source: &[[u8; 4]], output: &mut [u16], pitch: usize, width: usize) {
        let [left, top, right, bottom] = self.bounds;
        let height = width * 3 / 4;
        if output.len() < PANEL_WIDTH * PANEL_HEIGHT
            || source.len() < (right - left) as usize * (bottom - top) as usize
        { return; }
        let out_ptr = output.as_mut_ptr();
        if !self.rolled && width == PANEL_WIDTH {
            for i in 0..PANEL_WIDTH * PANEL_HEIGHT {
                // Length checked above; sequential stream avoids per-pixel bounds checks.
                unsafe { *out_ptr.add(i) = rgb565(*source.get_unchecked(i)); }
            }
            return;
        }
        let mut base_x = self.x - left * 256;
        let mut base_y = self.y - top * 256;
        let mut line = [0u16; 320];
        let mut out_y = 0usize;
        for row in 0..height {
            let dst_line: *mut u16 = if width == PANEL_WIDTH {
                unsafe { out_ptr.add(out_y * PANEL_WIDTH) }
            } else {
                line.as_mut_ptr()
            };
            if !self.rolled {
                let src_base = row * width;
                for col in 0..width {
                    unsafe { *dst_line.add(col) = rgb565(*source.get_unchecked(src_base + col)); }
                }
            } else {
                let (mut x, mut y) = (base_x, base_y);
                for col in 0..width {
                    // Affine extrema occur at the four corners validated by Resolve::new.
                    let index = (y >> 8) as usize * pitch + (x >> 8) as usize;
                    unsafe { *dst_line.add(col) = rgb565(*source.get_unchecked(index)); }
                    x += self.cos;
                    y += self.sin;
                }
                base_x -= self.sin;
                base_y += self.cos;
            }
            if width == PANEL_WIDTH {
                out_y += 1;
                continue;
            }
            let first_ptr = unsafe { out_ptr.add(out_y * PANEL_WIDTH) };
            let line_ptr = line.as_ptr();
            let repeats = match width {
                160 => {
                    for i in 0..160 {
                        // 160 * 4 == PANEL_WIDTH (640).
                        unsafe {
                            let c = *line_ptr.add(i);
                            let d = first_ptr.add(i * 4);
                            *d = c; *d.add(1) = c; *d.add(2) = c; *d.add(3) = c;
                        }
                    }
                    4
                }
                MID_WIDTH => {
                    // Pixel-centred 8/3× scaling: three samples occupy 3, 2 and 3 pixels (80 * 8 == 640).
                    for i in 0..80 {
                        unsafe {
                            let s = line_ptr.add(i * 3);
                            let (p0, p1, p2) = (*s, *s.add(1), *s.add(2));
                            let d = first_ptr.add(i * 8);
                            *d = p0; *d.add(1) = p0; *d.add(2) = p0;
                            *d.add(3) = p1; *d.add(4) = p1;
                            *d.add(5) = p2; *d.add(6) = p2; *d.add(7) = p2;
                        }
                    }
                    [3, 2, 3][row % 3]
                }
                _ => {
                    for i in 0..320 {
                        // 320 * 2 == PANEL_WIDTH (640).
                        unsafe {
                            let c = *line_ptr.add(i);
                            let d = first_ptr.add(i * 2);
                            *d = c; *d.add(1) = c;
                        }
                    }
                    2
                }
            };
            for r in 1..repeats {
                unsafe { ptr::copy_nonoverlapping(first_ptr, out_ptr.add((out_y + r) * PANEL_WIDTH), PANEL_WIDTH); }
            }
            out_y += repeats;
        }
    }
}

#[inline(always)]
pub(super) fn rgb565(pixel: [u8; 4]) -> u16 {
    let p = u32::from_le_bytes(pixel);
    (((p & 0xf8) << 8) | ((p >> 5) & 0x07e0) | ((p >> 19) & 0x1f)) as u16
}

#[unsafe(no_mangle)]
unsafe extern "C" fn pet_world_render(
    context: *mut Scratch, terrain: *const Terrain, planes: *const u8,
    palette: *const u8, objects: *const super::Object, count: usize,
    screen: *mut u16, timing_us: *mut [u32; 3],
) -> i32 {
    unsafe { render(context, terrain, planes, palette, objects, count, screen, timing_us, None, PANEL_WIDTH) }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn pet_scene_render(
    context: *mut Scratch, request: *const Request, assets: *const Assets,
    objects: *const super::Object, screen: *mut u16, timing_us: *mut [u32; 3], render_width: u32,
) -> i32 {
    let (Some(request), Some(assets)) = (unsafe { request.as_ref() }, unsafe { assets.as_ref() })
    else { return -1 };
    let Some(decoration) = (unsafe { Decoration::new(request, assets) }) else { return -1 };
    let width = render_width as usize;
    if !matches!(width, 160 | MID_WIDTH | 320 | PANEL_WIDTH) { return -1; }
    unsafe { render(context, &request.terrain, assets.planes, assets.terrain_palette,
                    objects, request.count as usize, screen, timing_us, Some(&decoration), width) }
}

unsafe fn render(
    context: *mut Scratch, terrain: *const Terrain, planes: *const u8,
    palette: *const u8, objects: *const super::Object, count: usize,
    screen: *mut u16, timing_us: *mut [u32; 3], decoration: Option<&Decoration<'_>>,
    width: usize,
) -> i32 {
    let (Some(context), Some(terrain)) = (unsafe { context.as_mut() }, unsafe { terrain.as_ref() })
    else { return -1 };
    let mode = decoration.map_or(scene::HEIGHT_FIELD, Decoration::mode);
    let max_stacks = if decoration.is_some() { scene::STACKS } else { super::MAX_OBJECTS };
    let camera_range = if mode == scene::OPEN_SPACE {
        -scene::SPACE_LIMIT_Q8..=scene::SPACE_LIMIT_Q8
    } else { 0..=262143 };
    if (mode == scene::HEIGHT_FIELD && (planes.is_null() || palette.is_null())) || screen.is_null()
        || count > max_stacks || (count != 0 && objects.is_null())
        || !camera_range.contains(&terrain.camera_x_q8) || !camera_range.contains(&terrain.camera_y_q8)
        || !(0..=131072).contains(&terrain.altitude_q8)
        || !(128..=4096).contains(&terrain.scale_q8) || !(0..=8192).contains(&terrain.perspective_q16)
        || !(-512..=512).contains(&terrain.slope_q8)
        || !(-81920..=163840).contains(&terrain.center_x_q8)
        || !(-61440..=122880).contains(&terrain.center_y_q8)
    { return -1; }
    let yaw = [terrain.sin_yaw_q12, terrain.cos_yaw_q12];
    let roll = [terrain.sin_roll_q12, terrain.cos_roll_q12];
    if yaw.into_iter().chain(roll).any(|n| !(-4096..=4096).contains(&n)) { return -1; }
    let from_q12 = |n| Fixed::from_ratio(n, 4096);
    let [sine, cosine] = roll.map(from_q12);
    let rotation = (roll != [0, 4096]).then_some((-sine, cosine));
    let size = [width, width * 3 / 4];
    // Camera values in the v1 wire format use half-screen (320×240) units.
    let projected = |value: Fixed| value * (width as i32 / 80) / 4;
    let pivot = projected(PIVOT);
    let mapping = RollMapping::new(size, pivot, rotation);
    let Some(resolve) = Resolve::new(&mapping, roll, size, pivot) else { return -1 };
    let [left, top, right, bottom] = resolve.bounds;
    let extent = [(right - left) as usize, (bottom - top) as usize];
    if extent.contains(&0) { return -1; }
    let Some((frame, workspace, geometry)) = context.ensure(extent, mapping.size, mapping.rolled) else { return -3 };
    let q = super::q8;
    let perspective = Fixed64::from_ratio(i64::from(terrain.perspective_q16), 65536);
    let projection = Projection {
        scale: projected(q(terrain.scale_q8)), perspective, slope: q(terrain.slope_q8),
        center: mapping.projection_center([terrain.center_x_q8, terrain.center_y_q8].map(|n| projected(q(n)))),
    };
    let [sin, cos] = yaw.map(from_q12);
    let view = TerrainView {
        projection, origin: [q(terrain.camera_x_q8), q(terrain.camera_y_q8)],
        altitude: q(terrain.altitude_q8), yaw: (sin, cos),
        heights: [Fixed::ZERO, Fixed::from_int(63)],
        depth: [Fixed::from_int(-380), Fixed::from_int(760)],
    };
    let mut landscape = (mode == scene::HEIGHT_FIELD).then(|| {
        let raw_palette = unsafe { &*palette.cast::<[[u8; 3]; PALETTE_LEN]>() };
        let mut pal = [[0u32; 2]; PALETTE_LEN];
        for i in 0..PALETTE_LEN {
            let top = raw_palette[i];
            let wall = if i < 4 { top } else { top.map(|n| n - n / 5) };
            pal[i] = [color(top), color(wall)];
        }
        Landscape {
            planes: unsafe { slice::from_raw_parts(planes, PLANE_BYTES * 2 + CLOUD_BYTES) },
            palette: pal,
            fog: 0, clouds: false, fog_theme: decoration.map(|scene| scene.fog), distance_fog: 0, grain_shift: 2,
        }
    });
    let horizon = if perspective.is_zero() { 0 } else {
        (projection.center[1] - projection.divide_perspective(projection.scale * projection.slope)).to_int()
    };
    let sky = |row: i32| {
        let shade = ((row - horizon) / 2 + 84).clamp(0, 100) as u8;
        color([106 + shade, 151 + shade / 2 + shade / 6, 228 + shade / 4])
    };
    let objects = if count == 0 { &[] } else { unsafe { slice::from_raw_parts(objects, count) } };
    let start = tick_us();
    let mut ground_done = 0;
    let rendered = workspace.with_extent(
        frame, extent, mapping.size, [left, top], resolve.bounds,
        |tile| {
            tile.clear_depth();
            if let Some(landscape) = landscape.as_mut() {
                view.draw(tile, landscape);
            }
            if let Some(decoration) = decoration {
                if mode == scene::WALLS {
                    decoration.walls(tile, &projection, resolve.bounds, view.origin, [sin, cos], view.altitude);
                    decoration.wall_planes(tile, &projection, view.origin, [sin, cos], view.altitude);
                } else {
                    if mode == scene::OPEN_SPACE {
                        let camera = [terrain.camera_x_q8, terrain.camera_y_q8, terrain.altitude_q8];
                        decoration.space_stars(tile, &projection, horizon, camera, yaw);
                    }
                    tile.paint_background(
                        |_, _| (),
                        |_, row| decoration.background_row(row, horizon),
                        |_, row, x, _| decoration.background_pixel(x, *row),
                    );
                }
                ground_done = tick_us();
                decoration.billboards(tile, &projection, resolve.bounds);
                let budget_multiplier = match width { 160 => 1, MID_WIDTH => 3, _ => 5 };
                super::draw_objects_shaded(tile, geometry, objects, &projection,
                    Some(decoration.fog), super::solid::MAX_FACE_PIXELS * budget_multiplier)
            } else {
                tile.paint_background(|_, _| (), |_, row| sky(row), |_, color, _, _| *color);
                ground_done = tick_us();
                super::draw_objects(tile, geometry, objects, &projection)
            }
        },
    );
    if rendered.is_none() { return -1; }
    let models_done = tick_us();
    let Ok(pixels) = frame.texture.read_pixels() else { return -1 };
    let source = &pixels.bytes().as_chunks::<4>().0[..extent[0] * extent[1]];
    let output = unsafe { slice::from_raw_parts_mut(screen, PANEL_WIDTH * PANEL_HEIGHT) };
    resolve.write(source, output, extent[0], width);
    if let Some(timing) = unsafe { timing_us.as_mut() } {
        *timing = [ground_done.wrapping_sub(start), models_done.wrapping_sub(ground_done), tick_us().wrapping_sub(models_done)];
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    fn reference_rgb565(pixel: [u8; 4]) -> u16 {
        (u16::from(pixel[0] & 248) << 8) | (u16::from(pixel[1] & 252) << 3) | u16::from(pixel[2] >> 3)
    }

    fn reference_write(resolve: &Resolve, source: &[[u8; 4]], output: &mut [u16], pitch: usize, width: usize) {
        let [left, top, _, _] = resolve.bounds;
        let mut base_x = resolve.x - left * 256;
        let mut base_y = resolve.y - top * 256;
        let height = width * 3 / 4;
        let mut dst = output;
        for row in 0..height {
            let repeats = match width { 160 => 4, MID_WIDTH => [3, 2, 3][row % 3], 320 => 2, _ => 1 };
            let (rows, rest) = dst.split_at_mut(PANEL_WIDTH * repeats);
            let (first, copies) = rows.split_at_mut(PANEL_WIDTH);
            let (mut x, mut y) = (base_x, base_y);
            if width == MID_WIDTH {
                for block in first.chunks_exact_mut(8) {
                    let (l, r) = block.split_at_mut(3);
                    let (m, rt) = r.split_at_mut(2);
                    for span in [l, m, rt] {
                        span.fill(reference_rgb565(source[(y >> 8) as usize * pitch + (x >> 8) as usize]));
                        x += resolve.cos;
                        y += resolve.sin;
                    }
                }
            } else {
                let upscale = PANEL_WIDTH / width;
                for block in first.chunks_exact_mut(upscale) {
                    block.fill(reference_rgb565(source[(y >> 8) as usize * pitch + (x >> 8) as usize]));
                    x += resolve.cos;
                    y += resolve.sin;
                }
            }
            for copy in copies.chunks_exact_mut(PANEL_WIDTH) {
                copy.copy_from_slice(first);
            }
            dst = rest;
            base_x -= resolve.sin;
            base_y += resolve.cos;
        }
    }

    #[test]
    fn rgb565_matches_byte_reference_for_all_channel_patterns() {
        for r in (0u8..=255).step_by(3) {
            for g in (0u8..=255).step_by(5) {
                for b in (0u8..=255).step_by(7) {
                    let px = [r, g, b, 0xaa];
                    assert_eq!(rgb565(px), reference_rgb565(px), "pixel={px:?}");
                }
            }
        }
    }

    #[test]
    fn resolve_unrolled_and_rolled_match_reference_at_every_resolution() {
        let angles_deg = [0.0f64, 15.0, 30.0, 37.0, 45.0, 90.0, 123.0, 180.0, 217.0, 270.0, 330.0];
        let mut fast = vec![0u16; PANEL_WIDTH * PANEL_HEIGHT];
        let mut expected = vec![0u16; PANEL_WIDTH * PANEL_HEIGHT];

        for width in [160usize, MID_WIDTH, 320, PANEL_WIDTH] {
            let size = [width, width * 3 / 4];
            let pivot = PIVOT * (width as i32 / 80) / 4;
            for &deg in &angles_deg {
                let rad = deg.to_radians();
                let roll = if deg == 0.0 {
                    [0, 4096]
                } else {
                    [(rad.sin() * 4096.0).round() as i32, (rad.cos() * 4096.0).round() as i32]
                };
                let from_q12 = |n| Fixed::from_ratio(n, 4096);
                let [sine, cosine] = roll.map(from_q12);
                let rotation = (roll != [0, 4096]).then_some((-sine, cosine));
                let mapping = RollMapping::new(size, pivot, rotation);
                let resolve = Resolve::new(&mapping, roll, size, pivot)
                    .unwrap_or_else(|| panic!("Resolve::new failed for width={width} deg={deg}"));
                let [l, t, r, b] = resolve.bounds;
                let extent = [(r - l) as usize, (b - t) as usize];
                let source: alloc::vec::Vec<[u8; 4]> = (0..extent[0] * extent[1])
                    .map(|i| [(i * 37) as u8, (i * 73) as u8, (i * 19) as u8, 255])
                    .collect();
                fast.fill(0);
                expected.fill(0);
                resolve.write(&source, &mut fast, extent[0], width);
                reference_write(&resolve, &source, &mut expected, extent[0], width);
                assert_eq!(fast, expected, "mismatch at width={width} deg={deg}");
            }
        }
    }

    #[test]
    fn scratch_allocates_lazily_and_stabilizes_rolled_buffers() {
        let context = pet_terrain_create_native();
        assert!(!context.is_null());
        let scratch = unsafe { &mut *context };
        assert!(scratch.storage.is_none());

        // 160x120 unrolled allocates only 160x120 (16x less than 640x480).
        {
            let (frame, _, _) = scratch.ensure([160, 120], [160, 120], false).unwrap();
            assert_eq!((frame.width, frame.height), (160, 120));
        }
        // Rolling at 160x120 pre-sizes to mapping.size once and never grows again across angles.
        {
            let (frame, _, _) = scratch.ensure([200, 180], [230, 230], true).unwrap();
            assert_eq!((frame.width, frame.height), (230, 230));
        }
        let ptr_before = scratch.storage.as_ref().unwrap().0.width;
        {
            let (frame, _, _) = scratch.ensure([190, 210], [230, 230], true).unwrap();
            assert_eq!(frame.width, ptr_before);
        }
        // Switching up to 640x480 grows smoothly.
        {
            let (frame, _, _) = scratch.ensure([640, 480], [640, 480], false).unwrap();
            assert_eq!((frame.width, frame.height), (640, 480));
        }
        unsafe { pet_terrain_destroy(context) };
    }

    #[test]
    fn pet_scene_render_honors_all_four_resolutions_and_rejects_invalid_widths() {
        let context = pet_terrain_create_native();
        assert!(!context.is_null());
        let palette = [[0u8; 4]; 16];
        let mut request = Request {
            terrain: Terrain {
                planes: 0, palette: 0, camera_x_q8: 0, camera_y_q8: 0, altitude_q8: 0,
                sin_yaw_q12: 0, cos_yaw_q12: 4096, sin_roll_q12: 0, cos_roll_q12: 4096,
                scale_q8: 256, perspective_q16: 1024, slope_q8: 0,
                center_x_q8: 160 * 256, center_y_q8: 120 * 256,
            },
            mode: scene::OPEN_SPACE, map: 42, map_width: 0, map_height: 0,
            art: 0, art_count: 0, palette: 0, billboards: 0, billboard_count: 0,
            instances: 0, count: 0, sky_rgb: 0x102040, ground_rgb: 0, fog_rgb: 0x6080a0,
            fog_start_q8: 0, fog_end_q8: 262144, flags: 1,
        };
        let assets = Assets {
            planes: ptr::null(), terrain_palette: ptr::null(), map: ptr::null(),
            art: ptr::null(), palette: palette.as_ptr(), billboards: ptr::null(),
        };
        let mut screen = vec![0u16; PANEL_WIDTH * PANEL_HEIGHT];
        for bad in [0u32, 80, 120, 200, 480, 1280] {
            let rc = unsafe {
                pet_scene_render(context, &request, &assets, ptr::null(), screen.as_mut_ptr(), ptr::null_mut(), bad)
            };
            assert_eq!(rc, -1, "width {bad} must be rejected");
        }
        let mut frames = alloc::vec::Vec::new();
        for &w in &[160u32, 240, 320, 640] {
            let rc = unsafe {
                pet_scene_render(context, &request, &assets, ptr::null(), screen.as_mut_ptr(), ptr::null_mut(), w)
            };
            assert_eq!(rc, 0, "unrolled width {w} failed");
            frames.push(screen.clone());
        }
        assert_ne!(frames[0], frames[3], "160x120 and 640x480 must produce distinct output");
        assert_ne!(frames[1], frames[3], "240x180 and 640x480 must produce distinct output");
        assert_ne!(frames[2], frames[3], "320x240 and 640x480 must produce distinct output");

        // Rolled path across all 4 resolutions.
        request.terrain.sin_roll_q12 = 2048;
        request.terrain.cos_roll_q12 = 3547;
        for &w in &[640u32, 320, 240, 160] {
            let rc = unsafe {
                pet_scene_render(context, &request, &assets, ptr::null(), screen.as_mut_ptr(), ptr::null_mut(), w)
            };
            assert_eq!(rc, 0, "rolled width {w} failed");
        }
        unsafe { pet_terrain_destroy(context) };
    }
}
