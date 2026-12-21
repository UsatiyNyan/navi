# MVU Runtime for 3D Streaming Visualization — Architecture

Rust reimplementation of the Elm architecture, Lustre-flavored, driving a 3D
visualization of streaming time-series data (poses, transforms, meshes, point clouds,
paths) sent by publishers over a flatbuffers protocol.

**How to use this doc:** it records the decisions and why; the code is the reference for
the rest. "Open questions" are deliberately unresolved; these are decisions for me to
make, not for an assistant to make on my behalf. If you're an AI reading this, raise the
tradeoffs, don't pick. Action items: [TODO.md](TODO.md).

## Code map

| Part | Where |
|---|---|
| TEA runtime (app, queue, effects, capabilities) | [lib/src/tea/](../lib/src/tea/) |
| Window/GPU lifecycle, frame begin/end | [lib/src/render/lifecycle.rs](../lib/src/render/lifecycle.rs), [lib/src/render/handle.rs](../lib/src/render/handle.rs) |
| Stores: interner, timeline, topics, transforms | [lib/src/buffer/](../lib/src/buffer/) |
| Bootstrap (native, wasm) | [app/src/lib.rs](../app/src/lib.rs), [app/src/platform.rs](../app/src/platform.rs) |
| Conductor | [app/src/conductor.rs](../app/src/conductor.rs) |
| Model, messages, `Resources`, ingest | [app/src/app.rs](../app/src/app.rs) |
| Synthetic source | [app/src/synthetic.rs](../app/src/synthetic.rs) |
| Render loop | [app/src/visualization/mod.rs](../app/src/visualization/mod.rs) |
| Batches | [app/src/visualization/batch.rs](../app/src/visualization/batch.rs) |
| Shader, GPU buffers | [app/src/visualization/shader/](../app/src/visualization/shader/) |
| Stored payload types, static meshes | [app/src/visualization/data.rs](../app/src/visualization/data.rs), [app/src/visualization/mesh.rs](../app/src/visualization/mesh.rs) |
| Wire schema, codegen | [proto/schema/navi.fbs](../proto/schema/navi.fbs), [proto/build.rs](../proto/build.rs) |

`app`'s modules only compile on wasm or with `--features native-cli` (see
[justfile](../justfile)).

---

## The core insight: three layers

One mechanism (`view` → tree → diff) can't carry two workloads with opposite
characteristics: rare, small UI changes and torrential homogeneous data. **Split by rate
and volume, not by paradigm.**

1. **MVU, control state** (`app::Model`): playback, cursor, topic settings, root frame.
   Small, no GPU handles, no sample bytes. Litmus test: **`update` must run headless in a
   test with no GPU at all.** If a field breaks that, it belongs in Layer 2.
2. **Data as a resource** (`app::Resources`): time-indexed CPU stores, owned by the
   conductor, written only by ingest. The Model never contains it; it gets metadata
   notifications (`Message::Ingested`).
3. **The renderer** (`Visualization::render(&Model, &mut Handle, &mut Resources)`): the
   Model is read-only, so the renderer can't corrupt control state. Retained and
   imperative, the one place side effects belong. Nothing in the 3D scene is diffed.

UI chrome is planned separately (see "UI chrome"). Whatever describes it must borrow the
Model (`Fn(&Model) -> …`), never consume it; a `view` returning `()` has secretly become
an imperative do-er.

---

## Runtime

- **One impure `Conductor`** implements winit's `ApplicationHandler` and owns the TEA app,
  the render lifecycle, the visualization and `Resources`. It holds all policy. The event
  loop belongs to bootstrap code, not to the conductor.
- **Everything external enters through `EventLoopProxy<ConductorMessage>`** (domain
  messages, ingest bytes, render init). It's the async / cross-thread boundary; the
  conductor handles each on the event-loop thread.
- **Turns:** `about_to_wait` drains the queue through `update`, starts the returned effects, and requests a redraw if anything was processed. `RedrawRequested` calls render. Render is never called from `update` or from an effect.
- **No redraw outcome from `update`:** a processed message is taken as a change. Instead of reporting no-ops, don't send them: a source that would only produce no-op messages shouldn't run.
- **Clock:** a `Tick` subscription, wanted only while `Playing` or camera movement is held, so a paused, idle app doesn't tick. `dt` is measured between wakes; a late wake skips the missed ticks instead of bursting.
- **`render::Lifecycle` knows winit and wgpu, not TEA.** Initialization is async and
  independent of suspend/resume; suspend drops nothing.

