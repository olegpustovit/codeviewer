# codeviewer development guide

codeviewer is a read-only native code browser in Rust. The Cargo workspace is the repository root; `crates/` holds
`cv_core` (model, resolution, layout, graph; no I/O, no dependencies), `cv_index` (tree-sitter extraction, cache, git,
language-server client) and `cv_app` (the window; binary `codeviewer`). PXUI lives in the `pxui/` submodule with its own
AGENTS.md and gate; codeviewer depends on its public, host and open crates by path and is not a workspace member there.

## The pxui submodule

- Clone with `git clone --recurse-submodules` (or `git submodule update --init`).
- The binary loads `libpxui` at run time (never the `static` feature). `make lib` or `cargo t` builds it into
  `target/<profile>/` first; a plain `cargo build` works once it exists.
- Never name a crate under `pxui/crates/private`. `tools/check-deps.sh` refuses it.
- If PXUI lacks something or is slow, fix PXUI, following pxui/AGENTS.md and its full gate; then commit the new
  pointer here. `tools/check-pxui-remote.sh` refuses a pointer that is not on the PXUI remote.
- No hosted CI, no pull requests: validate with `make check` and push to `main`.

## Rules

- The window thread never reads a file, runs git or parses: that is the worker's job (`cv_app/src/world.rs`).
- No heap allocation in a warm frame: painting, layout, hit-testing, panning, zooming. Measure with `make bench`; the
  end-to-end test asserts a settled frame allocates nothing when built with `--features cv_app/counting`.
  Text that changes every frame is set in grid glyphs (`draw::glyphs`), not shaped.
- Never show a status that was not observed. Absent features say they are absent.
- A canvas is not clipped by its own node: each region is a clipping stack with the canvas node inside (`region` in
  `main.rs`).
- Colours come from `cv_core::color::Palette`; no gradients, shadows or rounded corners.
- Nothing from a private repository goes into this one: not code, not screenshots, not names. `tools/shots.sh` is
  run on a public checkout.

## Commands

`make dev`, `make check`, `make bench DIR=<repo>`, `cargo t -p <crate> [filter]` (time-bounded: 5 s a test),
`target/debug/codeviewer <repo> --shot out.png --script 'select:name; zoom:7'` to draw a scripted frame into a hidden
window (steps are listed in `cv_app/src/script.rs`).
