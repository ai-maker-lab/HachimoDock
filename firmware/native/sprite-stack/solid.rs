//! Orthographic voxel faces for opted-in SSK1 models.

use alloc::vec::Vec;
use core::array;
use mirui::types::Fixed;
use mirui_sprite_stack::raster::{Projection, SceneCanvas};

use super::{Model, Object, q8, scene};

// The unused final palette entry keeps the existing SSK1 layout readable by
// thin-slice hosts. No cell refers to this entry.
pub(super) const PALETTE_TAG: [u8; 4] = *b"VOX\0";
pub(super) const MAX_FACE_PIXELS: usize = 196_608;
type Point = [i32; 3];

fn add(a: Point, b: Point) -> Point {
    array::from_fn(|i| a[i] + b[i])
}

#[inline(never)]
fn pixel_axis(camera: &Projection, [right, depth, up]: [Fixed; 3]) -> Point {
    [
        ((camera.scale * right).to_f32() * 256.0) as i32,
        (-(camera.scale * (up + camera.slope * depth)).to_f32() * 256.0) as i32,
        (depth.to_f32() * 256.0) as i32,
    ]
}

fn voxel_anchor(camera: &Projection, origin: [Fixed; 3], vectors: [[Fixed; 3]; 3],
                steps: [Point; 3], pivot: Point) -> Point {
    let corners = pivot.map(|p| -p - 128);
    let fraction = corners.map(|p| q8(p.rem_euclid(256)));
    let origin = array::from_fn(|i| origin[i] + (0..3).fold(Fixed::ZERO, |sum, axis| {
        sum + vectors[axis][i] * fraction[axis]
    }));
    let mut anchor = pixel_axis(camera, origin);
    anchor[0] += (camera.center[0].to_f32() * 256.0) as i32;
    anchor[1] += (camera.center[1].to_f32() * 256.0) as i32;

    // Integer pivot shifts must use the same projected steps as cell indices.
    // Adjacent chunks then submit identical vertices along their shared edge.
    for (axis, offset) in corners.into_iter().enumerate() {
        for (coord, step) in anchor.iter_mut().zip(steps[axis]) {
            *coord += step * offset.div_euclid(256);
        }
    }
    anchor
}

fn cross(a: Point, b: Point) -> i64 {
    i64::from(a[0]) * i64::from(b[1]) - i64::from(a[1]) * i64::from(b[0])
}

struct Face {
    axis: usize,
    far_index: bool,
    a: Point,
    b: Point,
    area: i64,
    lower: [i32; 2],
    upper: [i32; 2],
}

impl Face {
    #[inline(never)]
    fn new(axis: usize, steps: [Point; 3]) -> Option<Self> {
        let normal = steps[axis];
        let mut a = steps[(axis + 1) % 3];
        let mut b = steps[(axis + 2) % 3];
        if cross(a, b) < 0 {
            core::mem::swap(&mut a, &mut b);
        }
        let area = cross(a, b);
        if area == 0 {
            return None;
        }
        let depth_delta = i64::from(normal[2]) * area
            - i64::from(a[2]) * cross(normal, b)
            - i64::from(b[2]) * cross(a, normal);
        if depth_delta == 0 {
            return None;
        }
        Some(Self {
            axis, far_index: depth_delta < 0, a, b, area,
            lower: array::from_fn(|i| a[i].min(0) + b[i].min(0)),
            upper: array::from_fn(|i| a[i].max(0) + b[i].max(0)),
        })
    }

