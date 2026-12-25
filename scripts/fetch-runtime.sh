#!/usr/bin/env bash
# Fetches the Windows runtime files bundled with the app: exactly those named in runtime.lock, by their SHA-256.
# With --renew it first writes the newest upstream builds into runtime.lock. Upstream deletes daily builds after two to
# four weeks, so an old commit may need that before it builds again.
set -euo pipefail
H="$(cd "$(dirname "$0")" && pwd)"; L="$H/../apps/desktop/src-tauri/lib"; mkdir -p "$L"; L="$(cd "$L" && pwd)"; LOCK="$H/runtime.lock"; T=$(mktemp -d); cd "$T"
if [ "${1:-}" = --renew ]; then
  FF=https://github.com/BtbN/FFmpeg-Builds; MPV=https://github.com/zhongfly/mpv-winbuild
  last() { git ls-remote --tags "$1" | grep -oE "refs/tags/$2\$" | sed 's|refs/tags/||' | sort | tail -1; }
  a=$(last $FF 'autobuild-[0-9-]+'); b=$(last $MPV '[0-9]{4}-[0-9]{2}-[0-9]{2}-[0-9a-f]+')
  read -r as an < <(curl -fsSL "$FF/releases/download/$a/checksums.sha256" | grep -E ' ffmpeg-N-[0-9]+-g[0-9a-f]+-win64-lgpl-shared\.zip$')
  read -r bs bn < <(curl -fsSL "$MPV/releases/download/$b/sha256.txt" | grep -E ' mpv-dev-lgpl-x86_64-[0-9]+-git-[0-9a-f]+\.7z$')
  { grep '^#' "$LOCK"; echo "ffmpeg $as $FF/releases/download/$a/$an"; echo "mpv $bs $MPV/releases/download/$b/$bn"; } > new.lock; cp new.lock "$LOCK"; grep -v '^#' "$LOCK"
fi
get() { # name, file
  read -r _ sum url < <(grep "^$1 " "$LOCK")
  [[ "$sum" =~ ^[0-9a-f]{64}$ ]] || { echo "runtime.lock is damaged" >&2; exit 1; }
  curl -fsSL --retry 3 "$url" -o "$2" || { echo "$url is gone. Renew scripts/runtime.lock, then test before you release." >&2; exit 1; }
  echo "$sum  $2" | sha256sum -c -
}
F=mpv.7z; Z=ffmpeg.zip; get mpv "$F"; get ffmpeg "$Z"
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
