# Issue52 device-font experiment (historical local-fallback study)

Scope: pet_p4_renderer.c and font-only tests. No font asset, media, version,
partition geometry, OTA threshold, PC, component package, flashing or radio changes.
The original experiment excluded the abandoned host draft. The later user decision
superseded that restriction and restored host bitmap selection in the renderer.
The findings below describe the local fallback experiment, not the final host policy.

Current integration: ready host pixels take priority for compact bubbles, session
card titles/bodies and realtime captions, even when resident16 covers the text.
Title/body use the same selected snapshot and switch together only when both
are ready. A later caption-page miss falls back only in the body after the ready
host title has been drawn. Session cache identity includes
host pixel revision. The original 21,207-glyph fallback and 24px coverage filter
remain. Component-center title masks retain their separate channel and matching host
masks now take priority over local glyph coverage.
A missing host bitmap can still display local fallback before host arrival; this
restoration does not guarantee host-quality text on an offline first frame.

## Findings and limits

Issue https://github.com/ai-maker-lab/HachimoDock/issues/52 reports first-screen blur,
sharper text after a bubble/redraw, and mixed sharpness within one screen on R181.
These observations are evidence; the proposed delayed-native explanation is not proven.
Current pet_p4_main.c synchronously calls pet_p4_font_bitmap_init before LCD init
and the first renderer call. Packed startup includes native32 preparation and latches
failure. Native32 tests exercise first-call success and all decode-failure stages.
This does not establish the exact cause of the old R181 capture.

Commit 93705454 removed host selection/blitting from compact bubbles and session
titles, and removed host caption/body fallback. Before that commit, the complete
resident16 body already took precedence; native32 covered only 199 title glyphs.
Thus removing a previously available high-resolution host title can explain a
quality regression for titles outside native32; ordinary covered body text did not
universally change sources in that commit. No radio-related cause is asserted.

This patch:
- Body 24px: exact 3:2 area coverage instead of nearest-neighbour. A one-pixel stem
  in either source phase has alpha sum 383 instead of 510 versus 255. This improves
  weight consistency, not lost outline detail. There is no synthetic emboldening.
- Drawing: 2x2 source -> 3x3 output, four source reads and nine bytes of stack scratch.
  No new heap, static buffer, glyph cache or floating-point hot loop.
- Bounds: first/last positive source row -> floor(first*3/2),
  ceil((last+1)*3/2)-1. Resident16 is A1. Stop scanning each source row on first ink;
  do not resample output pixels to measure bounds. Capture ofs_y before release.
- Component-center title coverage gate: use complete resident16 coverage, reject
  placeholders; no late switch to component title mask for an already covered run.

Unchanged: advances, line spacing, baselines, title/body size choices, wrapping and
layout constants. Ink-based centering consumes the corrected measured bounds.
32px remains the original 199 native glyphs plus font16 doubled for other glyphs.
1x font16 remains binary. No universal sharpening, full native coverage, or device
FPS improvement is claimed. A trial linear 2x filter was removed because it softened
edges without restoring detail.

## Path audit

| Path | Font ownership / current result |
| --- | --- |
| Compact bubble | draw_text_line, scale2; resident native199 + doubled16, same first/redraw path; no host fallback even for missing glyphs |
| Session-card title | draw_text_line_vcenter, scale2; same limitation |
| Session-card body | draw_card_body_lines -> medium; area coverage patch applies |
| Real-time captions | same medium body; existing two-line pagination/2800ms timing preserved |
| Real-time small state label | resident16 scale1, unchanged |
| System/settings pages | pet_p4_settings_draw.inc invokes scale1/scale2 shared helpers; no medium path, no new sharpening; native coverage still mixed |
| Component-center title | separate installed centerTitle mask/cache; local16 coverage now pins local source; outside coverage retains available uploaded mask |
| User component text/atlas | app_font_glyph chooses the package's font atlas by codepoint and image validity; app metrics, node size and weight own layout; fallback is app symbols then font16 via draw_app_glyph. None of this is changed |
| Generic missing glyph | existing U+00B7 dot, high-codepoint marker or 5x7 '?' fallback; FE0F/ZWJ skipped. No emoji shaping or new glyph coverage is supplied |

