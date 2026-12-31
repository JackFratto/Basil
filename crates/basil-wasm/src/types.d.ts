// Generated from the Rust types in basil-core, basil-render and basil-session by ts-rs. Do not edit by hand.
// Regenerate: BASIL_BLESS=1 cargo test -p basil-wasm --test typescript

/** World-space vector [x, y, z] in meters. Z is up. */
export type Vec3 = [number, number, number];

/** Options for `Viewer.create`. */
export interface ViewerOptions {
  /** Attach mouse/keyboard navigation (default true). */
  input?: boolean;
  /** Show the ground grid (default true). */
  grid?: boolean;
}

export type Aabb = { min: [number, number, number], max: [number, number, number], };

export type Action = { "type": "togglePlayback" } | { "type": "nextViewMode" } | { "type": "previousViewMode" } | { "type": "setViewMode", mode: ViewMode, } | { "type": "toggleSystemColors" } | { "type": "setColoring", coloring: Coloring, } | { "type": "toggleGrid" } | { "type": "setTheme", theme: Theme, } | { "type": "nextTool" } | { "type": "setTool", tool: Tool, } | { "type": "toggleSnapping" } | { "type": "lockMove", axis: Axis, plane: boolean, } | { "type": "clearSelection" } | { "type": "sketchRoute" } | { "type": "pickRouteEnd" } | { "type": "moveRouteBend", index: number, } | { "type": "routeClick", x: number, y: number, } | { "type": "cancelRoute" } | { "type": "previewRouteRepair", run: number, side: "start" | "end", } | { "type": "reconnectRoute" } | { "type": "reviewRepair", ticket: number, } | { "type": "adjustRepair", index: number, } | { "type": "acceptRepair", ticket: number, } | { "type": "declineRepair", ticket: number, } | { "type": "retryRepair", ticket: number, } | { "type": "showOption", index: number | null, } | { "type": "nextOption" } | { "type": "previousOption" } | { "type": "keepOption" } | { "type": "discardOptions" } | { "type": "select", ids: number[], mode: SelectMode, } | { "type": "sequence", group?: GroupId, lag: number, order: SequenceOrder, } | { "type": "groupBy", property: string, } | { "type": "hideSelection" } | { "type": "showAll" } | { "type": "insert" } | { "type": "insertAsset", asset: string, } | { "type": "draw" } | { "type": "drawAsset", asset: string, } | { "type": "drawTerrain", color?: string, } | { "type": "closeOutline" } | { "type": "brush", brush: BrushKind, } | { "type": "brushSize", larger: boolean, } | { "type": "brushStrength", stronger: boolean, } | { "type": "padSides", sides: PadSides, } | { "type": "setGroundStyle", style: GroundStyle, } | { "type": "terrainColor", color: string, } | { "type": "nudge", direction: NudgeDirection, large: boolean, } | { "type": "deleteSelection" } | { "type": "duplicateSelection" } | { "type": "undo" } | { "type": "redo" } | { "type": "frameAll" } | { "type": "frameSelection" } | { "type": "toggleAxonometric" } | { "type": "axonometric", preset: AxonometricPreset, };

export type Appearance = { 
/**
 * sRGB base color, 0..1.
 */
color: [number, number, number], 
/**
 * 0 = mirror-smooth, 1 = fully rough.
 */
roughness: number, 
/**
 * 0 = dielectric (concrete, paint, plastic), 1 = bare metal.
 */
metallic: number, 
/**
 * 1 = opaque; less is see-through, like glass (drawn translucent in every view mode, and
 * casting no shadow).
 */
opacity?: number, };

export type Attachment = { entity: EntityId, at: [number, number, number], };

export type AxonometricPreset = "isometric" | "thirtySixty" | "fortyFive";

export type BrushKind = "paint" | "raise" | "lower" | "smooth" | "flatten";

export type CameraCommand = { "type": "orbit", yaw: number, pitch: number, } | { "type": "turn", yaw: number, pitch: number, } | { "type": "pan", dx: number, dy: number, } | { "type": "dolly", factor: number, } | { "type": "translate", delta: [number, number, number], frame: MoveFrame, } | { "type": "setPivot", point: [number, number, number], } | { "type": "frame", bounds: Aabb, } | { "type": "lookAt", eye: [number, number, number], target: [number, number, number], } | { "type": "setFov", fov: number, } | { "type": "setProjection", parallel: boolean, };

export type CameraError = { "type": "nonFinite" } | { "type": "invalidFactor", factor: number, } | { "type": "invalidFov", fov: number, } | { "type": "invalidViewport" } | { "type": "invalidBounds" } | { "type": "degenerateLookAt" };

