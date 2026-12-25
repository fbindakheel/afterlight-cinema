#!/usr/bin/env bash
# Writes down the exact files the subtitle engine is made of. Run it after changing a version below.
set -euo pipefail
D="$(cd "$(dirname "$0")/.." && pwd)/services/subtitle-worker"
MAIN='faster-whisper==1.2.1
ctranslate2==4.9.4
av==19.1.0
onnxruntime==1.29.0
tokenizers==0.23.3
sentencepiece==0.2.3
huggingface_hub==2.8.0'
# Newer ones have no file for Windows.
GPU='nvidia-cublas-cu12==12.9.2.10
nvidia-cudnn-cu12==9.*'
make() {
  echo '# Every file the subtitle engine is installed from, held to its hash. Made by scripts/lock-worker.sh.' > "$D/$1.lock"
  printf '%s\n' "$2" | uv pip compile --no-config --universal --python-version 3.12 --generate-hashes --only-binary :all: --no-header --no-annotate -q - >> "$D/$1.lock"
}
make cpu "$MAIN"; make gpu "$MAIN
$GPU"
