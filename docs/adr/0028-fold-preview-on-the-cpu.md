# ADR-0028: 3D fold preview projected on the CPU into egui meshes

## Status
Accepted

## Date
2026-12-23

## Context
The plan names a small renderer of its own on `wgpu` for the 3D fold preview (3.3, 7.3), and the spec draws it through the paint callback of the toolkit (`docs/specs/ui/panels-domain.md` 5.3). M10d2 builds the panel. A scene of the preview is small: one quad per leaf face, at most a few hundred quads for a book of 256 pages, painted over a flat background with one directional light and no shadows. Working out the callback path showed four problems:
- An egui paint callback renders into the toolkit's pass with its own pipeline. It cannot sample the textures egui manages, so the page images of the tile service (egui textures, `canvas.md` 3) would need a second upload into textures of its own.
- The kittest harness of the UI tests renders without a GPU. A callback draws nothing there, so the acceptance tests (`no_interpenetration`, `reader_order`, `reduced_motion`) could only check the geometry, not what the panel paints and says.
- Popout windows and the second window (M7d) each have their own surface; a callback needs its pipeline per surface.
- A machine without a suitable GPU needs a fallback anyway (5.5 "GPU ohne Unterstützung").

## Decision
1. **The geometry stays GPU-free** in `app/src/panels/fold_3d/geometry.rs`, as the spec asks: leaves as quads in points, hinges that keep the leaves one sheet thickness apart, the folded signature from the engine's `FoldLayout`, and the camera.
2. **The renderer projects on the CPU** (`fold_3d/render.rs`): each face is projected with a perspective camera, shaded by an ambient and one directional term, and painted as an egui mesh. The faces are put in order back to front by plane separation (a face lies behind another when it is on the far side of the other's plane as seen from the eye), with the depth of the centres as a fallback for cycles. Page numbers are rotated text shapes on the face.
3. **Page images will be egui textures on the same meshes** (UV per corner), so the tile service needs no second path. Until they are hooked up each page shows its number on white, as 5.3 allows.
4. **No separate GPU fallback** is needed: the panel runs wherever egui runs, in every window and in the tests.

## Consequences
- The UI tests check what the panel shows (accessible state "Seiten 4 und 5", order of painted faces, reduced motion) without a GPU.
- Painter's ordering by plane separation is exact for the scenes of the preview (non-intersecting quads, which `no_interpenetration` guards); a cycle falls back to depth order and may show a wrong overlap for one frame.
- The CPU cost grows with the number of faces; 32 pages are 64 faces, far below the 60 fps target of 5.3 (plan 9.4). A book of several hundred pages stays at a few hundred quads per frame.
- The snapshot `fold_3d_half` (panels-domain.md 14) runs on the CPU path with the tolerance of the egui snapshots, not of the render snapshots.
- The row "3D-Falzvorschau" of the technology table (3.3) and the spec line 5.3 point here.

## Alternatives/Fallback
- `wgpu` through the paint callback: rejected for now for the reasons above. If page images at 512 px on large books ever miss the frame budget, a callback path can be added behind the same geometry.
- A separate `wgpu` render to a texture, shown as an egui image: possible, but it needs a device of its own per window and still draws nothing in the tests.

## References
- [`docs/specs/ui/panels-domain.md`](../specs/ui/panels-domain.md) 5
- `app/src/panels/fold_3d/`, `app/src/shell/chrome/fold_3d_tests.rs`