    fn draw(&self, tile: &mut SceneCanvas<'_, '_>, base: Point, color: u32, budget: &mut usize) -> Option<()> {
        let [left, top, right, bottom] = tile.color.clip;
        let x0 = ((base[0] + self.lower[0] + 255) >> 8).max(left);
        let x1 = ((base[0] + self.upper[0]) >> 8).min(right - 1);
        let y0 = ((base[1] + self.lower[1] + 255) >> 8).max(top);
        let y1 = ((base[1] + self.upper[1]) >> 8).min(bottom - 1);
        if x0 > x1 || y0 > y1 {
            return Some(());
        }
        *budget = budget.checked_sub(((x1 - x0 + 1) * (y1 - y0 + 1)) as usize)?;
        for y in y0..=y1 {
            for x in x0..=x1 {
                let p = [(x << 8) - base[0], (y << 8) - base[1], 0];
                let u = cross(p, self.b);
                let v = cross(self.a, p);
                // Closed edges avoid gaps where perpendicular surfaces meet.
                if u >= 0 && v >= 0 && u <= self.area && v <= self.area {
                    let z = base[2] + ((i64::from(self.a[2]) * u
                        + i64::from(self.b[2]) * v) / self.area) as i32;
                    tile.write_visible(x, y, q8(z), color);
                }
            }
        }
        Some(())
    }
}

// Bound the closed-face pass before drawing anything. If a model would exceed
// the scene budget, the caller can still render its original sparse stack.
#[inline(never)]
pub(super) fn reserve_perspective_faces(
    model: &Model<'_>, camera: &Projection, transform: &mirui_sprite_stack::raster::sprites::StackTransform,
    clip: [i32; 4], remaining: &mut usize,
) -> bool {
    let [right, forward, up] = transform.axes.map(|axis| axis.map(|v| v * transform.scale));
    let steps = [right, forward.map(|v| -v), up.map(|v| v * transform.layer_spacing)];
    let pivot = model.pivot.map(|p| -q8(p) - Fixed::HALF);
    let mut origin = transform.origin;
    for i in 0..3 {
        origin[i] = origin[i] + steps[0][i] * pivot[0] + steps[1][i] * pivot[1] + steps[2][i] * pivot[2];
    }
    let mut corners = [[Fixed::ZERO; 3]; 8];
    for mask in 1..8usize {
        for axis in 0..3 {
            if mask & (1 << axis) != 0 {
                for i in 0..3 {
                    corners[mask][i] = corners[mask][i] + steps[axis][i];
                }
            }
        }
    }
    let mut budget = *remaining;
    for (z, bounds) in model.offsets[..=usize::from(model.extent[2])].windows(2).enumerate() {
        for &[x, y, _] in &model.samples[bounds[0]..bounds[1]] {
            let base: [Fixed; 3] = array::from_fn(|i| origin[i] + steps[0][i] * i32::from(x)
                + steps[1][i] * i32::from(y) + steps[2][i] * z as i32);
            let mut rect = [clip[2], clip[3], clip[0], clip[1]];
            let mut visible = 0;
            for offset in &corners {
                let Some([sx, sy, _, _]) = camera.project_camera(
                    base[0] + offset[0], base[2] + offset[2], base[1] + offset[1],
                ) else { continue };
                rect[0] = rect[0].min(sx.to_int() - 1);
                rect[1] = rect[1].min(sy.to_int() - 1);
                rect[2] = rect[2].max(sx.ceil().to_int() + 1);
                rect[3] = rect[3].max(sy.ceil().to_int() + 1);
                visible += 1;
            }
            if visible == 0 { continue; }
            // Six faces of two triangles, or up to three per clipped face.
            let triangles = if visible == 8 { 12 } else { rect = clip; 18 };
            let width = (clip[2].min(rect[2]) - clip[0].max(rect[0])).max(0) as usize;
            let height = (clip[3].min(rect[3]) - clip[1].max(rect[1])).max(0) as usize;
            let Some(left) = budget.checked_sub(width * height * triangles) else { return false };
            budget = left;
        }
    }
    *remaining = budget;
    true
}