export type CameraLimits = { 
/**
 * Closest the camera may dolly toward the pivot (meters).
 */
minDistance: number, 
/**
 * Farthest the camera may dolly from the pivot (meters).
 */
maxDistance: number, 
/**
 * Maximum |pitch| in radians. Always strictly below π/2, so the camera never flips.
 */
pitchLimit: number, 
/**
 * Allowed vertical field of view range in radians (inclusive).
 */
minFov: number, maxFov: number, };

export type CameraObservation = { eye: [number, number, number], pivot: [number, number, number], 
/**
 * Unit view direction.
 */
forward: [number, number, number], 
/**
 * Unit screen-right direction.
 */
right: [number, number, number], 
/**
 * Unit screen-up direction.
 */
up: [number, number, number], 
/**
 * Vertical field of view, radians (of the perspective view, which sets a parallel view's
 * scale too).
 */
fovY: number, 
/**
 * Perspective or parallel, and a parallel view's scale.
 */
projection: Projection, 
/**
 * Near and far clip planes along the view direction from the eye (meters). In a parallel
 * view the near plane may be behind the eye.
 */
near: number, far: number, 
/**
 * Column-major 4×4.
 */
view: number[], 
/**
 * Column-major 4×4.
 */
proj: number[], };

export type ColorBy = { 
/**
 * Property key to read, [`ColorBy::STATUS`] or [`ColorBy::PHASE`].
 */
key: string, 
/**
 * sRGB color per property value.
 */
colors: { [key in string]: [number, number, number] }, 
/**
 * Color for entities without the property or with an unlisted value.
 */
fallback: [number, number, number], };

export type Coloring = "element" | "systems" | "phase" | "status";

export type ColumnEdit = { 
/**
 * The column, `row * columns + column`.
 */
index: number, runs: Array<Run>, 
/**
 * The outlines it is near, if any.
 */
edges?: Outlines, };

export type Command = { "type": "camera", command: CameraCommand, } | { "type": "setTime", time: Timestamp, } | { "type": "setViewport", width: number, height: number, } | { "type": "frameAll" } | { "type": "frameBounds", bounds: Aabb, } | { "type": "setInsets", insets: Insets, } | { "type": "setTerrain", terrain: Terrain | null, } | { "type": "editVoxels", columns: Array<ColumnEdit>, materials?: Array<Material>, } | { "type": "upsertEntities", entities: Array<Entity>, } | { "type": "restoreEntities", entities: Array<Entity>, missing: Array<EntityId>, groups?: Array<Group>, } | { "type": "removeEntities", ids: Array<EntityId>, } | { "type": "clearScene" } | { "type": "updateEntity", id: EntityId, patch: EntityPatch, } | { "type": "setRoute", id: EntityId, route: Route | null, } | { "type": "setConnectionTolerance", metres: number, } | { "type": "setProjectInfo", info: ProjectInfo, } | { "type": "link", from: EntityId, to: EntityId, lag?: number, } | { "type": "unlink", from: EntityId, to: EntityId, } | { "type": "linkGroups", from: GroupId, to: GroupId, lag?: number, } | { "type": "unlinkGroups", from: GroupId, to: GroupId, } | { "type": "upsertGroups", groups: Array<Group>, } | { "type": "setGroups", groups: Array<Group>, } | { "type": "upsertSystems", systems: Array<System>, } | { "type": "setSystems", systems: Array<System>, } | { "type": "removeGroups", ids: Array<GroupId>, } | { "type": "setHidden", ids: Array<EntityId>, hidden: boolean, } | { "type": "showAll" } | { "type": "setGroup", ids: Array<EntityId>, group?: GroupId, } | { "type": "setPose", id: EntityId, pose: Pose, } | { "type": "setPoses", poses: Array<EntityPose>, } | { "type": "moveEntities", ids: Array<EntityId>, delta: [number, number, number], } | { "type": "rotateEntities", ids: Array<EntityId>, axis: [number, number, number], angle: number, pivot: [number, number, number], } | { "type": "scaleEntities", ids: Array<EntityId>, factors: [number, number, number], };

export type DragMode = "look" | "orbit" | "pan";

export type Edge = { 
/**
 * How far it is (mm): above zero inside the outline, below zero outside it.
 */
distance: number, rim: Rim, };

export type Edit = { id: EntityId, before: Pose, after: Pose, };

export type EngineError = { "type": "camera", error: CameraError, } | { "type": "invalidViewport" } | { "type": "invalidInsets" } | { "type": "invalidTerrain" } | { "type": "invalidEntity", id: EntityId, } | { "type": "unknownEntity", id: EntityId, } | { "type": "invalidEdit", reason: string, };

