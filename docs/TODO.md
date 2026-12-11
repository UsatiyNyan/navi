# TODO

Open action items, then designs for planned work. How things work today is in
[ARCHITECTURE.md](ARCHITECTURE.md); its "Open questions" are decisions still to make.

## Sources & ingest

- [ ] Tick only while `Playing`: the clock starts in `Model::init` and never stops, and every processed message requests a redraw, so a paused, idle app still renders ~30×/s. Subscriptions in `tea` (design in "Subscriptions").
- [ ] Synthetic source on a timer (a subscription, see "Subscriptions"): today `synthetic::live` ingests everything once at init, with the update_type test steps stamped ahead of time (`now + k·5s`). `Live` puts the cursor on the last stamp, so only the final step of the last cycle shows. Send each step when it's due instead.
- [ ] `conductor.rs`: a failed ingest is only logged; also tell `tea` with a message.
- [ ] Log switch resets everything: `Resources::default()` (all stores + `MeshStore`), the scrubber range, and `Model::topics_metadata` (ids restart at 0, so old entries would attach to new topics; `or_insert` hides it). One explicit reset message.
- [ ] Real source (ws) on the same path as the synthetic one: a subscription that forwards bytes through `ext.ingest`.
- [ ] Sink → publisher requests in `navi.fbs`: re-request ranges dropped by eviction, and static mesh metadata after a device loss.

## Camera

Camera state is on the Model with fly and follow modes (see "Camera and world up" in [ARCHITECTURE.md](ARCHITECTURE.md)); left: switching modes, and the orbit pivot and picking (open question 1 there).

- [ ] Mode switch: nothing constructs `CameraMode::Follow` yet (init is `Fly`), so following a pose has never run. `eye` and yaw/pitch are world-space in `Fly` and pose-relative in `Follow`; a switch converts them through `follow_tf` (or its inverse) so the view doesn't jump.
- [ ] Camera movement over time: today each key event moves `eye` by one fixed step (`update_movement`, TODO there). Once ticks run only while `Playing`, held movement needs either a `Sub::Tick` while movement is held or velocity is non-zero, or integration per frame in `RedrawRequested` with the frame's `dt` (a 30 Hz tick steps visibly on a 60–144 Hz display).
- [ ] Touch: `UserInputMessage::Touch` is forwarded but ignored.

## Eviction

- [ ] `Resources::evict_around` exists but is never called, and takes one `margin` for everything. Pick it per store inside: `tf_store` ≥ 1 (hold-last), latched data (static mesh instances, paths) 1. Keep a topic's last `Snapshot` (its later `Incremental` items build on it).
- [ ] Call it once per frame around the cursor (`model.scrubber`).

## Model / settings

- [ ] `TopicSettings` (visible, color, per-type options): grow `Model::topics_metadata` (`HashMap` per store, `enabled` only today). Reset per-type options if the topic's data is replaced. Merge new topics with `insert` + `debug_assert!(prev.is_none())` instead of `or_insert`, which hides a reset that didn't clear the table.
- [ ] `root_frame` (hardcoded `/base_link`) becomes a setting, plus `frame_time: FrameTime { Sample, Cursor }`.
- [ ] World up as a setting: today it is the constant `camera::UP = Y`, read by the path default normal, the view's up and the yaw axis.
  - [ ] Model state instead of the constant; `CameraModel::rotation` (`Ry(yaw)·Rx(pitch)`) then needs a basis that maps `Y` to the configured up.
  - [ ] publisher declares it: append an up field to `LogMetadata` in `navi.fbs`, and `Ingested` carries it to the Model

## Render

- [ ] Materials (`GpuMesh` has none; an enum over vertex layouts at the mesh level, so one `MeshStore` keeps one interner).
- [ ] Pointcloud use world size and sdf for render

Next, in this order (path design in "Paths"):
- [ ] Path mode toggle: a message that sets `Model::path_mode` (`PathMode::SDF` at init; render picks the path pipeline from it).
- [ ] Offsets in `EntriesBookkeeping`: each entry stores its start offset, `(topic, ts, O)` (`O` is the first vertex for pcl and path, first vertex + first index for dmesh), compared by `(topic, ts)` only, since equal prefixes have equal offsets. `finalize` returns the first changed entry's offset (`None` = all cached), so the upload no longer reads `draws[cached_count]` and draws are a plain per-batch `Vec`. Path then goes back to one entry per item with several draws (today it pushes one entry per polyline to keep `draws[cached_count]` in step). Buffers and instances stay per batch, not generic.
- [ ] Per-topic packed ranges in the dmesh and pcl batches. Entries are concatenated across topics and the cache keeps only the longest unchanged prefix, so only appends to the last topic are cheap: an append to an earlier topic re-uploads every topic after it.

