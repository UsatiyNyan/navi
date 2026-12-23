# TODO

Open action items, then designs for planned work. How things work today is in
[ARCHITECTURE.md](ARCHITECTURE.md); its "Open questions" are decisions still to make.

## UI chrome

- [ ] Blitz spike: one static panel composited over the 3D pass (read `blitz-shell` for the winit glue), pointer events hit the UI before the camera. Check Blitz 0.3 beta's CSS coverage for the panels.
  - [ ] Own `vello::Renderer` on the `render::Handle` device; only `VelloScenePainter` from anyrender_vello (`VelloWindowRenderer` / `VelloImageRenderer` each create their own device, so their output can't be composited).
  - [ ] Setup next to `Visualization::new` in `RenderInitialized`: `HtmlDocument::from_html` from an `include_str!`'d page with the compiled CSS in a `<style>`; an `Rgba8Unorm` `STORAGE_BINDING | TEXTURE_BINDING` texture at surface size, recreated on `Resized`.
  - [ ] Per frame, after the 3D pass and before `end_frame`: `doc.resolve`, `blitz_paint::paint_scene` into a `vello::Scene`, `render_to_texture` with a transparent base color (it submits on the queue itself, so it lands before our encoder), then a fullscreen-triangle pass with `LoadOp::Load`, no depth, premultiplied-alpha blend.
  - [ ] sRGB: vello writes sRGB-encoded values into the Unorm texture; sample it through an `Rgba8UnormSrgb` view (`view_formats`) so an sRGB surface doesn't encode twice.
- [ ] Native input routing in `Conductor::window_event`, before the `UserInput` enqueues: `doc.hit(x, y)`; on a hit, feed blitz-dom's `EventDriver::handle_ui_event` instead of the camera. A press that began on the UI keeps going to it until release (one flag, the only gesture state). Redraw when the hovered node changes (hover styles).
- [ ] Native `EventHandler`: clicks on tagged elements (e.g. `data-msg="play"`) become `app::Message`s, enqueued directly (already inside `window_event`, like `UserInput`); only web needs the proxy.
- [ ] Native `UiState` → DOM: when `run_once()` returns `Some`, compute `ui_state`, diff against the previous one, apply via `doc.mutate()` (`set_node_text`, `set_attribute`).
- [ ] Tailwind: standalone CLI from nixpkgs in the flake, one compiled CSS file shared by web and native (a `justfile` recipe).
- [ ] Topic list (per store, enable toggles), built from `Resources` at draw time (see "Filtering").
- [ ] Scrubber + playback controls sending `Scrub` / `SetPlayback` (no sender exists yet). In `Live` the scrubber can be past the range's end.
- [ ] `UiState` + `ui_state(&Model, &Resources)`, tested headless; both UIs read only it (see "UI chrome" in [ARCHITECTURE.md](ARCHITECTURE.md)).
- [ ] Scrubber drag: does the slider follow the Model while dragging, or own its value until release?
- [ ] Web keyboard: check where winit's web backend attaches key listeners (canvas or document). If document, typing in a DOM input also drives the camera.

## Sources & ingest

- [ ] Synthetic source on a timer (a subscription): today `synthetic::live` ingests everything once at init, with the update_type test steps stamped ahead of time (`now + k·5s`, up to `now + 295s`), so the `Live` range already spans stamps in the future. Send each step when it's due instead.
- [ ] Real source (ws) on the same path as the synthetic one: a subscription (`Subscription::Ws { url }`, wanted while a log is open, not only in `Live`) that forwards bytes through `ext.ingest`.
- [ ] Sink → publisher requests in `navi.fbs`: re-request ranges dropped by eviction, and static mesh metadata after a device loss.
- [ ] Log restart resets everything: range and scrubber already do; left `Resources::default()` (all stores + `MeshStore`, the `// TODO: clear resources` in `ingest`) and `Model::topics_metadata` (ids restart at 0, so old entries would attach to new topics; `or_insert` hides it).
- [ ] `conductor.rs`: a failed ingest is only logged; also tell `tea` with a message.

## Camera

Camera state is on the Model with fly and follow modes (see "Camera and world up" in [ARCHITECTURE.md](ARCHITECTURE.md)); left: switching modes, and the orbit pivot and picking (open question 1 there).

- [ ] Mode switch: nothing constructs `CameraMode::Follow` yet (init is `Fly`), so following a pose has never run. `eye` and yaw/pitch are world-space in `Fly` and pose-relative in `Follow`; a switch converts them through `follow_tf` (or its inverse) so the view doesn't jump.
- [ ] Touch: `UserInputMessage::Touch` is forwarded but ignored.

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
- [ ] Path mode toggle: a message that sets `Model::path_mode`.
- [ ] Offsets in `EntriesBookkeeping`: each entry stores its start offset, `(topic, ts, O)` (`O` is the first vertex for pcl and path, first vertex + first index for dmesh), compared by `(topic, ts)` only, since equal prefixes have equal offsets. `finalize` returns the first changed entry's offset (`None` = all cached), so the upload no longer reads `draws[cached_count]` and draws are a plain per-batch `Vec`. Path then goes back to one entry per item with several draws (today it pushes one entry per polyline to keep `draws[cached_count]` in step). Buffers and instances stay per batch, not generic.
- [ ] Per-topic packed ranges in the dmesh and pcl batches. Entries are concatenated across topics and the cache keeps only the longest unchanged prefix, so only appends to the last topic are cheap: an append to an earlier topic re-uploads every topic after it.

## Robustness

- [ ] Errors with meaningful context everywhere (`Result`s instead of `unwrap`/`todo!`).
- [ ] `render::Lifecycle::resume` on `GpuState::Failed` is `todo!()`.
- [ ] `Visualization::resize` and the conductor's resize branch ("this smells"); the texture helpers in `texture.rs`.

## Playback

Design in "Playback and time range" in [ARCHITECTURE.md](ARCHITECTURE.md).
- [ ] Tests for `update` (`Tick`, `Scrub`, `Ingested` in both modes).

## Profiling

- [ ] Frame counter / frame time.

## Wasm host API

`start(canvas)` exists and runs the same conductor. Later, in phases:
- [ ] `send`: enqueue messages from JS/UI events.
  - [ ] Shape: one export per action (`play()`, `scrub(t)`), or one `send(msg)` with serde (`serde-wasm-bindgen`, maybe `tsify` for TS types).
- [ ] A way to feed a source from JS (or a ws source inside wasm).
- [ ] `snapshot`/`view`: read model-derived output from JS, if the UI lives outside.
  - [ ] Push, not poll: JS registers a callback; the conductor calls it with `UiState` after a turn that changed it. Topic list changes arrive as `Ingested`.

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
- [ ] Blitz beta.8: needs rustc 1.96 in the flake, and moves together with `anyrender_vello 0.17` (both on anyrender 0.16; beta.6 and 0.16.1 are on 0.15). Then recheck the `vello =0.12.0` pin and the `vello_encoding` / `vello_shaders` 0.12.0 lock pins, which only exist to share skrifa 0.49 with blitz (a plain `cargo update` undoes the lock pins).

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

## Skipping redraws

Skipping `Tick` itself doesn't work: the cursor and the scrubber still move. What can be
skipped is the redraw, by waking at the next moment the scene can change:
- after a render, if `TransformBatch` interpolated any edge → next display frame;
  otherwise → the earliest stamp after the cursor across all timelines and dynamic edges
  (`Timeline::query_next`);
- in `Playing`, wake at `(next_change - cursor) / playback.speed`
  (`ControlFlow::WaitUntil`), in both modes: `Live` also advances the scrubber on `Tick`.

Pays off only for sparse logs and slow playback (an idle `Paused` already doesn't tick).

`CursorMoved` without a button held still redraws for nothing (bounded by the display rate).

## Filtering

- Exact-match (enabled topics, frame filters): a field in the per-id settings table.
- Pattern / derived (glob, substring, TF-hop distance): evaluate when inputs change
  (filter text, new id via `Interner::len()`, TF graph change), cache per id.
- Ids are in arrival order; UI lists sort by name at display time only. The topic list is
  built from `Resources` at draw time (names via `store.name(id)`, settings from `Model` by
  id).
