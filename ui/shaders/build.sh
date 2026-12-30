#!/usr/bin/env bash
# Rebuild the .qsb files after editing a shader. Needs qsb from qt6-shadertools.
set -euo pipefail
cd -- "$(dirname -- "${BASH_SOURCE[0]}")"
qsb=$(command -v qsb || printf /usr/lib/qt6/bin/qsb)
for name in blade pages; do "$qsb" --glsl "300 es,330" -O -o "$name.frag.qsb" "$name.frag"; done