## UI chrome

- [ ] `view` → small `Element` tree (panels, legend, buttons), composited over the viewport. Decide how UI hit-testing coexists with 3D picking (which layer gets the pointer event first?).
- [ ] Topic list (per store, enable toggles), built from `Resources` at draw time (see "Filtering").
- [ ] Scrubber + playback controls sending `Scrub` / `SetPlayback` (no sender exists yet).

## Robustness

- [ ] Errors with meaningful context everywhere (`Result`s instead of `unwrap`/`todo!`).
- [ ] `render::Lifecycle::resume` on `GpuState::Failed` is `todo!()`.
- [ ] `Visualization::resize` and the conductor's resize branch ("this smells"); the texture helpers in `texture.rs`.

## Profiling

- [ ] Frame counter / frame time.

## Wasm host API

`start(canvas)` exists and runs the same conductor. Later, in phases:
- [ ] `send`: enqueue messages from JS/UI events.
- [ ] A way to feed a source from JS (or a ws source inside wasm).
- [ ] `snapshot`/`view`: read model-derived output from JS, if the UI lives outside.

## Deferred

- [ ] GPU device loss: needs the sink → publisher request (above) and a lost state in `GpuState`; until then a device loss means blank static meshes.
- [ ] Benchmark `TransformBatch` with `MEMOIZE` true vs false and pick the alias's default.
- [ ] Floating origin for large coordinates (UTM etc.): subtract the followed pose (or the camera target) in f64 before the `GpuTransform` f32 cast.
- [ ] Path with its width in pixels: a screen-space variant of the path vertex shaders. (A width set in the UI is already free: it's `PathInstance.width`.)
- [ ] Skip redraws when nothing changes (measure first). See "Skipping redraws".
- [ ] `batch::DynamicMesh::push`: decide per entry whether it's in the cached prefix and skip the CPU copy. Arenas / ring buffers for VB/IB (TODO at the top of `batch.rs`) only if profiling asks.
- [ ] Extrapolation past the last tf sample (we hold instead), max age for stale edges.
  - [ ] Extrapolate transforms
  - [ ] Extrapolate and interpolate poses
- [ ] Hiding `TopicId::from(u32)` / `FrameId::from(u32)` behind a sealed trait.

---

## Paths

World-space ribbon expanded in the shader; nothing is expanded on the CPU, so stored and uploaded data stays at the original points, and a width set in the UI is free. Two join variants on the same buffers, compared side by side for looks: SDF (round joins) and miter (flat joins). Both have butt caps.

In place (`batch::Path`, `path_vertex_buffer` at group 3, two path pipelines):
- Points: packed `UnlitVertex` (16 bytes) in a storage buffer, as for the point cloud (`GpuBufferWithBinding::extend` rebinds on realloc). `starts` stays on the CPU.
- `push` spreads an item into one entry, one `PathInstance` and one `PathDraw` per polyline. A polyline is skipped if it has < 2 points or its `starts` are backwards or past the item's point count (`starts` come from the wire unchecked). The item's points are appended only if at least one polyline was kept, so equal entries mean equal vertex layout.
- `PathDraw { base_vertex, first_vertex, last_vertex }` (global, `last` inclusive), drawn as `6 * first .. 6 * last`, instance `k..k+1`: one quad per segment.
- Pipelines: `vs_path_sdf` + `fs_path_sdf` and `vs_path_miter` + `fs_main`, chosen by `Model::path_mode`; both `cull_mode: None` (a world-space ribbon's winding flips with the viewing side).

### Shader math

Shared:
- `segment_index = vertex_index / 6` (segment `segment_index → segment_index+1`), `corner = corner_of(vertex_index % 6)`: `corner.x` picks the endpoint (`-1` → `p0`, `+1` → `p1`), `corner.y` the side.
- `F`, `E`: the instance's `first`, `last`. 
- `h = width / 2`. 
- `n`: world normal, normalized (the sender may not).
- `P(i) = frame_tf * (position_i, 1)`.
- Cap: `corner.x < 0 && segment_index == F` (start) or `corner.x > 0 && segment_index + 1 == E` (end). Exactly the cases where the neighbour `segment_index - 1` / `segment_index + 2` doesn't exist.
- `p0 = P(segment_index)`, `p1 = P(segment_index+1)`, `d = p1 - p0`, `L = |d|`. `L < ε`: all 6 corners at `p0` (zero area). Else `t = d / L`.
- `side(t)`: `s = cross(t, n)`; both unit, so `|s|` is a sine and a fixed `ε` is scale-free. `|s| < ε` → replace `n` by the world axis of `t`'s smallest `|component|` (never parallel to `t`). Normalize. Neighbours use the same function, so they agree.
- `clip = u_camera.mvp * (pos, 1)`; color from the corner's endpoint.

SDF:
- `e = corner.x < 0 ? p0 : p1`, `ext = cap ? 0 : h`,
  `pos = e + t * (corner.x * ext) + s * (corner.y * h)`.
- Varyings: `u = (corner.x < 0 ? 0 : L) + corner.x * ext` (along), `v = corner.y * h` (across); `L`, `h` flat. Perspective-correct interpolation keeps them exact on the quad.
- Fragment: `q = (u - clamp(u, 0, L), v)`, `discard` if `|q| > h`. Consecutive capsules overlap at the shared point (round join); a cap quad ends at the point, so it's flat with no fragment-side case.

Miter:

At a joint `J`, segment A comes in and B goes out, with side vectors `s_a`, `s_b` (`side()` of each direction). Separate quads put A's end corners at `J ± h·s_a` and B's start corners at `J ± h·s_b`: two different pairs, so a gap outside the bend and an overlap inside. The miter replaces both pairs with one shared pair `J ± ℓ·m`, both segments' corners at `J`.

- Where: each ribbon has two edge lines, parallel to its center line at distance `h`. The shared corner is where A's edge line crosses B's edge line (one crossing on the outer side, one on the inner; `corner.y = ±1` picks which).
- Direction: the crossing is at distance `h` from both center lines, so it lies on their bisector, halfway between the sides: `m ∝ s_a + s_b`. No inner/outer case: `+m` and `-m` reach the two crossings.
- Length: the bend angle `θ` (between the directions) is also the angle between `s_a` and `s_b` (sides are the directions turned 90° in the ribbon plane), so `m` is `θ/2` from `s_a`. `J + ℓ·m` lies on A's edge when its projection onto `s_a` is `h`: `ℓ·cos(θ/2) = h`, `ℓ = h / cos(θ/2)`. Straight: `ℓ = h`; 90°: `1.41·h`; toward 180°: `∞` (the spike).
- No trig: two unit vectors at angle `θ` sum to length `2·cos(θ/2)` (diagonal of a unit rhombus). So with `k = |s_a + s_b|`: `m = (s_a + s_b) / k`, `ℓ = 2h / k`.
- Example (`h = 1`, `n = +z`, A along `+x` then B along `+y`, `J = 0`): `s_a = (0, -1)`, `s_b = (1, 0)`, `k = √2`, `m = (0.707, -0.707)`, `ℓ = 1.414`. Outer corner `(1, -1)` is on A's edge `y = -1` and B's edge `x = 1`; inner corner `(-1, 1)` on `y = 1` and `x = -1`.
- Miter limit: `k < 2 / limit` (`limit = 8` in `vs_path_miter`, so `ℓ ≤ 8h`) → `m = s`, `ℓ = h`, a butt end at this joint (the wedge gap comes back there). Check before dividing: an exact reversal has `k = 0`.

Per vertex in `vs_path_miter` (it knows its segment and, from `corner.x`, its end):
1. The other segment at this end: at `p0` the previous one, `P(segment_index - 1) → P(segment_index)`; at `p1` the next one, `P(segment_index + 1) → P(segment_index + 2)`.
2. Cap (or zero-length neighbour): there is none, `m = s`, `ℓ = h`. That's the butt cap, the same `is_cap` test.
3. Else the neighbour's side with the same `side()`, `k = |s + s_neighbour|`, the limit check, then `m`, `ℓ`.
4. `pos = e + m * (corner.y * ℓ)`.

Both segments at `J` use the same two directions, and `s_a + s_b` is symmetric, so A's end corners and B's start corners come out identical: no gap, no overlap. Fragment: `fs_main`, no discard.

Known limits:
- A duplicate point is a break on purpose: in miter mode both segments around it see a zero-length neighbour and end flat there (a notch at a bend); SDF still draws a round join there, as the two capsules overlap.
- Miter past the limit is a butt, not a bevel; a real bevel needs one more triangle per
  joint (9 vertices per segment).
- Miter folds over: an inner corner moves back along its segment by `ℓ · sin(θ / 2)` (`= h · tan(θ / 2)`), and when a segment is shorter than what its two ends pull back, its inner corners cross.
- SDF quads overlap at joints: one wins the depth test, so a color gradient may seam
  there.
- If `s` flips between neighbours (twisting path, axis fallback), miter hits the limit
  and SDF pinches.

### Comparison input

`synthetic.rs` sends `/test/path/best` and `/test/path/worst` once, one cell per case (see "Completed"); add a case to `best_joins` / `worst_joins`. Also view them at a grazing angle.

## Subscriptions

Elm-style: the model declares what long-running sources it wants as data, `tea::App` diffs that against what runs and starts or cancels tasks. The model holds no handles and never starts or stops anything (one-directional, unlike a cancel flag shared with an effect). Effects stay for one-shot work.

- `Model` gets `type Sub: Eq + Hash + Clone`, `fn subscriptions(&self) -> SmallVec<[Sub; 4]>` and `fn subscribe(sub: &Sub, cs: &Capabilities) -> Task`. The descriptor is the identity: still wanted → keeps running, gone → cancelled, parameters changed → restarted. Keep `speed` out of `Sub::Tick` so a speed change doesn't restart the timer.
- `App` keeps `running: HashMap<Sub, AbortHandle>` and reconciles at the end of `new()` (after the init effects) and in `run_once` when a message was processed.
- `lib` has no `futures`, so `abortable(task) -> (Task, AbortHandle)` is ours: shared `Arc<{ aborted: AtomicBool, waker: Mutex<Option<Waker>> }>` (`Send` for the native `Task`); dropping the handle sets `aborted` and wakes; the wrapper returns `Ready` when aborted, re-checking after registering the waker. The inner future is dropped (tokio's sleep deregisters; on wasm the JS timer fires once into a dropped `JsFuture`).
- App: `Sub::Tick { period_ms }` while `Playing`; the clock loop moves from `init` into `subscribe`, and `SetPlayback` needs no start/stop effects.

Consequences:
- Each play starts a fresh loop (`prev = now`), so the first `Tick` doesn't carry the paused time.
- A `Tick` already queued in winit when the sub is cancelled still reaches `update`; `Tick` outside `Playing` must stay a no-op (it is).
- With no ticks while paused, every processed message is a real change, so `run_once` → redraw stays correct without a dirty flag. Left over: `CursorMoved` without a button held redraws for nothing (bounded by the display rate).
- Sources fit the same shape: the synthetic source and a ws source (`Sub::Ws { url }`), wanted while a log is open, not only in `Live`.

## Skipping redraws

Skipping `Tick` itself doesn't work: the cursor and the scrubber still move. What can be
skipped is the redraw, by waking at the next moment the scene can change:
- after a render, if `TransformBatch` interpolated any edge → next display frame;
  otherwise → the earliest stamp after the cursor across all timelines and dynamic edges
  (`Timeline::query_next`);
- in `Playing { speed }`, wake at `(next_change - cursor) / speed`
  (`ControlFlow::WaitUntil`); `Live` is already event-driven (redraw on `Ingested`).

Pays off only for sparse logs and slow playback (an idle `Paused` is covered by "Subscriptions").

## Filtering

- Exact-match (enabled topics, frame filters): a field in the per-id settings table.
- Pattern / derived (glob, substring, TF-hop distance): evaluate when inputs change
  (filter text, new id via `Interner::len()`, TF graph change), cache per id.
- Ids are in arrival order; UI lists sort by name at display time only. The topic list is
  built from `Resources` at draw time (names via `store.name(id)`, settings from `Model` by
  id).

---

## Completed

- [x] Render at the cursor: `ts = model.scrubber`; topics are queried with `..=ts`, since
      in `Live` the cursor sits exactly on the newest stamp.
- [x] Missing TF: warned once per frame name (`RenderHelper` on `Visualization`), and
      again if a frame that resolved goes missing later.
- [x] Follow pose: `CameraMode::Follow { topic }` attaches the camera rigidly to the pose; `(eye, rotation)` are in the pose's frame and composed with `root←pose` (identity when there is no sample).
- [x] Draw poses: `Visualization::new` registers the built-in axes mesh
      (`synthetic::gizmo_mesh`) in `MeshStore`; each enabled pose topic draws its
      `query_last(ts)` sample as one `batch::StaticMesh` instance of it. No new pipeline.
- [x] Built-in mesh ids use the reserved prefix `navi_internal/` (the gizmo is
      `navi_internal/gizmo`), so they don't collide with publisher `mesh_id`s.
- [x] Missing root frame or cursor: `render_inner` bails, but `render` still ends the
      frame, so the clear is presented; the conductor logs the error on every redraw.
- [x] Shared bindings: `UnlitBindings` owns the TF frames (group 0), the camera uniform
      with `mvp` and `viewport` (group 1) and the point cloud points (group 2). Every
      pipeline is built from its layout; the pass sets the groups once, then switches
      pipelines.
- [x] Point clouds: `vs_point_cloud` reads points from the group 2 storage buffer and
      expands each into a camera-facing quad in clip space (`vertex_index / 6` is the
      point, `% 6` the corner), `size_px` per cloud (≥ 1, so no `PointList` pipeline).
      `batch::PointCloud` packs like dmesh, one `PointCloudInstance { frame, size_px }`
      and one `draw(6 * first..6 * last, k..k+1)` per cloud.
- [x] Items are queried oldest first from the last `Snapshot` (`range_from_snapshot`),
      so `Incremental` appends extend the dmesh and pcl cached prefix instead of
      replacing it.
- [x] Path normal: `Path.normal: None` resolves to `camera::UP` when pushed to
      `batch::Path`.
- [x] `PathInstance { frame, width, first_vertex, last_vertex, normal }`: the polyline's global, inclusive vertex bounds, copied from `PathDraw` in `push` (caps and neighbour checks).
- [x] Paths drawn (design in "Paths"), the last streamed geometry type.
- [x] SDF path joins: `vs_path_sdf` expands each segment in world space (by `h` past joins, not past caps) and outputs `uv` (along, across) and flat `lh` (`L`, `h`); `fs_path_sdf` discards outside the capsule. Round joins, butt caps.
- [x] Miter path joins: `vs_path_miter` puts both segments' corners at a joint on `J ± ℓ·m` from the two sides; caps, zero-length neighbours and joints past the limit fall back to a butt end.
- [x] Path mode as pipelines: one path pipeline per mode, the vertex entry points share the segment setup; `path_mode` is on `Model`, not in `CameraUniform`.
- [x] `UnlitVertex { position: [f32; 3], color: u32 }`, 16 bytes: color is packed rgba8 (`u32::from_le_bytes([r, g, b, a])`), unpacked with `unpack4x8unorm` in every vertex shader (the mesh attribute is `Uint32`).
- [x] `just checks` validates `unlit.wgsl` with naga first (`unlit_wgsl_validates`, naga as a dev-dependency at wgpu's version). Stage I/O and bind group layouts are still checked only by wgpu at pipeline creation.
- [x] Join test paths: `/test/path/best` (collinear, gentle arc, 43° bend, right angles) and `/test/path/worst` (hairpins and an exact reversal, segments shorter than the width, duplicate points, a segment parallel to the normal, a helix, a color gradient across a bend, a single point and a single segment), sent once from `synthetic::update`.
- [x] Camera as control state: `Model::camera` (`CameraModel`), fly and follow modes.
- [x] User input: winit events → `Message::UserInput`; drag rotates, wheel changes `fovy`, keys move the camera (in the pose's frame when following).
- [x] View from the camera pose: `CameraModel::calc_mvp` inverts `(eye, rotation)`, no `look_at`; the render `Camera` keeps viewport, `znear`, `zfar` and the `mvp`.
- [x] Wheel → `fovy` (15°–120°) in both modes; line and pixel deltas scaled apart. Horizontal scroll is unused.
- [x] Clock: an effect from `Model::init` emits `Tick { dt }` every 33 ms with the measured `dt`. `platform::sleep` is `tokio::time::sleep` on native and a `setTimeout` promise on wasm; `platform::now` is `Instant` on native and `performance.now()` on wasm (`std::time::Instant` panics there). A wake later than the next deadline skips the missed ticks instead of bursting.
