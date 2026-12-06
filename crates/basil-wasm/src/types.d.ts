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

export type Action = { "type": "togglePlayback" } | { "type": "nextViewMode" } | { "type": "previousViewMode" } | { "type": "setViewMode", mode: ViewMode, } | { "type": "toggleSystemColors" } | { "type": "setColoring", coloring: Coloring, } | { "type": "toggleGrid" } | { "type": "nextTool" } | { "type": "setTool", tool: Tool, } | { "type": "clearSelection" } | { "type": "hideSelection" } | { "type": "showAll" } | { "type": "insert" } | { "type": "insertAsset", asset: string, } | { "type": "nudge", direction: NudgeDirection, large: boolean, } | { "type": "deleteSelection" } | { "type": "duplicateSelection" } | { "type": "undo" } | { "type": "redo" } | { "type": "frameAll" } | { "type": "frameSelection" };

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

export type CameraCommand = { "type": "orbit", yaw: number, pitch: number, } | { "type": "turn", yaw: number, pitch: number, } | { "type": "pan", dx: number, dy: number, } | { "type": "dolly", factor: number, } | { "type": "translate", delta: [number, number, number], frame: MoveFrame, } | { "type": "setPivot", point: [number, number, number], } | { "type": "frame", bounds: Aabb, } | { "type": "lookAt", eye: [number, number, number], target: [number, number, number], } | { "type": "setFov", fov: number, };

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
 * Vertical field of view, radians.
 */
fovY: number, near: number, far: number, 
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
 * Property key to read, or [`ColorBy::STATUS`].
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

export type Coloring = "element" | "systems" | "status";

export type Command = { "type": "camera", command: CameraCommand, } | { "type": "setTime", time: Timestamp, } | { "type": "setViewport", width: number, height: number, } | { "type": "frameAll" } | { "type": "upsertEntities", entities: Array<Entity>, } | { "type": "removeEntities", ids: Array<EntityId>, } | { "type": "clearScene" } | { "type": "updateEntity", id: EntityId, patch: EntityPatch, } | { "type": "link", from: EntityId, to: EntityId, lag?: number, } | { "type": "unlink", from: EntityId, to: EntityId, } | { "type": "upsertGroups", groups: Array<Group>, } | { "type": "setGroups", groups: Array<Group>, } | { "type": "upsertSystems", systems: Array<System>, } | { "type": "setSystems", systems: Array<System>, } | { "type": "removeGroups", ids: Array<GroupId>, } | { "type": "setHidden", ids: Array<EntityId>, hidden: boolean, } | { "type": "showAll" } | { "type": "setGroup", ids: Array<EntityId>, group?: GroupId, } | { "type": "setPose", id: EntityId, pose: Pose, } | { "type": "moveEntities", ids: Array<EntityId>, delta: [number, number, number], } | { "type": "rotateEntities", ids: Array<EntityId>, axis: [number, number, number], angle: number, pivot: [number, number, number], } | { "type": "scaleEntities", ids: Array<EntityId>, factors: [number, number, number], };

export type DragMode = "orbit" | "pan";

export type Edit = { id: EntityId, before: Pose, after: Pose, };

export type EngineError = { "type": "camera", error: CameraError, } | { "type": "invalidViewport" } | { "type": "invalidEntity", id: EntityId, } | { "type": "unknownEntity", id: EntityId, } | { "type": "invalidEdit", reason: string, };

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
predecessors?: Array<Predecessor>, };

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

export type Event = { "type": "cameraChanged", observation: CameraObservation, } | { "type": "timeChanged", time: Timestamp, } | { "type": "viewportChanged", viewport: Viewport, } | { "type": "sceneChanged", count: number, } | { "type": "entitiesChanged", ids: Array<EntityId>, } | { "type": "systemsChanged", count: number, } | { "type": "groupsChanged", count: number, } | { "type": "visibilityChanged", hidden: Array<EntityId>, };

export type Geometry = { "type": "box", size: [number, number, number], };

export type Group = { id: GroupId, name: string, parent?: GroupId, };

export type GroupId = number;

export type InputBindings = { orbitButton: PointerButton, panButtons: Array<PointerButton>, 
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

export type Modifiers = { shift: boolean, ctrl: boolean, alt: boolean, meta: boolean, };

export type Pose = { origin: [number, number, number], 
/**
 * Unit quaternion `[x, y, z, w]`.
 */
rotation: [number, number, number, number], 
/**
 * Box dimensions along the entity's local axes (meters).
 */
size: [number, number, number], };

export type PropertyValue = { "type": "text", value: string, } | { "type": "number", value: number, unit?: string, } | { "type": "money", amount: number, currency: string, };

export type MoveFrame = "world" | "camera" | "horizontal";

export type NudgeDirection = "left" | "right" | "away" | "toward" | "up" | "down";

export type PointerButton = "primary" | "middle" | "secondary";

export type Predecessor = { id: EntityId, 
/**
 * Seconds, ≥ 0.
 */
lag: number, };

export type Ray = { origin: [number, number, number], dir: [number, number, number], };

export type System = { name: string, 
/**
 * sRGB, 0..1.
 */
color: [number, number, number], };

export type Timestamp = number;

export type Tool = "move" | "rotate" | "scale";

export type ViewMode = "wireframe" | "inspect" | "render";

export type Viewport = { width: number, height: number, };
