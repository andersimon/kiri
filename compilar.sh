#!/usr/bin/env bash
# Compiles kiri. Usage: ./compilar.sh check|build|test|run [more cargo options]
# Git's "link" hides Microsoft's if it comes first in the PATH: rustc finds its own, but it is put aside just in case.
cd "$(dirname "$0")" || exit 1
export PATH="$HOME/.cargo/bin:$PATH" CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-6}" CARGO_TERM_PROGRESS_WHEN=never
exec cargo "$@"
