#!/bin/sh
# The filters are written in the language of OpenGL and turned into that of Windows when they are loaded. This writes all of them
# into a folder and lets a compiler read them, so a mistake shows here on Linux. It needs `glslangValidator`. Windows' own compiler
# is stricter: `shiocore-windows check` asks that one.
set -e
cd "$(dirname "$0")/.."
folder=$(mktemp -d)
trap 'rm -rf "$folder"' EXIT
SHADERS_TO="$folder" cargo test -q -p shiocore-filters > /dev/null
wrong=0
for file in "$folder"/*.hlsl; do
    kind=${file%.hlsl}
    kind=${kind##*.}
    glslangValidator -D -S "$kind" -e run -V -o /dev/null "$file" > "$folder/said" || { wrong=$((wrong + 1)); cat "$folder/said"; }
done
echo "$(ls "$folder" | grep -c hlsl) shaders, $wrong not understood"
[ "$wrong" = 0 ]
