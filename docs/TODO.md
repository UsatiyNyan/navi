# TODO

Open action items, then designs for planned work. How things work today is in
[ARCHITECTURE.md](ARCHITECTURE.md); its "Open questions" are decisions still to make.

## Render

- [ ] Streamed geometry, left: paths (ingested, not drawn). Steps below.
- [ ] Materials (`GpuMesh` has none; an enum over vertex layouts at the mesh level, so one
      `MeshStore` keeps one interner).

Next, in this order (design in "Planned: paths"):
- [ ] Path on the GPU: world-space ribbon expanded in the shader.
- [ ] Offsets in `EntriesBookkeeping`: each entry stores its start offset,
      `(topic, ts, O)` (`O` is the first vertex for pcl and path, first vertex + first
      index for dmesh), compared by `(topic, ts)` only, since equal prefixes have equal
      offsets. `finalize` returns the first changed entry's offset (`None` = all cached),
      so the upload no longer reads `draws[cached_count]` and draws are a plain per-batch
      `Vec`, several per entry for path (one per polyline). Buffers and instances stay
      per batch, not generic.
- [ ] Per-topic packed ranges in the dmesh and pcl batches. Entries are concatenated
      across topics and the cache keeps only the longest unchanged prefix, so only
      appends to the last topic are cheap: an append to an earlier topic re-uploads every
      topic after it.

## Camera

Camera as control state; one mode first (orbit), then the two-mode machine, the fly↔orbit
snap and picking, in that order (open questions 2–5 in [ARCHITECTURE.md](ARCHITECTURE.md)).

- [ ] `fovy: 45.0` in `Visualization::new` goes to glam's `perspective`, which takes
      radians (45 rad ≈ a 58° view). Use `45f32.to_radians()`.
- [ ] Pointer drag → orbit around `target`.
- [ ] Keyboard movement.

## Sources & ingest

- [ ] A clock: nothing sends `Message::Tick`, so `Playing` never advances, and nothing
      requests a redraw unless a message arrives. A timer effect (Tokio on native,
      `setTimeout` on wasm) that emits `Tick` while `Playing` (and while `Live`, if
      sources stay quiet).
- [ ] Synthetic source on that timer: today `synthetic::live` ingests everything once at
      init, with the update_type test steps stamped ahead of time (`now + k·5s`). `Live`
      puts the cursor on the last stamp, so only the final step of the last cycle shows.
      Send each step when it's due instead.
- [ ] `conductor.rs`: a failed ingest is only logged; also tell `tea` with a message.
- [ ] Log switch resets everything: `Resources::default()` (all stores + `MeshStore`), the
      scrubber range, and `Model::topics_metadata` (ids restart at 0, so old entries
      would attach to new topics; `or_insert` hides it). One explicit reset message.
- [ ] Real source (ws) on the same path as the synthetic one: an effect that forwards
      bytes through `ext.ingest`.
- [ ] Sink → publisher requests in `navi.fbs`: re-request ranges dropped by eviction, and
      static mesh metadata after a device loss.

## Eviction

- [ ] `Resources::evict_around` exists but is never called, and takes one `margin` for
      everything. Pick it per store inside: `tf_store` ≥ 1 (hold-last), latched data
      (static mesh instances, paths) 1. Keep a topic's last `Snapshot` (its later
      `Incremental` items build on it).
- [ ] Call it once per frame around the cursor (`model.scrubber`).

## Model / settings

- [ ] `TopicSettings` (visible, color, per-type options): grow `Model::topics_metadata`
      (`HashMap` per store, `enabled` only today). Reset per-type options if the topic's
      data is replaced. Merge new topics with `insert` + `debug_assert!(prev.is_none())`
      instead of `or_insert`, which hides a reset that didn't clear the table.
- [ ] `root_frame` (hardcoded `/base_link`) becomes a setting, plus
      `frame_time: FrameTime { Sample, Cursor }`.
- [ ] World up: `Model::world_up` exists, but nothing reads it yet.
  - [ ] camera `up` from `world_up` (hardcoded `Vec3::Y` in `Visualization::new`)
  - [ ] default `camera_offset` from `world_up` ("behind and above" assumes `Y` up)
  - [ ] path normal: resolve `Path.normal: None` to `world_up` at render
  - [ ] publisher declares it: append an up field to `LogMetadata` in `navi.fbs`, and
        `Ingested` carries it to the Model

