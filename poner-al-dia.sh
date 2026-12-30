#!/usr/bin/env bash
# Hace el programa final y lo deja en Lup.exe. El que haya en marcha no se puede pisar, pero sí apartar.
# Lleva dentro lo que en otro ordenador habría que instalar aparte («crt-static»), y ninguna ruta de este (Cargo.toml).
# With `--features studio` it has video too, which what is given out does not.
cd "$(dirname "$0")" || exit 1
export RUSTFLAGS="-C target-feature=+crt-static"
./compilar.sh build --release "$@" || exit 1
aparta() { mv -f "$1" "$2" 2>/dev/null; }
# Si lo que sigue abierto es la versión de antes, esa se aparta con otro nombre.
if [ -f Lup.exe ] && ! aparta Lup.exe Lup-anterior.exe; then
  { aparta Lup-anterior.exe Lup-abierto.exe && aparta Lup.exe Lup-anterior.exe; } || { echo "Cierra Lup y vuelve a probar."; exit 1; }
fi
cp target/release/lup.exe Lup.exe && echo "Listo: Lup.exe"
