#!/usr/bin/env bash
# Download TinyASR model files for tgvoice.
#
# Usage: ./scripts/fetch-models.sh [pack] [dest]
#   pack   language pack without extension (default: en-ru-uk)
#   dest   destination directory (default: $MODELS_DIR or ~/.local/share/tgvoice/models)
#
# Files are downloaded gzipped; tgvoice unpacks them on first use into
# ~/.cache/tgvoice. Supported packs are listed at
# https://huggingface.co/TelegramMessenger/TinyASR/tree/main/models
set -euo pipefail

PACK="${1:-en-ru-uk}"
DEST="${2:-${MODELS_DIR:-${XDG_DATA_HOME:-$HOME/.local/share}/tgvoice/models}}"
BASE="https://huggingface.co/TelegramMessenger/TinyASR/resolve/main/models"

command -v curl >/dev/null || { echo "error: curl is required" >&2; exit 1; }
mkdir -p "$DEST"

fetch() {
    local name="$1"
    if [ -s "$DEST/$name" ] || [ -s "$DEST/$name.gz" ]; then
        echo "ok: $name"
        return
    fi
    echo "downloading $name.gz ..."
    curl -fL --retry 3 --retry-delay 2 -o "$DEST/$name.gz.part" "$BASE/$name.gz"
    mv "$DEST/$name.gz.part" "$DEST/$name.gz"
}

fetch "$PACK.tzf"
fetch silero_vad.onnx
fetch tinylid.bin
fetch tinypar.tpar

echo "Models ready in $DEST"
echo "Use with: tgvoice transcribe <audio> --model $PACK --lang auto"
