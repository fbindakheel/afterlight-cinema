#!/usr/bin/env bash
# Collects the installer, a portable zip and checksums into release/. Run after `tauri build` on Windows.
set -euo pipefail
cd "$(dirname "$0")/.."
V=$(node -p 'require("./apps/desktop/package.json").version'); N="Afterlight-Cinema-$V"; R=target/release; P="target/portable/$N-portable"
mkdir -p release "$P"
cp "$R/bundle/nsis/"*"_${V}_x64-setup.exe" "release/$N-setup.exe"
cp "$R/bundle/msi/"*.msi "release/$N.msi"
cp "$R/afterlight-cinema.exe" "$P/"
# 123 Server Hub looks for the room server by exactly these names. The one for Linux was built before this.
cp target/server/release/afterlight-server.exe release/afterlight-server-windows-x64.exe; [ -s release/afterlight-server-linux-x64 ]
node -e '
const fs=require("fs"),path=require("path"),r=require("./apps/desktop/src-tauri/tauri.windows.conf.json").bundle.resources,out=process.argv[1];
for(const [from,to] of Object.entries(r)){const src=path.join("apps/desktop/src-tauri",from.replace(/\*+.*$/,""));fs.cpSync(src,path.join(out,to),{recursive:true})}' "$P"
(cd target/portable && 7z a -tzip -mx=7 "../../release/$N-portable.zip" "$N-portable" >/dev/null)
# The source code of the LGPL libraries inside, at exactly the bundled versions.
S="target/sources"; rm -rf "$S"; mkdir -p "$S"; { read -r A; read -r B; read -r C; } < apps/desktop/src-tauri/lib/revisions
get() { curl -fsSL --retry 3 "https://github.com/$1/archive/$2.tar.gz" -o "$S/${1##*/}-$2.tar.gz"; }
get FFmpeg/FFmpeg "$A"; [ "$A" = "$C" ] || get FFmpeg/FFmpeg "$C"; get mpv-player/mpv "$B"
cp "apps/desktop/src-tauri/lib/licenses/FFmpeg and libmpv.txt" services/licenses/*.txt "$S/"; (cd "$S" && 7z a -tzip -mx=1 "../../release/FFmpeg-and-libmpv-source.zip" . >/dev/null)
grep -q "download/v$V/$N-setup.exe" README.md && grep -q "download/v$V/$N-portable.zip" README.md && grep -q "download/v$V/$N.msi" README.md || { echo "README.md still links to another version" >&2; exit 1; }
python scripts/sbom.py "$V" "release/$N-contents.json"
(cd release && sha256sum -- *.exe afterlight-server-linux-x64 *.msi *.zip *.json > SHA256SUMS.txt && cat SHA256SUMS.txt)
