#!/usr/bin/env bash
# Install tgvoice and its Ubuntu/GNOME dictation integration:
#   - binary in ~/.local/bin/tgvoice
#   - "tgvoice Dictate" entry in the applications grid
#   - GNOME custom shortcut (default Super+Alt+D) that toggles dictation
#
# Override with: BIN_DIR=... TGVOICE_KEY='<Super><Alt>d' ./scripts/install-ubuntu.sh
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
BIN_DIR="${BIN_DIR:-$HOME/.local/bin}"
DATA_HOME="${XDG_DATA_HOME:-$HOME/.local/share}"
APP_DIR="$DATA_HOME/applications"
MODELS_DIR="$DATA_HOME/tgvoice/models"
KEY="${TGVOICE_KEY:-<Super><Alt>d}"

echo "Building tgvoice (release)..."
cargo build --release --manifest-path "$ROOT/Cargo.toml"

install -Dm755 "$ROOT/target/release/tgvoice" "$BIN_DIR/tgvoice"

mkdir -p "$APP_DIR"
cat > "$APP_DIR/tgvoice-dictate.desktop" <<EOF
[Desktop Entry]
Type=Application
Version=1.0
Name=tgvoice Dictate
GenericName=Voice Dictation
Comment=Offline speech-to-text with Telegram TinyASR (toggle recording)
Exec=$BIN_DIR/tgvoice dictate
Icon=audio-input-microphone-symbolic
Terminal=false
Categories=Utility;
Keywords=dictation;voice;speech;transcribe;tgvoice;
StartupNotify=false
EOF

if command -v update-desktop-database >/dev/null 2>&1; then
    update-desktop-database "$APP_DIR" >/dev/null 2>&1 || true
fi

if command -v gsettings >/dev/null 2>&1 && command -v python3 >/dev/null 2>&1 \
    && gsettings list-schemas 2>/dev/null | grep -q '^org.gnome.settings-daemon.plugins.media-keys$'; then
    python3 - "$BIN_DIR/tgvoice" "$KEY" <<'PY'
import ast, subprocess, sys
binpath, key = sys.argv[1], sys.argv[2]
schema = 'org.gnome.settings-daemon.plugins.media-keys'
slot = '/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/tgvoice-dictate/'
try:
    cur = ast.literal_eval(subprocess.check_output(['gsettings', 'get', schema, 'custom-keybindings'], text=True).strip())
    if not isinstance(cur, list):
        cur = []
except Exception:
    cur = []
cur = [x for x in cur if isinstance(x, str)]
if slot not in cur:
    cur.append(slot)
    subprocess.check_call(['gsettings', 'set', schema, 'custom-keybindings', str(cur)])
for k, v in (('name', 'tgvoice dictate'), ('command', binpath + ' dictate'), ('binding', key)):
    subprocess.check_call(['gsettings', 'set', schema + '.custom-keybinding:' + slot, k, v])
print('GNOME shortcut set:', key)
PY
else
    echo "Skipping GNOME shortcut (gsettings schema not found)."
fi

if [ -s "$MODELS_DIR/en-ru-uk.tzf" ] || [ -s "$MODELS_DIR/en-ru-uk.tzf.gz" ]; then
    echo "Models found in $MODELS_DIR"
else
    echo "Models not found in $MODELS_DIR."
    echo "Fetch them first: $ROOT/scripts/fetch-models.sh"
fi

echo "Installed: $BIN_DIR/tgvoice"
echo "App menu:  tgvoice Dictate ($APP_DIR/tgvoice-dictate.desktop)"
echo "Shortcut:  $KEY (press once to record, again to stop and paste)"
