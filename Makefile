.DEFAULT_GOAL := help

.PHONY: help run build release check lint lint-fix format format-check test dist install uninstall clean

VERSION := $(shell awk -F'"' '/^version *=/ { print $$2; exit }' Cargo.toml)
PREFIX ?= $(HOME)/.local
DIST := target/dist

help:
	@echo "Usage: make [target]"
	@echo ""
	@echo "  run           Build and run the app (debug)"
	@echo "  build         Build in debug mode"
	@echo "  release       Build an optimized release binary"
	@echo "  check         Fast type-check without producing a binary"
	@echo "  lint          Run Clippy (warnings are errors)"
	@echo "  lint-fix      Run Clippy and apply automatic fixes"
	@echo "  format        Format all Rust code with rustfmt"
	@echo "  format-check  Check formatting without modifying files"
	@echo "  test          Run all tests, the ones of the install script too"
	@echo "  dist          Build the Linux packages into target/dist (needs nfpm)"
	@echo "  install       Install a local build under PREFIX (default ~/.local)"
	@echo "  uninstall     Remove the copy under PREFIX"
	@echo "  clean         Remove build artifacts"

run:
	cargo run

build:
	cargo build

release:
	cargo build --release

check:
	cargo check --all-targets

lint:
	cargo clippy --all-targets -- -D warnings

lint-fix:
	cargo clippy --all-targets --fix --allow-dirty --allow-staged

format:
	cargo fmt --all

format-check:
	cargo fmt --all -- --check

test:
	cargo test --all-targets
	packaging/linux/test-install.sh

dist: release
	packaging/linux/package.sh $(VERSION) target/release/horreo $(DIST)

# The same tarball and the same script as a release, so a local install is a real one.
install: release
	packaging/linux/package.sh --tarball-only $(VERSION) target/release/horreo $(DIST)
	packaging/linux/install.sh --prefix $(PREFIX) --tarball $(DIST)/horreo-$(VERSION)-linux-x86_64.tar.gz

uninstall:
	packaging/linux/install.sh --prefix $(PREFIX) --uninstall

clean:
	cargo clean