### Queue

- Exists for **serialization, not speed**: `update` never re-enters itself. The path is
  cold (a handful of messages per frame; sample data never flows through it).
- Single-threaded is what buys `Rc`/`RefCell` instead of `Arc`/`Mutex`. Only the conductor
  enqueues; background tasks go through the proxy.
- `pop()` releases the borrow before `update` runs, so emission during a drain lands in a
  later pop instead of a `RefCell` panic.

### Effects and capabilities

- **`Box<dyn FnOnce(&Capabilities)>`**: an effect is a setup/spawn call that must
  consume itself to **move its captures out** into the task it spawns. `Fn`/`FnMut` only
  lend `&self`, so captures stay trapped.
- **Capabilities are borrowed only during setup and hand out `Weak`s.** A detached task
  never keeps the runtime alive: runtime gone ⇒ `upgrade()` fails ⇒ the task no-ops. A
  runtime liveness check; a compile-time lifetime is impossible here.
- **`Ext` is an app-defined capability `tea` only passes through.** The app's `IngestExt`
  exposes only `ingest(bytes)`, so effects can't send `RenderInitialized` and the like.
- Capabilities don't expose the Model or render state.
- **Effects are one-shot; long-lived sources are Elm-style subscriptions.** Lustre-style effects alone leave teardown owned by hand. `Model::subscriptions(&self)` declares the wanted sources as data (`type Sub: Eq + Hash + Clone`); the descriptor is the identity: still wanted → keeps running, gone → cancelled, parameters changed → restarted. The Model holds no handles and never starts or stops anything.
- **`App` reconciles** after `new()` and after each turn that processed a message. `SubscriptionHandle` aborts on `Drop` (a bare `AbortHandle` doesn't), so removal and dropping `App` both cancel; on wasm a cancelled timer still fires once, into a dropped future.

### Platforms

- Winit owns the main thread everywhere.
- Native: background Tokio multi-thread runtime; tasks and pointers are `Send` (`Arc`).
  Never put the blocking `run_app` inside a current-thread Tokio runtime: Tokio's local
  tasks would stop being polled.
- Wasm: `start(canvas)` hands the conductor to winit's web loop; `spawn_local`, no `Send`
  (`Rc`), tasks may capture JS values.
- Time: monotonic time goes through `platform` (`std::time::Instant::now()` panics on wasm). Wall-clock `buffer::Timestamp::now()` is ms resolution and not monotonic on wasm, so never for `dt`.

### Render is *not* an effect

Tempting (both impure, both runtime-driven) but wrong on three counts:
- **Cardinality**: effects are discrete and resolve; render is a continuous obligation.
- **Clock**: effects run after `update` (per message); render runs on requested frames.
- **Access**: effects get host capabilities but no render state; render needs `&mut` GPU
  state. Making render an effect would entangle the two layers.

Effects feed the loop (output: messages). Render reads the world (output: pixels).

---

## Data path

### Single writer, metadata to the Model

An effect produces wire bytes → `ext.ingest` → the conductor writes `Resources` (the only
writer) → it enqueues `Ingested` (time range, new topic ids), created *after* the
write → `update` folds the metadata → render reads `Resources` at the cursor.

**The Model is a message board between the pure and impure worlds.** `update` writes
notes; the renderer reads them and acts. They never call each other, and `update` never
gets mutable access to resources. Bulk data moves as bytes through the proxy, never
through `update`.

### Wire protocol ([navi.fbs](../proto/schema/navi.fbs))

- **Flatbuffers**: the app is a sink for many publishers in possibly other languages, so
  the schema is the contract (and may become a shared package). `flatc` runs at build
  time.
- **`UpdateType` is wire semantics**: the publisher says how a topic mutates. `Snapshot`
  replaces the topic's data, `Incremental` appends to it.
- Frames are strings on the wire (they mean something outside the viewer) and interned at
  ingest. A transform without `ts` is static.
- Evolution rules: append fields only, deprecate instead of removing, structs are frozen.
- **Two types on purpose**: the wire form (strings) vs the stored form (`FrameId`,
  render-ready vertices in [data.rs](../app/src/visualization/data.rs)). A wire change only
  touches ingest.

### Ingest ([app.rs](../app/src/app.rs) `ingest`)

- Verify once, in the conductor, with the safe `root_as_envelope`; read through the
  generated accessors straight into stored types (no owned wire structs).
- **Wire input never panics**: bad stamps drop the sample, a bad envelope drops the
  payload, both logged.
- No `&Device` needed, so ingest is testable headless and data can arrive before the GPU
  exists.

### Playback and time range

- **The mode decides where the range comes from.** `Live`: the local cache is the only
  storage, so the range is what's held, the last `eviction_window` of sample stamps;
  `LogMetadata` is ignored. `Log`: the publisher knows the whole log, so the range is
  `LogMetadata`; sample stamps are ignored.
- **The scrubber is an offset into the range**, not a timestamp, so a slider maps onto
  `0..duration` directly. When the `Live` window slides, the offset shifts to stay on the
  same stamp until that stamp leaves the window.
- **`Live` may run ahead of the data**: while playing, the scrubber follows wall time past
  the newest stamp (render holds the last sample). Catching up at a speed above 1 drops
  back to 1 at the edge.
- **In `Log`, a `LogMetadata` is a restart**: it replaces the range and rewinds, even for
  the same range, and the stores reset with it.

### Stores ([lib/src/buffer/](../lib/src/buffer/))

- **`lib` is generic** over payload and transform types and knows no wire or GPU types.
  What a payload *means* (type mismatch, combine policy) is `app`'s.
- **One `TopicStore<D>` per payload type** (fields of `Resources`), mirroring the wire's
  per-type vectors and the per-type renderers. **`TopicId<D>` is typed by its store**, so
  `pcl_topics.get(pose_id)` doesn't compile. The same name may exist in several stores.
- **A name is interned only when its timeline is created**, so an id exists iff its data
  does and lookups by id are infallible. Ids are dense, in arrival order, never reused
  (`len()` doubles as a change counter).
- **Eviction is explicit, around the cursor**, never driven by inserts. A `margin` keeps
  samples just outside the window (hold-last before, interpolation partner after).

### Transforms ([transform.rs](../lib/src/buffer/transform.rs))

- **A timeline per child frame** (tf2-style), plus timeless static edges. Each sample
  carries its parent, so reparenting over time works. Geometry frames live in the same
  interner.
- **Edge lookup** (one hop): interpolate between samples with the same parent, never
  across a reparent; hold the last sample after the end (no max age); before the first
  sample → error.
- A child switching static ↔ dynamic: the latest kind wins and the old one is returned as
  a diagnostic, never a panic (two publishers, bag replay over live).
- **`TransformBatch`, fresh each frame, hands out GPU slots**: `request(frame, ts)` returns
  the index `Instance.frame` uses; only requested frames get slots. Resolution goes
  through the common ancestor with the root, so a broken edge above it doesn't fail frames
  that don't need it. Errors are memoized too (a frame used by 1000 instances is walked
  once). Iterative walk, cycle detection on a small path, no recursion on wire input.
