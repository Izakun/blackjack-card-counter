# Commandes de développement. Depuis WSL ou Linux :
#   make check     formatage, lints (Linux et Windows), tests      ← avant chaque commit
#   make windows   exécutable Windows (dist/), compilé depuis Linux
#   make linux     exécutable Linux (dist/)
#   make deny      licences, failles connues et sources des dépendances
#
# Pré-requis (dans le dossier utilisateur, sans droits administrateur) : voir README.md.

SHELL := bash
WIN_TARGET := x86_64-pc-windows-gnullvm
LLVM_MINGW ?= $(lastword $(wildcard $(HOME)/.local/llvm-mingw/llvm-mingw-*/bin))
ORT_LINUX ?= $(lastword $(wildcard $(HOME)/.local/onnxruntime/onnxruntime-linux-x64-*/lib/libonnxruntime.so))
ORT_WINDOWS ?=

export CARGO_TARGET_X86_64_PC_WINDOWS_GNULLVM_LINKER := x86_64-w64-mingw32-clang
export PATH := $(HOME)/.cargo/bin:$(LLVM_MINGW):$(PATH)

.PHONY: check fmt fmt-check lint lint-windows test deny windows linux clean

check: fmt-check lint lint-windows test

fmt:
	cargo fmt --all

fmt-check:
	cargo fmt --all -- --check

lint:
	cargo clippy --workspace --all-targets -- -D warnings

# Le code propre à Windows (capture, fenêtres) n'est compilé que pour Windows : on le vérifie aussi.
lint-windows:
	cargo clippy --workspace --all-targets --target $(WIN_TARGET) -- -D warnings

# Les tests de reconnaissance de bout en bout ont besoin d'onnxruntime ; sans lui, ils sont sautés.
test:
	$(if $(ORT_LINUX),ORT_DYLIB_PATH="$(ORT_LINUX)") cargo test --workspace

deny:
	cargo deny check

windows:
	cargo build --release -p screen-live --target $(WIN_TARGET)
	mkdir -p dist
	cp target/$(WIN_TARGET)/release/screen-live.exe dist/
	@if [ -n "$(ORT_WINDOWS)" ]; then cp "$(ORT_WINDOWS)" dist/onnxruntime.dll; \
	else echo "Pensez à copier onnxruntime.dll dans dist/ (ORT_WINDOWS=chemin/onnxruntime.dll)"; fi

linux:
	cargo build --release -p screen-live
	mkdir -p dist
	cp --remove-destination target/release/screen-live dist/
	@if [ -n "$(ORT_LINUX)" ]; then cp -L --remove-destination "$(ORT_LINUX)" dist/libonnxruntime.so; \
	else echo "Pensez à copier libonnxruntime.so dans dist/ (ORT_LINUX=chemin/libonnxruntime.so)"; fi

clean:
	cargo clean
	rm -rf dist
