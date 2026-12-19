# codeviewer loads libpxui (the PXUI stable C ABI) at run time, as Rays and Splice do. Cargo cannot order a cdylib before a
# dependent's link, so 'lib' builds it first, into target/<profile>, where the binary's rpath finds it; 'cargo t' does the same.
#   make            release build: target/release/codeviewer
#   make dev        debug build (the daily one): target/debug/codeviewer
#   make run DIR=~/src/some-repo
#   make check      the whole gate: PXUI boundary, formatting, clippy, tests (with allocation counting)
#   make bench DIR=~/src/some-repo    frame times and allocations per frame, measured in a window
#   make install    codeviewer and libpxui under $(PREFIX)
PREFIX ?= $(HOME)/.local
PROFILE ?= release
DIR ?= .
CARGOFLAGS = $(if $(filter release,$(PROFILE)),--release)
PRODUCTS = target/$(if $(filter release,$(PROFILE)),release,debug)
PACKAGES = cv_core cv_index cv_app
OS := $(shell uname -s)
ifeq ($(OS),Darwin)
LIBSO = libpxui.dylib
LIBSONAME = libpxui.2.dylib
else
LIBSO = libpxui.so
LIBSONAME = libpxui.so.2
endif

.PHONY: build dev lib run check bench install

build: lib
	cargo build --locked $(CARGOFLAGS) -p cv_app

dev:
	$(MAKE) build PROFILE=debug

lib:
	@test -e pxui/Cargo.toml || git submodule update --init
	cargo build --locked $(CARGOFLAGS) $(LIBFEATURES) --manifest-path pxui/Cargo.toml -p pxui_dylib --target-dir target
	ln -sfn $(LIBSO) $(PRODUCTS)/$(LIBSONAME)

run: build
	$(PRODUCTS)/codeviewer $(DIR)

check:
	tools/check-deps.sh
	tools/check-pxui-remote.sh
	cargo fmt $(foreach crate,$(PACKAGES),-p $(crate)) --check
	cargo clippy -q --workspace --all-targets -- -D warnings
	cargo t --workspace --features cv_app/counting

# Counting builds of both sides of the library boundary, so the allocation columns are measurements.
bench:
	$(MAKE) lib LIBFEATURES='--features pxui_dylib/counting'
	cargo build --locked $(CARGOFLAGS) -p cv_app --features counting
	$(PRODUCTS)/codeviewer $(DIR) --bench
	@echo "note: target/ now holds counting builds; 'make' rebuilds the plain ones"

install: PROFILE = release
install: build
	install -d $(PREFIX)/bin $(PREFIX)/lib/codeviewer
	install -m 755 target/release/codeviewer $(PREFIX)/lib/codeviewer/codeviewer
	install -m 755 target/release/$(LIBSO) $(PREFIX)/lib/codeviewer/$(LIBSONAME)
	ln -sfn ../lib/codeviewer/codeviewer $(PREFIX)/bin/codeviewer
