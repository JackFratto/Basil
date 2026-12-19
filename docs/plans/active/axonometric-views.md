# Axonometric views

- Status: Approved by Jack on 2026-12-11 (including orbiting in axonometric views);
  implemented, every check above passes, awaiting review. Plan oblique (option 2) is left for
  its own plan.
- Owner: Jack
- Links: [vision](../../vision.md), [terrain plan](terrain-and-survey.md),
  [ADR 0003](../../decisions/0003-f64-core-camera-relative-f32.md)

## Goal

Architects show a building in its context with axonometric drawings: a parallel projection,
with no vanishing points and true proportions along each axis. Basil gets a switch between
perspective and axonometric views, with the usual presets, and everything that works in
perspective keeps working: navigation, picking, the gizmo, dimensions, framing and the
drawing styles. Done when the camera conformance suite passes for both projections, a new
projection invariant (parallel lines stay parallel, equal lengths along an axis stay equal)
passes, and a browser test switches to an isometric view and finds the building's vertical
edges drawn parallel.

## Research

What exists:

- The camera is perspective only. `TurntableState` holds a vertical field of view
  (`CameraCommand::SetFov`), and `projection::perspective` and `clip_planes(pivot_distance)`
  build the projection (`crates/basil-core/src/camera/`).
- Perspective is assumed in a few more places: `CameraObservation::screen_ray` casts rays from
  the eye; `sketch::pixel_size` and `annotate.rs` size things from depth and `fov_y`; the gizmo
  (`Manipulator::new`) sizes itself the same way; and turning in place (INP-003) has no
  meaning without perspective.
- Camera invariants are written with perspective in mind: CAM-009 (pan follows the cursor),
  CAM-010 (dolly), CAM-013 (frame) and PRJ-001 (depth range).
- The renderer takes `view_proj` from the observation, so most of it is projection-agnostic.

Options:

1. **Orthographic projection on the turntable camera.** Isometric, dimetric and trimetric
   views are then just yaw and pitch choices. Small, and keeps one camera model.
2. **Oblique projections** (plan oblique, the architects' "axonometric" where the plan stays
   true shape): a shear on a top view, with its own matrix and invariants.

Option 1 first; option 2 as its own plan once option 1 holds.

## Steps

1. **A projection in the camera.** `Projection::Perspective { fov_y }` or
   `Projection::Parallel { height }` (the view's height in meters) in the camera state and
   observation, set by `CameraCommand::SetProjection`. Parallel rays for `screen_ray`, an
   orthographic `proj`, and near and far planes that cover the scene. Files: `camera/mod.rs`,
   `turntable.rs`, `projection.rs`, `observation.rs`. Test: the camera conformance suite runs
   on states with either projection (the strategies generate both), plus the proposed
   projection invariant above.
2. **Navigation in a parallel view.** The wheel scales the view height about the point under
   the cursor, which stays put; panning stays screen-exact; orbiting is unchanged; Frame fits
   the bounds by view height, insets included. Test: CAM-009, CAM-010 (reworded as "zoom keeps
   the cursor point"), CAM-013 and INP-002 hold in both projections.
3. **Pixel sizes in one place.** The observation answers "how big is a pixel at this point",
   and the gizmo, sketch strokes, dimension offsets and snap tolerances use it. Files:
   `sketch.rs`, `annotate.rs`, `manipulator.rs`. Test: strokes keep their pixel width in both
   projections (the sketch tests), and DIM-002 holds.
4. **Rendering.** Check fades, shadows, ghost and glass passes and the terrain contours under
   a parallel projection. Test: the render invariants (REN-001 to REN-018) in both projections
   where they apply, and gallery images of an isometric view.
5. **Presets and a switch.** Actions for the projection with presets: isometric (35.26° up,
   45° around), and the architects' 30/60 and 45/45 views. A toggle in the display switcher
   and a key. Test: session tests for the presets, and the browser test from the goal.

## What changed while building it

- A parallel view's scale is camera state (the height of the world it shows), changed only by
  the commands that change scale: switching (which keeps the pivot's scale), dolly, frame and
  look-at. Deriving it from the pivot's depth instead rescaled the drawing whenever the pivot
  moved, at every orbit and zoom; INP-002 caught it.
- Fallback points "at the depth of what's shown" are measured along the view direction, which
  is what depth means in both projections.
- The render invariants run a second time with every engine in a parallel view
  (`render_invariants_hold_in_a_parallel_view` in `crates/basil-render/tests/render_invariants.rs`).
  None depends on perspective, so all of REN-001 to REN-019 apply; REN-003 also checks its
  own parallel case at survey scale.

## Risks and open questions

- What should the rotate drag do in an axonometric view? Turning in place without perspective
  only slides the drawing, so the proposal is to orbit about the press point there.
  Decided (Jack): orbit about the press point in axonometric views.
- Rewording CAM-010 for zoom is a spec change, approved with this plan.
- Depth precision with a parallel camera: the near and far planes must come from the scene's
  bounds, not the pivot distance.
- The hand-drawn styles were tuned under perspective; check they still read without
  foreshortening.
