# codeviewer

A read-only code browser for reading a repository you did not write. One native window, four panels that follow one
selection: a file tree, a zoomable map of the whole repository, a call-flow chart and the source. It reads any git
repository, parses eight languages with tree-sitter, and needs no language server, build or configuration. It follows
the files as they change and returns to the view it was left in.

![The four panels on the pxui repository](docs/panels-light.png)

It is written in Rust on [PXUI](https://github.com/olegpustovit/pxui) and runs on macOS (Apple Silicon, Metal).

## Build and run

Install Rust through `rustup` (the toolchain file pins the version) and SDL3 (`brew install pkgconf sdl3`), then clone
with the pinned PXUI submodule:

```sh
git clone --recurse-submodules https://github.com/olegpustovit/codeviewer.git
cd codeviewer
make                                  # release build: target/release/codeviewer
make run DIR=~/src/some-repository    # or: target/release/codeviewer <directory>
make dev                              # debug build, the daily one
make check                            # PXUI boundary, formatting, clippy, tests
make bench DIR=~/src/some-repository  # frame times and allocations per frame
make install                          # codeviewer and libpxui under ~/.local
```

`codeviewer` with no argument opens the current directory when it is a repository, else the last one opened, at the
window size it was left at. The first open of a repository parses it and writes a cache
under `~/Library/Caches/codeviewer`; later opens read the cache and re-parse only files whose size or time changed.
Notes and the saved view (open panels and their widths, selection, flow start, camera, the review and its seen stops)
are kept per repository under `~/Library/Application Support/codeviewer`. `CODEVIEWER_DATA` moves both.

While the window is open the worker stamps every indexed file, the git index and HEAD about once a second: an edit,
a checkout or a commit re-reads the repository in the background, and the window keeps its selection and place.

## What it shows

| | |
|---|---|
| ![whole repository](docs/map-1-whole-light.png) | ![blocks](docs/map-2-blocks-light.png) |
| ![bars](docs/map-3-bars-light.png) | ![text](docs/map-4-text-light.png) |
| ![code](docs/map-5-code-dark.png) | ![flow and source](docs/flow-source-dark.png) |
| ![review](docs/review-dark.png) | ![project](docs/project-light.png) |

Every picture in `docs/` exists in light and dark and is drawn by the app itself (`tools/shots.sh`).

- **Map.** Every file is a tile sized by its length, grouped by folder, coloured by district. Zoom is continuous: far
  away tiles are plain, then symbol blocks appear, then one bar per line, then the text, then coloured code. Select
  something and the map tints what it uses (blue) and what uses it (vermilion), fading with distance, depth 1 to 6,
  in both directions or one. There are no connecting lines.
- **Flow.** Entry points grouped by kind (programs, HTTP handlers, commands, functions nothing calls). The chart's columns are
  calls away from the entry, its rows are districts, ribbons join adjacent columns. Helpers called from everywhere are
  counted and named, not followed. Selecting a symbol re-roots the chart at the nearest entry that reaches it.
- **Source.** Path, signature, documentation, who calls it and what it calls; the text with the symbol marked. Click a
  line to select the symbol there; cmd+click a name to go to its definition.
- **Tree.** Folders and files, and the top-level symbols of the current file.
- **Review.** A change set as a route through the changed symbols, in story order (contracts first, then logic, then
  tests), with the diff inline in the source and marks on the map. The change set is the working tree, what is staged,
  what is not staged, everything since any listed commit, one commit alone, or the branch against another branch;
  "review…" lists them. Reviews of uncommitted work are read again as the files change.
- **Comments.** Leave notes on lines, list them, copy them all as text with `path:line`.
- **Project.** What was indexed and how, per-language parser results, which language servers are on PATH and whether
  each started and answered, and the agents working here. Agents come from a local
  agentpack gateway when one runs on this machine: its live sessions in this
  directory are listed with their state, and the files their tool calls named get a solid corner mark on the map. Files
  that changed on disk since the window opened get a hollow mark, whoever changed them. With no gateway, no session
  or no reported files, the panel says exactly that.

## Keys

| | |
|---|---|
| type, or cmd+K | jump to a file or symbol by name |
| ← → | step through callers and callees |
| alt+← alt+→, cmd+[ cmd+], mouse back and forward | back and forward through selections |
| 1 2 3 4 | toggle tree, map, flow, source |
| 0 | fit the whole map |
| scroll wheel, pinch, or cmd+two-finger scroll; two-finger scroll or drag | zoom the map about the pointer or fingers; pan it |
| two-finger double tap (smart zoom) | frame what is under the pointer; again to go back |
| r | step through the uses of the selection |
| click, cmd+click | select; go to definition (a running language server answers first, else the index; the status line says which) |
| c | comment mode: click a line to leave a note; Enter saves, Esc cancels |
| tab, shift+tab | in a review: mark this stop seen and go to the next; go back |
| esc | close whatever is open, leave the review, clear the selection |

Dividers between panels drag to resize. Light and dark follow the system; `--light` and `--dark` force one.

## Architecture

Three crates, with PXUI as a git submodule:

- `cv_core` has no dependencies and no I/O. The model (files, symbols, references), name resolution that turns
  per-file facts into a graph (import-aware: a call resolves through what the file imports before it falls back to
  unique names, and edges the imports contradict are dropped), the map layout, dependency distances, the flow
  levels and chart, fuzzy search, a small lexer for colouring, notes, navigation history, diff parsing and the review
  route. Everything here is unit-tested.
- `cv_index` reads the world: `git ls-files`, tree-sitter extraction of symbols, references and imports for Rust, Go,
  C, C++, Python, TypeScript/JavaScript, Java and Swift (other files are shown as plain text), in parallel on scoped
  threads, with a per-repository disk cache keyed by size and modification time; git history and diffs by running
  `git`; an optional language-server client (JSON-RPC over stdio) asked first for definitions and uses when a server
  is running; and a client for the local agentpack gateway (HTTP on loopback, read-only).
- `cv_app` is the window. A worker thread does all reading, parsing, diffing and server traffic and sends results
  over a channel; the window thread never touches a file. The UI is PXUI: window, Metal renderer, text shaping, frame
  scheduling and clipped layout nodes. Each region (top bar, each panel, overlays) is one PXUI canvas whose contents
  the app paints directly, recording hit rectangles as it goes; input is hit-tested against the last frame's
  rectangles. Frames are drawn only when something changed.

The binary loads `libpxui` (PXUI's stable C ABI) at run time, as Rays and Splice do. It names only PXUI's public,
host and open crates; `make check` refuses anything else.

## Measured performance

Apple M-series, 8 performance cores, macOS, release build, a 1680×1000 window at 2x. Two repositories: PXUI (535 files
on the map, 228k lines, 15.6k symbols) and a private Go repository (1,600 tracked files). The machine was busy with
other work while these were taken (load average 30 to 40), so the start-up figures are upper bounds; the debug build
on a quieter machine opened the same repositories warm in 180 to 330 ms.

| | PXUI | Go repository |
|---|---|---|
| first open, nothing cached: window to first map frame | 0.96 s | 1.0 s |
| later opens, from cache: window to first map frame | 0.35 to 0.57 s | 0.36 to 0.42 s |
| of which reading and resolving the index | 0.23 s (list 33, cache 13, parse 4, resolve 131, layout 5, flow 9 ms) | |
| git history (in the background, after the first frame) | 0.11 s | |

Frames, from `make bench` on PXUI (build and paint on the window thread; presenting excludes waiting for the display):

| | build + paint, median / p95 | present, median | allocations per frame |
|---|---|---|---|
| nothing changes | 0.05 / 0.10 ms | not drawn | 0 |
| pan across the whole repository | 0.41 / 0.96 ms | 0.34 ms | 0 (median); one frame in the run made 55 |
| zoom through every level, first time | 0.69 / 2.17 ms | 0.24 ms | 196 (median): each file's text arrives and glyphs are cached |
| zoom through every level, again | 0.30 / 4.05 ms | 0.18 ms | 0 |
| pan over source text | 0.24 / 0.67 ms | 0.30 ms | 0 |
| change the selection | 2.17 / 4.71 ms | 0.18 ms | 862 (median) per selection |

Warm rendering, panning, zooming and hit-testing allocate nothing, in the app and inside PXUI: allocations are counted
by PXUI's counting allocator on both sides of the library boundary (`--features counting`), and the end-to-end test
fails if a settled frame allocates. Changing the selection does allocate (dependency distances, the tree's rows, the
flow chart, new strings to shape): it happens once per selection, not per frame, and fits in a frame, but it is not
zero. The worst single frames (up to 31 ms in one zoom run) happened under the load described above and were not
reproduced as a pattern; they are not explained.

Builds and tests on the same machine: clean debug build 63 s (PXUI 36 s, codeviewer 26 s, of which most is nine
tree-sitter grammars); clean release build 80 s; after editing a line in the app, 1 to 4 s; `cargo check` 3 s. The
whole test suite, 80 tests including four that open a window, takes 4 s of test time and 6.5 s by the clock.

## Decisions

- **Canvas-drawn panels.** The map is a custom drawing by nature, and the other panels share its selection, colours
  and hit-testing, so all of them are painted by the app inside PXUI canvases. PXUI's widgets are not used.
  The cost: no accessibility tree, and text fields are the app's own (jump and notes take typed text, paste, and
  backspace; there is no caret movement or selection inside them).
- **Dependencies.** `tree-sitter` and nine grammar crates are the only third-party code the app chose; they are most
  of the build time and are what makes the index language-agnostic and tolerant of code that does not compile.
  Everything else (JSON for the language-server client, PNG writing, the cache format, fuzzy search, diff parsing,
  syntax colouring) is a few hundred lines each in this repository. Git is used by running `git`.
- **Language servers are optional and never automatic.** The index answers first. A server is started only from the
  project panel, or by cmd+click when the index has no answer. The panel reports what actually happened.
- **Same setup as Rays and Splice**: MIT, pinned toolchain, PXUI as a submodule loaded dynamically, `cargo t` through
  PXUI's deadline-enforcing test runner, no hosted CI (validation is `make check`), warnings denied.
- **Screenshots** show PXUI's own public source. Nothing from a private repository is in this one.
- **Tests fall back** rather than fail when a tool is absent: the language-server test checks nothing without clangd.

## What is not done

- macOS on Apple Silicon is the only platform built and run. Nothing was tried on Linux or Windows.
- Real mouse, trackpad and keyboard use was exercised only through synthetic events in scripted runs; nobody has
  driven it by hand yet. Scroll direction, pinch feel and the input method are the likeliest places to be wrong.
- The language-server client is tested against clangd only. The other six servers are detected and started the same
  way but have not been run.
- MCP and live agents are not implemented; the project panel says so.
- Panel sizes and which panels are open are not remembered between runs; nor is a review's "seen" list.
- No file watching: use "read the repository again" in the project panel after the files change.
- Review covers the working tree, the last commit and the last five commits; an arbitrary range is not offered.
- No accessibility support (see Decisions).
- Name resolution is heuristic: on PXUI 49k of 135k name uses were too ambiguous to link and are left out rather than
  guessed. Method calls resolve by name and imports, not by type.
- In a narrow map panel the legend's depth chips are cut off; a flow chart wider than its panel scrolls sideways
  with no scrollbar to show it.

## Repository

`crates/` the three crates; `assets/fonts/` Schibsted Grotesk and Spline Sans Mono with their OFL licences;
`docs/` screenshots; `prototype/` the web prototype this was built from, for reference; `tools/` the checks and the
screenshot script; `pxui/` the submodule. Work goes straight to `dev`.

codeviewer is available under the [MIT license](LICENSE). The bundled fonts are under the SIL Open Font License.