Native32 selection and font16 advances are tested independently; native ink does not
supply layout advances. Original native32 bitmap and full 21207 font16 coverage
remain hash-checked. Missing-font callbacks return false in LVGL; component-center
coverage also explicitly rejects placeholders. Unsupported emoji in bubbles still
cannot be faithfully rendered: this remains unmet.

## Host transport clarification

93705454 deletes bubblePixels and bubblePixelsBoot capability publication.
Current git grep bubblePixels -- firmware has no matches. PC usb_serial.rs guards
observe/metadata and ui/text-pixels transmission with bubble_pixels::SCHEMA.
Therefore this audit does NOT report useless bubble bitmap serial traffic on current
firmware and does NOT recommend a new capability. Keep old-firmware compatibility.
center_title_checksum/slot/generation is independent installed component-title data,
not the removed bubblePixels channel. Other component image/font atlases also remain
package-owned. No PC changes are part of this patch.

## Reproduce

Use a Python environment with pytest; Pillow is only needed for PNG generation.
Run from source root:

    python -m pytest firmware/tests/p4_font*_test.py -q
    python firmware/tests/p4_font_coverage_test.py --output /tmp/issue52-font-coverage
    python firmware/tests/p4_font_title_preview_test.py \
      --output /tmp/issue52-font-coverage \
      --official-zip "$MISANS_OFFICIAL_ZIP"

coverage test compiles extracted production C with actual unchanged MiSans16 bitmap
and descriptors. ASan/UBSan tests compare the block sampler to an independent
half-pixel integration oracle for all width/height pairs 1..32, including odd edges,
random alpha and both stem phases. Real glyph draws match measured bounds after a
release callback invalidates its descriptor. A cleared background reproduces identical
first/late pixels. Preview uses the actual RGB565 blend functions, not PIL text.

The title test compiles the actual scale2 draw with real native32/font16 payloads;
before/after pixels must be identical. PNG shows retained mixed quality. Official
Medium OTF is extracted as exactly one ZIP member into temporary storage; offline
FreeType 32px is a labeled visual reference, not firmware pixels or equivalent layout.
Its checksum is recorded. The user supplied the official ZIP provenance; no font is
copied into firmware or redistributed.

Performance JSON: 200 passes over the same real glyph set, cc -O2, production C
sampler/bounds/draw/RGB565 blend, host font callback adapter, bitmap-read counter.
Example before -> after:
- bounds reads: 1,635,400 -> 294,000 (-82.0%)
- draw reads: 2,474,000 -> 1,152,800 (-53.4%)
- host process time: bounds 3.029 -> 0.963 ms; draw 9.388 -> 8.804 ms
- total sample time: 12.417 -> 9.767 ms (-21.3%)
Timing is host-specific, includes instrumentation, excludes actual LVGL lookup,
device memory/cache/transport/panel work, and is not a device FPS acceptance.
Do not compare against an already painted background to assess first/redraw identity:
alpha needs the same restored background, as exercised by the pixel test.

## OTA and unmet acceptance

Both existing v1 and v3 compile-command SDKs compile the full renderer before/after:
text 112617 -> 112927 (+310 bytes); data 1178130 and BSS 15642 unchanged.
This is object evidence, not final linked OTA image sizing.
Against the supplied R280 envelope (3011552 bytes, slot 3145728, reserve 131072),
3104 bytes existed before this patch; object growth nominally leaves 2794 bytes.
R281 contains other concurrent changes, linker alignment and section retention can
differ. Final R281 binary must pass the unchanged OTA budget before packaging.

Unmet: native-level quality for all 32px titles/system labels, real emoji coverage,
physical display first/redraw reproduction and device frame-time acceptance.
Full native expansion is not authorized within this envelope. Before any expansion,
measure compressed bitmap+metric/map deltas for a proposed charset or evaluate a
separate device font resource partition/update design; report capacity, lifecycle
and fallback costs first. Do not consume the reserve or change geometry/thresholds.