- **Time mode is the caller's**: pass each sample's stamp (exact placement) or the cursor
  for everything (one slot per frame). `lib` has no mode.
- `MEMOIZE` (also memoize intermediate frames) is a const parameter until a benchmark
  picks the default.

### Static meshes ([mesh.rs](../app/src/visualization/mesh.rs))

- **One store, one id space**: a `mesh_id` is interned the first time it's seen, from an
  instance or from metadata. Instances seen before their mesh are skipped until it
  uploads.
- **Render drains the pending CPU meshes**, so the CPU copy is freed after upload.
  Re-sent metadata re-uploads (last wins).
- **Built-in meshes live in the same store**: `Visualization::new` registers the pose
  gizmo there, so poses draw through the static mesh batch with no extra pipeline. Their
  ids use the reserved prefix `navi_internal/`, so publisher `mesh_id`s can't take them.
- Only device loss drops GPU buffers. Topics and tf rebuild from the CPU stores; static
  meshes would need a re-request from the publisher (not in the protocol yet).

---

## Rendering ([visualization/mod.rs](../app/src/visualization/mod.rs))

- **Event-driven redraw, not clocked.** No messages ⇒ no redraw ⇒ genuine idle. Frame rate is an emergent ceiling, never a floor.
- **No scene diffing.** Camera changes only the view matrix; data changes are known deltas
  (`Snapshot`/`Incremental`). This only holds because data is not in the view tree.
