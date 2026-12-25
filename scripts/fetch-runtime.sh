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
echo 'uv==0.14.0 --hash=sha256:bf2aa77b0798ddc74520593c4a89f37deca603761eec08a792587a934f42ecb3' > uv.txt
pip download -r uv.txt --require-hashes --platform win_amd64 --only-binary=:all: --no-deps -d uv >/dev/null
mkdir -p "$L/ffmpeg" "$L/licenses/uv"; 7z x -y -ompv "$F" >/dev/null; cp mpv/libmpv-2.dll "$L/"
# 7-Zip rather than unzip: Windows build machines have only the former. Relative paths keep Git Bash from rewriting them.
7z e -y -off "$Z" -r ffmpeg.exe ffprobe.exe '*.dll' LICENSE.txt >/dev/null; rm ff/LICENSE.txt; cp ff/* "$L/ffmpeg/"
7z e -y -ouvx uv/*.whl -r uv.exe 'LICENSE-*' >/dev/null; cp uvx/uv.exe "$L/"; cp uvx/LICENSE-* "$L/licenses/uv/"
# What exactly was bundled, and where its source is. The license texts themselves are in services/licenses.
rev() { grep -aoE "$2" "$1" | head -1 | sed 's/.*-g//' || true; }
A=$(rev "$L/ffmpeg/avcodec-"*.dll 'N-[0-9]+-g[0-9a-f]{8,}'); B=$(rev "$L/libmpv-2.dll" 'v0\.[0-9]+\.[0-9]+-[0-9]+-g[0-9a-f]{7,}'); C=$(rev "$L/libmpv-2.dll" 'N-[0-9]+-g[0-9a-f]{8,}')
[ -n "$A" ] && [ -n "$B" ] && [ -n "$C" ] || { echo "Couldn't read the versions of the bundled libraries" >&2; exit 1; }
! grep -aqE -- '--enable-(gpl|nonfree)' "$L/ffmpeg/avcodec-"*.dll && ! grep -aqE -- '-Dgpl=true|--enable-(gpl|nonfree)' "$L/libmpv-2.dll" || { echo "A bundled library was built with GPL or nonfree parts" >&2; exit 1; }
printf '%s\n' "$A" "$B" "$C" > "$L/revisions"
cat > "$L/licenses/FFmpeg and libmpv.txt" <<T
Afterlight Cinema uses FFmpeg and libmpv, unmodified, as separate DLL files.
You may replace those files with your own builds of the same libraries.

FFmpeg (ffmpeg.exe, ffprobe.exe, av*.dll, sw*.dll): GNU LGPL version 3 or later.
  Source:       https://github.com/FFmpeg/FFmpeg/tree/$A
  Build recipe: https://github.com/BtbN/FFmpeg-Builds (win64-lgpl-shared)

libmpv (libmpv-2.dll): GNU LGPL version 2.1 or later, containing FFmpeg under the LGPL version 3.
  Source:       https://github.com/mpv-player/mpv/tree/$B
  FFmpeg in it: https://github.com/FFmpeg/FFmpeg/tree/$C
  Build recipe: https://github.com/zhongfly/mpv-winbuild (mpv-dev-lgpl), which lists
                the source of every smaller library built into it

Copies of these sources are attached to each release of Afterlight Cinema on
https://github.com/fbindakheel/afterlight-cinema/releases
License texts: LGPL-2.1.txt, LGPL-3.0.txt and GPL-3.0.txt in this folder.
T
echo "Ready in $L"
