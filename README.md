# navi

Serial Experiment #0

A 3D viewer for streaming time-series data. Publishers send transforms, poses, meshes,
point clouds and paths over a [flatbuffers protocol](proto/schema/navi.fbs); navi renders
them with wgpu, natively and in the browser (wasm), on top of a small Elm-architecture
runtime.

```sh
just run-cli   # native viewer with synthetic data (needs the nix dev shell for flatc)
```

Docs: [architecture](docs/ARCHITECTURE.md), [todo](docs/TODO.md).

## AI usage

**AI:W** on the [0RWX](https://www.namtao.com/0rwx/) scale: the design and most of the
code are human-written; AI is used for review, design discussion, docs, tests and
isolated edits that are checked by hand.