- **Each buffer region is written at most once per frame.** `queue.write_buffer` is
  deferred: every write queued before a submit lands before that submit's draws, so N
  writes to one region → every draw sees the last one. Hence gather → upload → record.
- **`begin_frame` comes before gathering**, so a skipped frame (minimized, occluded)
  doesn't fill the batches.
- **Uploads happen before the pass opens**: a reallocated storage buffer rebuilds its bind
  group, and `GpuBuffer::extend` records a copy into the encoder that an open pass
  borrows.
- **Shared bind groups, one pipeline per primitive**: every pipeline is built from one
  layout (`UnlitBindings`); the pass sets the groups once, then switches pipelines.
- **One instance buffer for all meshes**, one TF frames array per frame.
- **Point clouds are camera-facing quads**: WebGPU has no point size, so each point is
  expanded in clip space, sized in pixels. The size is at least 1, so there is no
  separate `PointList` pipeline.
- **Incremental accumulates**: each topic is walked back to its last `Snapshot`, then
  drawn oldest first from it (`range_from_snapshot`), so an append extends the batch's
  cached prefix.
- wgpu 30 panics on empty buffer slices, so empty batches and index-less meshes are
  skipped.

### Camera and world up ([camera.rs](../app/src/visualization/camera.rs))

- **Camera frame**: glam's right-handed view convention, `−Z` forward, `X` right, `Y` up.
- **Camera state is on the Model**, `Fly` or `Follow` (attached to a pose, `eye` and
  yaw/pitch in its frame). The view is the inverse of the camera pose: no target and no
  `look_at` up vector.
- **World up is a viewer convention (`camera::UP = Y`), not a data conversion.** Transforms
  are relative, so a publisher's tree (ROS `Z`-up or `Y`-up) is stored and rendered as
  sent. Only what assumes an up depends on it: the yaw axis, fly up/down and a path's
  default normal (stored as `None` at ingest, resolved at render, so ingest doesn't need
  the Model). One up per session; making it a setting the publisher declares in
  `LogMetadata` is in TODO.md.

### Batches ([batch.rs](../app/src/visualization/batch.rs))

- **Static meshes: sort by mesh id, not dense buckets.** No `reserve(mesh_count)`, cost
  grows with instances drawn rather than meshes loaded. Order within a mesh doesn't matter
  for opaque, depth-tested geometry. Scratch `Vec`s are reused, so steady state allocates
  nothing.
- **Dynamic meshes: one packed VB/IB for all topics**, sub-ranges drawn with
  `base_vertex`/`first_index`, one instance each (the vertices carry the placement).
- **Point clouds: one packed storage buffer for all topics**, one instance and one draw
  per cloud.
- **Prefix cache against the previous frame** (dynamic meshes and point clouds): the
  shared prefix of this frame's and last frame's `(topic, ts)` entries is already on the
  GPU (offsets are cumulative, so the same prefix means the same layout). Unchanged frames
  upload nothing; otherwise upload from the first difference, growing with a GPU-side
  copy. Topics are concatenated, so only appends to the last topic stay cheap; an append
  to an earlier one re-uploads every topic after it.
- **The instance buffer is rewritten every frame**: TF slots depend on request order, so
  an unchanged entry can get a new `frame`.

---

## UI chrome (planned, not built)

- **Two UIs, one contract.** Web: DOM + JS (HTML/CSS, Tailwind) over the canvas. Native:
  Blitz as a library (`blitz-dom` + `blitz-paint` + `anyrender_vello`, without
  `blitz-shell`), the same HTML and Tailwind-compiled CSS with no JS; the conductor keeps
  the loop and composites the UI texture over the 3D pass. Both only read a `UiState`
  snapshot and only send `Message`s, so behavior can't diverge; with no JS on native, web
  JS only binds events and renders `UiState`.
- **`UiState` is derived, never stored**: `ui_state(&Model, &Resources) -> UiState`
  (playback, cursor, scrubber range, topic names and settings; names live in `Resources`,
  hence both). Tested headless once, for both UIs. The Model stays the only source of
  truth; a UI keeps no state beyond the gesture in progress.
- **UI events are an outside source**, like ingest: a press enters through the
  `EventLoopProxy` as a `Message`, and `update` stays the only writer. Both UIs are
  retained: the press comes from event dispatch, nothing runs during render.