#[inline(never)]
pub(super) fn draw(
    tile: &mut SceneCanvas<'_, '_>, rows: &mut Vec<u64>, model: &Model<'_>,
    object: &Object, camera: &Projection, fog: Option<scene::Fog>, budget: &mut usize,
) -> Option<()> {
    let [width, depth, height] = model.extent.map(usize::from);
    let len = depth * height;
    rows.clear();
    rows.try_reserve_exact(len).ok()?;
    rows.resize(len, 0);

    let mut palette = [0; 128];
    let origin = object.origin_q8.map(q8);
    let fog_amount = fog.map_or(0, |fog| fog.at(origin[1]));
    for (dst, source) in palette.iter_mut().zip(&model.palette[..model.palette.len() - 1]) {
        let rgba = u32::from_le_bytes(*source);
        *dst = if rgba >> 24 == 0 { 0 } else { fog.map_or(rgba, |fog| fog.shade(rgba, fog_amount)) };
    }
    let layers = &model.offsets[..=height];
    if layers[0] != 0 || layers[height] != model.samples.len() {
        return None;
    }
    for (z, bounds) in layers.windows(2).enumerate() {
        for &[x, y, index] in model.samples.get(bounds[0]..bounds[1])? {
            let (x, y, index) = (usize::from(x), usize::from(y), usize::from(index));
            if x >= width || y >= depth || index >= model.palette.len() - 1 {
                return None;
            }
            if palette[index] != 0 {
                rows[z * depth + y] |= 1 << x;
            }
        }
    }

    let basis = object.axes_q8.map(|axis| axis.map(|v| q8(v) * q8(object.scale_q8)));
    let vectors = [basis[0], basis[1].map(|v| -v), basis[2].map(|v| v * q8(model.spacing))];
    let steps = vectors.map(|v| pixel_axis(camera, v));
    let anchor = voxel_anchor(camera, origin, vectors, steps, model.pivot);
    let mut faces = [None, None, None];
    for i in 0..3 { faces[i] = Face::new(i, steps); }
    for (z, bounds) in layers.windows(2).enumerate() {
        for &[x, y, index] in &model.samples[bounds[0]..bounds[1]] {
            let color = palette[usize::from(index)];
            if color == 0 {
                continue;
            }
            let cell = [usize::from(x), usize::from(y), z];
            let base = [
                anchor[0] + steps[0][0] * cell[0] as i32 + steps[1][0] * cell[1] as i32 + steps[2][0] * cell[2] as i32,
                anchor[1] + steps[0][1] * cell[0] as i32 + steps[1][1] * cell[1] as i32 + steps[2][1] * cell[2] as i32,
                anchor[2] + steps[0][2] * cell[0] as i32 + steps[1][2] * cell[1] as i32 + steps[2][2] * cell[2] as i32,
            ];
            for face in faces.iter().flatten() {
                let axis = face.axis;
                let mut neighbor = cell;
                let next = if face.far_index { cell[axis].checked_add(1) } else { cell[axis].checked_sub(1) };
                let occluded = next.is_some_and(|at| {
                    if at >= usize::from(model.extent[axis]) {
                        return false;
                    }
                    neighbor[axis] = at;
                    rows[neighbor[2] * depth + neighbor[1]] & (1 << neighbor[0]) != 0
                });
                if !occluded {
                    let origin = if face.far_index { add(base, steps[axis]) } else { base };
                    face.draw(tile, origin, color, budget)?;
                }
            }
        }
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use mirui::types::Fixed64;
    use mirui_sprite_stack::raster::{Frame, Workspace};

    #[test]
    fn chunk_pivots_preserve_shared_voxel_vertices() {
        let q = q8;
        let camera = Projection {
            perspective: Fixed64::ZERO, slope: q(39), scale: q(917),
            center: [Fixed::from_int(120), Fixed::from_int(90)],
        };
        let vectors = [[q(327), q(-213), q(192)], [q(245), q(311), q(142)], [q(3), q(203), q(381)]];
        let steps = vectors.map(|v| pixel_axis(&camera, v));
        let origin = [q(-215), q(824), q(-49)];
        let pivot = [5120, 4101, 0];
        let anchor = voxel_anchor(&camera, origin, vectors, steps, pivot);
        for offsets in [[20, 0, 0], [10, 16, 0], [0, -16, 6]] {
            let chunk_pivot = array::from_fn(|axis| pivot[axis] - 256 * offsets[axis]);
            let at = voxel_anchor(&camera, origin, vectors, steps, chunk_pivot);
            let expected = array::from_fn(|i| anchor[i] + (0..3).map(|axis| steps[axis][i] * offsets[axis]).sum::<i32>());
            assert_eq!(at, expected, "{offsets:?}");
        }
    }

    #[test]
    fn perspective_solid_writes_front_depth_and_respects_budget() {
        let mut frame = Frame::new(32, 32).unwrap();
        let mut workspace = Workspace::new(32, 32).unwrap();
        let mut offsets = [0; super::super::MAX_LAYERS + 1];
        offsets[1] = 1;
        let model = Model { extent: [1; 3], pivot: [0; 3], spacing: 256, offsets,
            palette: &[[255, 0, 0, 255], PALETTE_TAG], samples: &[[0, 0, 0]] };
        let object = Object { model: core::ptr::null(), model_bytes: 0, origin_q8: [0; 3],
            axes_q8: [[256,0,0],[0,256,0],[0,0,256]], scale_q8: 256 };
        let camera = Projection { perspective: Fixed64::from_ratio(1, 8), slope: Fixed::ZERO,
            scale: Fixed::from_int(6), center: [Fixed::from_int(16); 2] };
        workspace.with_canvas(&mut frame, |tile| {
            tile.clear_depth();
            let mut budget = MAX_FACE_PIXELS;
            super::super::draw_stack(tile, &mut Vec::new(), &model, &object, &camera, None, &mut budget).unwrap();
            assert!(budget < MAX_FACE_PIXELS);
            assert_eq!(tile.get(tile.color.index(16, 16)), 0xff0000ff);
            assert_eq!(tile.sample_depth(16, 16), Some(-Fixed::HALF));
            assert!(!tile.write_visible(16, 16, Fixed::ZERO, 0xff00ff00));
            tile.clear_depth();
            let mut exhausted = 1;
            super::super::draw_stack(tile, &mut Vec::new(), &model, &object, &camera, None, &mut exhausted).unwrap();
            assert_eq!(exhausted, 1);
            assert_ne!(tile.sample_depth(16, 16), Some(-Fixed::HALF));
        });
    }

    #[test]
    fn thin_stack_covers_its_full_side_and_passes_shared_depth() {
        let mut frame = Frame::new(24, 24).unwrap();
        let mut workspace = Workspace::new(24, 24).unwrap();
        let mut offsets = [0; super::super::MAX_LAYERS + 1];
        offsets[..4].copy_from_slice(&[0, 3, 6, 9]);
        let model = Model {
            extent: [3, 1, 3], pivot: [256, 0, 256], spacing: 256, offsets,
            palette: &[[255, 0, 0, 255], PALETTE_TAG],
            samples: &[[0, 0, 0], [1, 0, 0], [2, 0, 0],
                       [0, 0, 0], [1, 0, 0], [2, 0, 0],
                       [0, 0, 0], [1, 0, 0], [2, 0, 0]],
        };
        let object = Object {
            model: core::ptr::null(), model_bytes: 0, origin_q8: [0; 3],
            axes_q8: [[256, 0, 0], [0, 256, 0], [0, 0, 256]], scale_q8: 256,
        };
        let camera = Projection {
            perspective: Fixed64::ZERO, slope: Fixed::ZERO, scale: Fixed::from_int(4),
            center: [Fixed::from_int(12); 2],
        };
        let red = 0xff0000ff;
        let green = 0xff00ff00;
        workspace.with_canvas(&mut frame, |tile| {
            tile.clear_depth();
            for y in 0..24 {
                for x in 0..24 {
                    tile.write_visible(x, y, Fixed::ONE, green);
                }
            }
            let mut budget = MAX_FACE_PIXELS;
            draw(tile, &mut Vec::new(), &model, &object, &camera, None, &mut budget).unwrap();
            for y in 6..=18 {
                for x in 6..=18 {
                    assert_eq!(tile.get(tile.color.index(x, y)), red, "{x}, {y}");
                    assert_eq!(tile.sample_depth(x, y), Some(-Fixed::HALF));
                }
            }
            assert_eq!(tile.get(tile.color.index(5, 12)), green);
            assert!(tile.write_visible(12, 12, -Fixed::ONE, green));
        });
    }
}
