#!/usr/bin/env bash
# CLI smoke checks for tgvoice. Run from the project root after cargo build --release.
set -euo pipefail
cd "$(dirname "$0")/.."
BIN=./target/release/tgvoice

[ -x "$BIN" ] || { echo "build first: cargo build --release"; exit 1; }

echo "== EN Opus auto =="
out=$($BIN transcribe fixtures/voice_en.oga --lang auto --format json)
echo "$out" | python3 -c '
import json,sys
d=json.load(sys.stdin)
assert d["lang"]=="en", d["lang"]
assert "Telegram" in d["text"] and len(d["words"])>5
print("ok:", d["text"][:70])
'

echo "== RU Opus auto =="
out=$($BIN transcribe fixtures/voice_ru.oga --lang auto --format json)
echo "$out" | python3 -c '
import json,sys
d=json.load(sys.stdin)
assert d["lang"]=="ru", d["lang"]
assert "телеграм" in d["text"].lower()
print("ok:", d["text"][:70])
'

echo "== SRT format =="
$BIN transcribe fixtures/voice_en.oga --lang en --format srt | grep -q -- '-->' && echo ok

echo "== Telegram export =="
tmp=$(mktemp -d); trap 'rm -rf "$tmp"' EXIT
mkdir -p "$tmp/voice_messages"
cp fixtures/voice_en.oga "$tmp/voice_messages/file_1.oga"
cat > "$tmp/result.json" <<'EOF'
{"messages":[{"id":1,"date_unixtime":"1766000000","from":"Alice","media_type":"voice_message","file":"voice_messages/file_1.oga"},{"id":2,"from":"Bob","text":"hi"}]}
EOF
$BIN export "$tmp" --out "$tmp/diary.json" 2>/dev/null
python3 - "$tmp/diary.json" <<'PY'
import json,sys
d=json.load(open(sys.argv[1]))
assert d["count"]==1 and d["entries"][0]["lang"]=="en"
assert "Telegram" in d["entries"][0]["text"]
print("ok: 1 entry")
PY

echo "== corrupt input exits non-zero =="
if $BIN transcribe "$tmp/result.json" --lang en >/dev/null 2>&1; then
  echo "expected failure"; exit 1
fi
echo ok
echo "ALL SMOKE TESTS PASSED"