- **Web goes through the wasm host API** (TODO.md): `send` (JS → `Message`, via the proxy)
  and `UiState` pushed to a JS callback after a turn that changed it, never polled. The
  DOM gets the pointer first (overlay container `pointer-events: none`, controls `auto`);
  misses fall through to the canvas.

---

## Other decisions

### Not an ECS

A tree whose nodes *own* their attributes is the composite pattern, the *opposite* of
ECS, whose defining property is components living outside the entity in per-type arrays,
iterated by systems. There are no systems here; there is `update`. Importing the label
invites systems to fight `update` for ownership of logic. The per-type stores look
ECS-ish but are just storage: ingest writes, render reads.

### `lib` vs `app`

`lib` is generic (TEA runtime, render lifecycle, stores, transform resolution) and doesn't
depend on `proto`. `app` owns everything concrete: Model, conductor, ingest and its
policies, payload and transform math types, shaders, batches.

### Rejected (don't revisit without a new reason)

- **One store with a closed enum over payloads** (+ a `TopicInterface` trait): the wire
  and the renderers are per type, so the enum only merged what both sides keep apart and
  forced ingest to re-check the variant.
- **A generic `push` in `lib`** deciding what happens on a type mismatch: topic policy
  belongs to `app`.
- **Interleaving GPU writes and draws** (per-batch offsets, or `StagingBelt` + copies
  between passes): needs capacity up front or extra passes; gathering first is simpler.
- **A GPU mesh cached per dynamic-mesh entry**: per-message buffer creation, per-draw
  rebinds and GC; below ~100k visible vertices re-copying is noise.
- **Converting publisher data to the viewer's axis convention at ingest**: a change of
  basis is `C·T·C⁻¹` per edge and `C·v` per vertex, across every type and field;
  per-vertex cost, easy to get wrong, and stored values stop matching the wire. A world-up
  setting does the job (see "Camera and world up").
- **Expanding paths into triangles on the CPU**: multiplies stored and uploaded data and
  bakes in the width.
- **Other native UIs** (instead of Blitz): Dioxus (signals next to the Model, `dx`
  tooling, `dioxus-native` owns the winit loop); egui (immediate mode: input waits on a
  frame and render would emit messages; looks match web only through tokens); an own
  `Element` tree (the most work).

---

## Open questions — mine to decide

1. **Camera is a mode machine**: one finger = orbit an object, two fingers = fly and snap
   out of orbit. Orbit→fly is determined. **Fly→orbit is underdetermined**: no pivot
   exists in fly state. Raycast the look direction, world origin, nearest data point, last
   target, a followed pose? A UX call disguised as a math problem, and it decides whether
   picking is needed at all.
2. **Debounce/coalescing — parked.** When revisited: push or pull? Does the frame boundary
   signal the coalescer to flush, or does the drain loop pull from it?

---

## Status

Principle: **build the impure spine first with fake data, prove the loop turns, then hang
real subsystems off it.**

| Phase | Work | State |
|---|---|---|
| 0 | winit + wgpu window, survives resize | done |
| 1 | MVU spine: Model, queue, drain-and-fold | done |
| 2 | Spine wired to the window: messages gate redraws | done |
| 3 | Effects + a fake source | effects, `tea` subscriptions and the clock as a subscription done; the synthetic source runs once at init (not on a timer yet) |
| 4 | First geometry with a real VP matrix | done |
| 5 | Camera as control state: orbit, then fly, then fly→orbit + picking | state on the Model, both modes, view from the pose, drag/fov/keyboard done; mode switching, fly→orbit and picking open |
| 6 | Time-indexed buffer layer, ingest, rendering at the cursor | stores, ingest, transforms, static + dynamic meshes, point clouds, paths (SDF and miter joins), cursor, follow pose, pose gizmos done; eviction open |
| 7 | UI chrome: DOM + JS on web, Blitz on native | not started |

Camera sub-order: single-mode orbit → both modes in isolation → orbit→fly → fly→orbit
(needs the pivot decision) → picking (only if the pivot decision requires it).

---

## Learning mode

I'm using this project to learn software design, architecture, and Rust. Socratic mode:
ask questions, give hints, point at documentation, don't hand over finished code. Concrete
answers with links to resources. Push back when I pattern-match to the wrong abstraction —
that happened with ECS, with "render is an effect," and with `view -> ()`, and catching it
each time was the useful part.
