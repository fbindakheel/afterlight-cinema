#!/usr/bin/env bash
# Fetches the Windows runtime files bundled with the app and verifies the published checksums.
# Upstream keeps only recent builds: if a name is gone, pick the newest from sha256.txt.
set -euo pipefail
L="$(cd "$(dirname "$0")/.." && pwd)/apps/desktop/src-tauri/lib"; T=$(mktemp -d); cd "$T"
MPV=https://github.com/zhongfly/mpv-winbuild/releases/latest/download
curl -fsSLO "$MPV/sha256.txt"; F=$(grep -oE 'mpv-dev-lgpl-x86_64-[0-9]+-git-[0-9a-f]+\.7z' sha256.txt | head -1)
curl -fsSLO "$MPV/$F"; grep " $F\$" sha256.txt | sha256sum -c
FF=https://github.com/BtbN/FFmpeg-Builds/releases/download/latest; Z=ffmpeg-master-latest-win64-lgpl-shared.zip
curl -fsSLO "$FF/$Z"; curl -fsSL "$FF/checksums.sha256" | grep " $Z\$" | sha256sum -c
pip download uv==0.14.0 --platform win_amd64 --only-binary=:all: --no-deps -d uv >/dev/null
mkdir -p "$L/ffmpeg" "$L/licenses/uv"; 7z x -y -ompv "$F" >/dev/null; cp mpv/libmpv-2.dll "$L/"
# 7-Zip rather than unzip: Windows build machines have only the former. Relative paths keep Git Bash from rewriting them.
7z e -y -off "$Z" -r ffmpeg.exe ffprobe.exe '*.dll' LICENSE.txt >/dev/null; cp ff/LICENSE.txt "$L/licenses/FFmpeg.txt"; cp ff/LICENSE.txt "$L/licenses/mpv-LGPL.txt"; rm ff/LICENSE.txt; cp ff/* "$L/ffmpeg/"
7z e -y -ouvx uv/*.whl -r uv.exe 'LICENSE-*' >/dev/null; cp uvx/uv.exe "$L/"; cp uvx/LICENSE-* "$L/licenses/uv/"; echo "Ready in $L"