export type Entity = { id: EntityId, name: string, 
/**
 * World-space placement (f64; may be survey-scale).
 */
origin: [number, number, number], geometry: Geometry, 
/**
 * sRGB color, 0..1.
 */
color: [number, number, number], lifespan: Lifespan, 
/**
 * Open-ended typed properties; see [`props`] for conventional keys.
 */
properties: { [key in string]: PropertyValue }, 
/**
 * Render material. Optional: without one, lit rendering uses `color`.
 */
appearance?: Appearance, 
/**
 * Orientation about `origin` as a unit quaternion `[x, y, z, w]` (identity when omitted).
 */
rotation?: [number, number, number, number], 
/**
 * The group this entity belongs to. A group that doesn't exist reads as ungrouped.
 */
group?: GroupId, 
/**
 * Install logic: the entities this one installs after.
 */
predecessors?: Array<Predecessor>, route?: Route, };

export type EntityId = number;

export type EntityPatch = { name?: string, color?: [number, number, number], 
/**
 * New install/removal dates. Predecessors still apply: a start earlier than they allow is
 * pushed later.
 */
lifespan?: Lifespan, 
/**
 * Properties to set; `null` removes one.
 */
properties?: { [key in string]: PropertyValue | null }, };

export type EntityPose = { id: EntityId, pose: Pose, };

export type Event = { "type": "cameraChanged", observation: CameraObservation, } | { "type": "timeChanged", time: Timestamp, } | { "type": "viewportChanged", viewport: Viewport, } | { "type": "sceneChanged", count: number, } | { "type": "entitiesChanged", ids: Array<EntityId>, } | { "type": "entitiesMoved", ids: Array<EntityId>, } | { "type": "systemsChanged", count: number, } | { "type": "groupsChanged", count: number, } | { "type": "visibilityChanged", hidden: Array<EntityId>, } | { "type": "terrainChanged", present: boolean, } | { "type": "voxelsChanged", region: [number, number, number, number], } | { "type": "connectionToleranceChanged", metres: number, } | { "type": "projectInfoChanged" };

export type Geometry = { "type": "box", size: [number, number, number], } | { "type": "mesh" } & Mesh;

export type GroundStyle = { "type": "smooth" } | { "type": "card", step: number, };

export type Group = { id: GroupId, name: string, parent?: GroupId, 
/**
 * How high a storey is in its building, in meters, if the model it came from says. Sequencing
 * orders storeys by it. It isn't where the group's elements are.
 */
elevation?: number, 
/**
 * Install logic: the groups this one installs after.
 */
predecessors?: Array<GroupLink>, 
/**
 * What to say about it on its phase drawing, such as what stays open meanwhile.
 */
note?: string, };

export type GroupId = number;

export type InputBindings = { 
/**
 * The button that rotates the view: in place ([`DragMode::Look`]) or, with Alt, orbiting
 * the point pressed ([`DragMode::Orbit`]); see `rotate_in_place`. The secondary (right)
 * button by default: the primary one selects (a click, or a box dragged out).
 */
orbitButton: PointerButton, 
/**
 * With Alt held, this button orbits too (the primary one by default, for one-button mice
 * and trackpads).
 */
orbitWithAlt: PointerButton | null, panButtons: Array<PointerButton>, 
/**
 * Shift + orbit button pans instead of orbiting.
 */
panWithShift: boolean, 
/**
 * Radians of orbit per pixel dragged.
 */
orbitSpeed: number, 
/**
 * ln(dolly factor) per wheel pixel.
 */
wheelSpeed: number, 
/**
 * Wheel zooms toward the point under the cursor (which becomes the pivot).
 */
zoomToCursor: boolean, 
/**
 * An orbit drag turns about the point under the press ([`orbit_pivot`]), not wherever the
 * pivot was last left.
 */
orbitAroundCursor: boolean, 
/**
 * Dragging with the rotate button turns the camera in place (it stays where it is and
 * looks around, what you grabbed staying under the pointer); with Alt it orbits instead.
 * `false` swaps the two.
 */
rotateInPlace: boolean, 
/**
 * Keyboard speed in pivot-distances per second, so speed scales with zoom level.
 */
moveSpeed: number, 
/**
 * Minimum keyboard speed in meters per second.
 */
minMoveSpeed: number, 
/**
 * Speed multiplier for movement while Shift is held (turning is unaffected).
 */
fastMultiplier: number, 
/**
 * Keyboard turn rate in radians per second.
 */
turnSpeed: number, keys: KeyBindings, };

export type Insets = { left: number, top: number, right: number, bottom: number, };

export type InputEvent = { "type": "pointerDown", x: number, y: number, button: PointerButton, modifiers: Modifiers, } | { "type": "pointerMove", x: number, y: number, 
/**
 * Held modifiers (Shift snaps edit-tool drags).
 */
modifiers: Modifiers, } | { "type": "pointerUp", button: PointerButton, } | { "type": "wheel", x: number, y: number, delta: number, } | { "type": "doubleClick", x: number, y: number, } | { "type": "keyDown", code: string, modifiers: Modifiers, } | { "type": "keyUp", code: string, } | { "type": "tick", dt: number, } | { "type": "blur" };

