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

Apple M-series, macOS, release build, PXUI's own repository (535 files on the map, 228k lines, 15.6k symbols). These
were taken on 2026-12-19 while the machine was busy with other work (load average 25 to 35), so every time here is
an upper bound, and none of them was repeated on a quiet machine.

| | PXUI |
|---|---|
| later opens, from cache: start to first map frame, five runs | 238 to 535 ms |
| first open, nothing cached | 2.1 s |
| reading and resolving the index, from cache | scan 85 ms, resolve 186 ms, layout 4 ms, flow 4 ms |

Frames, from `make bench` (build and paint on the window thread; allocations counted by PXUI's counting allocator on
both sides of the library boundary):

| | build + paint, median / p95 | allocations per frame, median / worst after warm-up |
|---|---|---|
| nothing changes | 0.05 / 0.05 ms | 0 / 0 |
| pan across the whole repository | 0.48 / 1.19 ms | 0 / 48 |
| zoom through every level, first time | 2.00 / 6.16 ms | 388 / 2759 |
| zoom through every level, again | 0.94 / 3.76 ms | 0 / 1055 |
| pan over source text | 0.35 / 0.47 ms | 0 / 36 |
| source text, nothing changes | 0.25 / 0.26 ms | 0 / 0 |
| change the selection | 1.63 / 4.82 ms | 789 / 1358 |

A settled frame allocates nothing, and the end-to-end test fails if one does. That is the only allocation claim that
holds: panning and zooming are zero at the median but some frames allocate (tiles and text entering the view), and
every selection change allocates several hundred times. `make bench` reports these numbers and does not yet fail on
them.

The test suite is 93 tests, nine of which open a window; in a quiet moment it takes 9 s of test time. Each window test
has 5 s under PXUI's runner and can time out when the machine is loaded.

## Decisions

- **Canvas-drawn panels.** The map is a custom drawing by nature, and the other panels share its selection, colours
  and hit-testing, so all of them are painted by the app inside PXUI canvases. PXUI's widgets are not used.
  The cost is listed under "What is not done": hand-made text entry and scrolling, and an accessibility tree that
  stops at the panels. Building the panels from PXUI's own widgets is the intended direction.
- **Dependencies.** `tree-sitter` and nine grammar crates are the only third-party code the app chose; they are most
  of the build time and are what makes the index language-agnostic and tolerant of code that does not compile.
  Everything else (JSON for the language-server client, PNG writing, the cache format, fuzzy search, diff parsing,
  syntax colouring) is a few hundred lines each in this repository. Git is used by running `git`.
- **Language servers are optional and never automatic.** A server is started only from the project panel. Once one
  runs it is asked first for definitions and uses, and the index answers when it has none; the status line says
  which answered.
- **Same setup as Rays and Splice**: MIT, pinned toolchain, PXUI as a submodule loaded dynamically, `cargo t` through
  PXUI's deadline-enforcing test runner, no hosted CI (validation is `make check`), warnings denied.
- **Screenshots** show PXUI's own public source. Nothing from a private repository is in this one.
- **Tests fall back** rather than fail when a tool is absent: the language-server test checks nothing without clangd.

## What is not done

- macOS on Apple Silicon is the only platform built and run. PXUI itself has Vulkan back ends for Windows and Linux;
  this app was not built or run there, and its native gestures (pinch anchor, smart zoom) exist only on macOS.
- Nobody has driven the app by hand through a checklist. Gestures are tested with real `NSEvent` objects decoded
  in-process; events posted through the window server were refused to the test process (no Accessibility
  permission). Scroll direction and pinch feel are the likeliest places to be wrong; PXUI's
  `cargo run -p pxui_sdl --example gestures` prints what a window really receives.
- The panels are drawn by the app inside PXUI canvases instead of being built from PXUI's widgets. So the jump and
  note fields take typed text, paste and backspace only (no caret movement or selection), scrolling is the app's own
  arithmetic with the system's momentum but no rubber band, and VoiceOver gets the panels' names and the selection,
  not their contents.
- Allocations: see the table above. Selection changes and some pan and zoom frames allocate, and the benchmark does
  not gate on it.
- Agents: sessions come from the gateway's list for this directory. A file is attributed to an agent only when its
  harness reports locations with its tool calls; in the sessions sampled none did, so in practice the map shows
  "changed on disk" marks without saying who.
- Language servers: clangd, gopls, rust-analyzer, pyright, typescript-language-server and sourcekit-lsp were run and
  answered correctly (`cargo run --release -p cv_index --example lsp_check`). jdtls and pylsp were not installed and
  were not run.
- Name resolution is still heuristic. On PXUI 31k of 113k name uses are too ambiguous to link and are left out
  rather than guessed; member calls resolve through the receiver's declared or constructed type when the index can
  see it. TypeScript path aliases are not followed.
- File watching polls modification times about once a second; it does not use the system's file events.

## Repository

`crates/` the three crates; `assets/fonts/` Schibsted Grotesk and Spline Sans Mono with their OFL licences;
`docs/` screenshots; `prototype/` the web prototype this was built from, for reference; `tools/` the checks and the
screenshot script; `pxui/` the submodule. Work goes straight to `dev`.

codeviewer is available under the [MIT license](LICENSE). The bundled fonts are under the SIL Open Font License.