## UI chrome

- [ ] `view` → small `Element` tree (panels, legend, buttons), composited over the
      viewport. Decide how UI hit-testing coexists with 3D picking (which layer gets the
      pointer event first?).
- [ ] Topic list (per store, enable toggles), built from `Resources` at draw time (see
      "Filtering").
- [ ] Scrubber + playback controls sending `Scrub` / `SetPlayback` (no sender exists yet).

## Robustness

- [ ] Errors with meaningful context everywhere (`Result`s instead of `unwrap`/`todo!`).
- [ ] `render::Lifecycle::resume` on `GpuState::Failed` is `todo!()`.
- [ ] `Visualization::resize` and the conductor's resize branch ("this smells"); the
      texture helpers in `texture.rs`.

## Profiling

- [ ] Frame counter / frame time.

## Wasm host API

`start(canvas)` exists and runs the same conductor. Later, in phases:
- [ ] `send`: enqueue messages from JS/UI events.
- [ ] A way to feed a source from JS (or a ws source inside wasm).
- [ ] `snapshot`/`view`: read model-derived output from JS, if the UI lives outside.

## Deferred

- [ ] GPU device loss: needs the sink → publisher request (above) and a lost state in
      `GpuState`; until then a device loss means blank static meshes.
- [ ] Benchmark `TransformBatch` with `MEMOIZE` true vs false and pick the alias's default.
- [ ] Floating origin for large coordinates (UTM etc.): subtract the followed pose (or the
      camera target) in f64 before the `GpuTransform` f32 cast.
- [ ] Path with its width in pixels: a screen-space variant of `vs_path`. (A width set in
      the UI is already free: it's `PathInstance.width`.)
- [ ] Skip redraws when nothing changes (measure first). See "Skipping redraws".
- [ ] `batch::DynamicMesh::push`: decide per entry whether it's in the cached prefix and
      skip the CPU copy. Arenas / ring buffers for VB/IB (TODO at the top of `batch.rs`)
      only if profiling asks.
- [ ] Extrapolation past the last tf sample (we hold instead), max age for stale edges.
  - [ ] Extrapolate transforms
  - [ ] Extrapolate and interpolate poses
- [ ] Hiding `TopicId::from(u32)` / `FrameId::from(u32)` behind a sealed trait.

---

## Planned: paths

Reuses the prefix-cached packing (`EntriesBookkeeping` with offsets, one entry per item)
and the shared `UnlitBindings` groups, as the point cloud does.

World-space ribbon expanded in the shader; nothing is expanded on the CPU, so stored and
uploaded data stays at the original points, and a width set in the UI is free.
- Points: packed `UnlitVertex` in a storage buffer, as for the point cloud
  (`GpuBufferWithBinding::extend` rebinds on realloc).
- `PathInstance { normal, frame, width, first, last }`, one per polyline (from `starts`),
  global and inclusive point indices, at vertex buffer slot 0. No per-vertex buffer.
- Draw `6 * first .. 6 * last`, instance `k..k+1`, per polyline. `vs_path`:
  `vertex_index / 6` is the segment, `% 6` the quad corner. Neighbours are clamped to
  `first..=last`. Offset `side(normalize(next - prev))`, lengthened by
  `1 / max(dot(side, seg_side), 0.25)` (miter, clamped for sharp turns). Expand in the
  frame's local space, then apply `frame_tf`. A joint vertex is computed identically by
  both segments, so there are no gaps.
- Pipeline: `cull_mode: None` (the winding depends on the viewing side).

## Skipping redraws

Skipping `Tick` itself doesn't work: the cursor and the scrubber still move. What can be
skipped is the redraw, by waking at the next moment the scene can change:
- after a render, if `TransformBatch` interpolated any edge → next display frame;
  otherwise → the earliest stamp after the cursor across all timelines and dynamic edges
  (`Timeline::query_next`);
- in `Playing { speed }`, wake at `(next_change - cursor) / speed`
  (`ControlFlow::WaitUntil`); `Live` is already event-driven (redraw on `Ingested`).

Pays off only for sparse logs, slow playback and `Paused`.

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
- [x] Follow pose: `Model::follow_topic: Option<TopicId<Pose>>`. The camera is
      `root←pose ∘ camera_offset` (the offset lives in the pose frame), or `camera_offset`
      from the root when nothing is followed; `set_mvp` runs every frame.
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
