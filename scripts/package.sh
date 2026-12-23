#!/usr/bin/env bash
# Collects the installer, a portable zip and checksums into release/. Run after `tauri build` on Windows.
set -euo pipefail
cd "$(dirname "$0")/.."
V=$(node -p 'require("./apps/desktop/package.json").version'); N="Afterlight-Cinema-$V"; R=target/release; P="target/portable/$N-portable-x64"
mkdir -p release "$P"
cp "$R/bundle/nsis/"*"_${V}_x64-setup.exe" "release/$N-setup.exe"
cp "$R/afterlight-cinema.exe" "$P/"
node -e '
const fs=require("fs"),path=require("path"),r=require("./apps/desktop/src-tauri/tauri.windows.conf.json").bundle.resources,out=process.argv[1];
for(const [from,to] of Object.entries(r)){const src=path.join("apps/desktop/src-tauri",from.replace(/\*+.*$/,""));fs.cpSync(src,path.join(out,to),{recursive:true})}' "$P"
(cd target/portable && 7z a -tzip -mx=7 "../../release/$N-portable-x64.zip" "$N-portable-x64" >/dev/null)
(cd release && sha256sum -- *.exe *.zip > SHA256SUMS.txt && cat SHA256SUMS.txt)
