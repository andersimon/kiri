#!/usr/bin/env bash
# Compila Lup. Uso: ./compilar.sh check|build|test|run [más opciones de cargo]
# El «link» de Git tapa al de Microsoft si va delante en el PATH: rustc busca el suyo solo, pero se quita por si acaso.
cd "$(dirname "$0")" || exit 1
export PATH="$HOME/.cargo/bin:$PATH" CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-6}" CARGO_TERM_PROGRESS_WHEN=never
exec cargo "$@"