export type KeyBinding = { key: KeyChord, action: Action, };

export type KeyBindings = { forward: string, back: string, left: string, right: string, up: string, down: string, turnLeft: string, turnRight: string, frameAll: string, };

export type KeyChord = { code: string, 
/**
 * Ctrl on Windows and Linux, ⌘ on macOS (either is accepted).
 */
command: boolean, 
/**
 * `true`/`false` require Shift to be down/up; absent matches either.
 */
shift?: boolean, };

export type Keymap = { bindings: Array<KeyBinding>, };

export type Lifespan = { start?: Timestamp | null, end?: Timestamp | null, };

export type Material = { name: string, 
/**
 * sRGB, 0..1.
 */
color: [number, number, number], };

export type Mesh = { 
/**
 * Vertices, in meters from the entity's origin along its own axes.
 */
positions: Array<[number, number, number]>, 
/**
 * Three indices into `positions` for each triangle.
 */
triangles: Array<[number, number, number]>, };

export type Modifiers = { shift: boolean, ctrl: boolean, alt: boolean, meta: boolean, };

export type Outlines = { 
/**
 * Of a [`Rim::Slope`] or a [`Rim::Cut`].
 */
shape?: Edge, 
/**
 * Of a [`Rim::Paint`].
 */
paint?: Edge, };

export type Pose = { origin: [number, number, number], 
/**
 * Unit quaternion `[x, y, z, w]`.
 */
rotation: [number, number, number, number], 
/**
 * Dimensions along the entity's local axes (meters): a box's size, or a mesh's bounds,
 * which edits can't change.
 */
size: [number, number, number], };

export type PropertyValue = { "type": "text", value: string, } | { "type": "number", value: number, unit?: string, } | { "type": "money", amount: number, currency: string, };

export type MoveFrame = "world" | "camera" | "horizontal";

export type NudgeDirection = "left" | "right" | "away" | "toward" | "up" | "down";

export type PadSides = "vertical" | "oneToOne" | "oneToTwo" | "oneToThree" | "oneToFour";

export type PointerButton = "primary" | "middle" | "secondary";

export type Predecessor = { id: EntityId, 
/**
 * Seconds, ≥ 0.
 */
lag: number, };

export type GroupLink = { id: GroupId, 
/**
 * Seconds, ≥ 0.
 */
lag: number, };

export type ProjectInfo = { name: string, address: string, client: string, 
/**
 * The practice the drawings are from.
 */
architect: string, 
/**
 * The practice's own number for the project.
 */
number: string, 
/**
 * What the drawings are for (`"For planning"`).
 */
status: string, revision: string, };

export type Projection = { "type": "perspective" } | { "type": "parallel", height: number, };

export type Ray = { origin: [number, number, number], dir: [number, number, number], };

export type Rim = "paint" | "slope" | "cut";

export type Route = { start: RouteEnd, bends: [number, number, number][], end: RouteEnd, };

export type RouteEnd = { point: [number, number, number], attach?: Attachment, };

export type Run = [number, number, number];

export type SelectMode = "replace" | "add" | "toggle";

export type SequenceOrder = "height" | "listed";

export type System = { name: string, 
/**
 * sRGB, 0..1.
 */
color: [number, number, number], };

export type Terrain = { 
/**
 * Where node (0, 0) is, `[x, y]` in meters: the grid's south-west corner.
 */
origin: [number, number], 
/**
 * Distance between neighboring nodes (meters), the same east and north.
 */
cell: number, 
/**
 * Nodes from west to east, and from south to north (at least 2 each).
 */
columns: number, rows: number, 
/**
 * The height (absolute z, meters) of each node, row by row from the south and west:
 * `heights[row * columns + column]`.
 */
heights: Array<number>, 
/**
 * The ground as columns, once it has been edited (see [`Voxels`]).
 */
voxels?: Voxels, };

export type Theme = "light" | "dark" | "paper";

export type Timestamp = number;

export type Tool = "select" | "move" | "rotate" | "scale";

export type Axis = "x" | "y" | "z";

export type ViewMode = "wireframe" | "inspect" | "render";

export type Viewport = { width: number, height: number, };

export type Voxels = { 
/**
 * The world position of column `(0, 0)`'s south-west corner, and the height runs are
 * measured from, `[x, y, z]` (meters).
 */
origin: [number, number, number], 
/**
 * The edge of every column in plan (meters).
 */
size: number, columns: number, rows: number, 
/**
 * Each column's runs (mm), bottom up, apart and not touching when they share a material:
 * `runs[row * columns + column]`.
 */
runs: Array<Array<Run>>, 
/**
 * Indexed by [`Run::material`].
 */
materials: Array<Material>, 
/**
 * The outlines near columns, `[column, distance, rim]` each.
 */
edges?: Array<[number, number, Rim]>, };
