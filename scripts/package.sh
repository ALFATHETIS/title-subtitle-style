#!/usr/bin/env bash
# Builds both versions and writes the drag-and-drop zips to dist/.
set -euo pipefail
cd "$(dirname "$0")/.."
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
cargo build --release -p subtitle-style
cargo build --release --target x86_64-pc-windows-gnu -p subtitle-style-vise
rm -rf dist && mkdir -p dist
python3 -I - "$version" <<'PY'
import sys, zipfile
from pathlib import Path
v = sys.argv[1]
ini = __import__("subprocess").run(
    ["cargo", "run", "-q", "-p", "subtitle-style-vise", "--example", "default_ini"],
    check=True, capture_output=True, text=True).stdout
def pack(name, files):
    with zipfile.ZipFile(f"dist/{name}", "w", zipfile.ZIP_DEFLATED) as z:
        for arc, src in files:
            if isinstance(src, str):
                z.writestr(arc, src)
            else:
                z.write(src, arc)
    print("dist/" + name)
pack(f"Subtitle-Style-PengVIn-Linux-{v}.zip", [
    ("subtitle-style/mod.toml", Path("packaging/pengvin/mod.toml")),
    ("subtitle-style/libsubtitle_style.so", Path("target/release/libsubtitle_style.so")),
    ("subtitle-style/README.txt", Path("packaging/pengvin/README.txt")),
])
pack(f"Subtitle-Style-VISE-Windows-{v}-beta.zip", [
    ("plugins/subtitle-style.asi", Path("target/x86_64-pc-windows-gnu/release/subtitle_style_vise.dll")),
    ("plugins/subtitle-style.ini", ini.replace("\n", "\r\n")),
    ("README.txt", Path("packaging/windows/README.txt").read_text().replace("\n", "\r\n")),
])
PY
(cd dist && sha256sum *.zip > SHA256SUMS.txt && cat SHA256SUMS.txt)
