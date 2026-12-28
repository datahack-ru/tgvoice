# tgvoice

**Offline voice dictation and Telegram voice-message transcription**, powered by
[TinyASR](https://github.com/dkaraush/tinyasr) (INT4 models, ~35 MB per language
pack, Rust engine, no network).

tgvoice is a small command-line app for Ubuntu/Linux with two sides:

- **Dictation**: press a hotkey, speak, press again — the transcript is copied
  and pasted into the focused text field (a lightweight Handy-style flow for
  GNOME).
- **Voice journal / archive**: transcribe Telegram voice messages (`.oga` / OGG
  Opus), any ffmpeg-readable audio, or an entire Telegram Desktop chat export
  into a timestamped JSON journal.

Everything runs locally: no API keys, no cloud, no telemetry.

## Features

- Telegram voice messages, `.ogg/.opus/.mp3/.m4a/.wav/.mp4` — anything ffmpeg reads.
- Batch Telegram Desktop export (`result.json` + `voice_messages/`) → JSON journal.
- Toggle dictation: microphone recording in the background, automatic paste via
  clipboard + `ydotool`, notifications, and safe clipboard checks.
- Spoken-language detection (`--lang auto`) with `tinylid`.
- Long recordings: piecewise transcription with constant memory; 55 s recorded
  audio is transcribed in about 2 s, and a 165 s file takes about 3.4 s.
- Output as plain text, JSON with word timings, or SRT subtitles.
- Language packs can be swapped (EN/RU/UK by default; 70+ languages available
  upstream).

## Requirements

- Rust **1.85+** (edition 2024); install via [rustup](https://rustup.rs).
- `ffmpeg` and `gunzip` on `PATH`.
- Models — see [Models](#models).
- For dictation on Ubuntu/GNOME (Wayland or X11):
  - `parecord` (PipeWire/PulseAudio) or `arecord` (ALSA),
  - `xclip` (X11 clipboard; preferred) and optionally `wl-clipboard`,
  - `ydotool` with `ydotoold` running (preferred) or `xdotool`,
  - `notify-send` (`libnotify-bin`), `python3` (installer only).

```bash
sudo apt install ffmpeg xclip ydotool libnotify-bin alsa-utils
# Ubuntu's packaged Rust is usually too old; use rustup for Rust 1.85+.
```

## Quick start

```bash
git clone https://github.com/datahack-ru/tgvoice.git
cd tgvoice

# 1. Download the default en-ru-uk pack + VAD / language-ID / paragraph helpers
./scripts/fetch-models.sh                 # ~40 MB, to ~/.local/share/tgvoice/models

# 2. Build
cargo build --release                     # binary: target/release/tgvoice

# 3. Transcribe a voice message
./target/release/tgvoice transcribe fixtures/voice_en.oga --lang auto
```

### Install the Ubuntu dictation app

```bash
./scripts/install-ubuntu.sh
```

This builds and installs:

- `~/.local/bin/tgvoice`,
- **tgvoice Dictate** in the applications grid,
- a GNOME custom shortcut **Super+Alt+D** running `tgvoice dictate`
  (override with `TGVOICE_KEY='<Super><Alt>v' ./scripts/install-ubuntu.sh`).

Then press `Super+Alt+D`, speak, press `Super+Alt+D` again — the text is
transcribed, copied and pasted into the focused app. You can also click
**tgvoice Dictate** in the app grid.

## Models

Models live in `~/.local/share/tgvoice/models` (or `$XDG_DATA_HOME/tgvoice/models`),
in `./models` when present, or wherever `--models-dir` / `TINYASR_MODELS` points.
`tgvoice` auto-unpacks `.gz` files into `~/.cache/tgvoice` on first use.

```bash
./scripts/fetch-models.sh              # en-ru-uk (English, Russian, Ukrainian)
./scripts/fetch-models.sh fr-de        # any pack from TinyASR on Hugging Face
./target/release/tgvoice models        # list models in the models dir
```

Available packs and checksums:
[huggingface.co/TelegramMessenger/TinyASR](https://huggingface.co/TelegramMessenger/TinyASR/tree/main/models).
`fetch-models.sh` pins a TinyASR revision and verifies each downloaded `.gz`
file's SHA-256 checksum before installing it; unpacked models are capped at
256 MiB. The repo's `models/README.md` lists the required files. Models are
GPL-3.0-or-later and not committed here.

## Usage

```bash
tgvoice transcribe <audio-file> [options]
tgvoice export <telegram-export-dir> --out <file.json> [options]
tgvoice models [--models-dir <dir>]
tgvoice dictate [options]
```

Options:

| Option | Meaning |
| --- | --- |
| `--lang <code\|auto>` | Language to recognize (default `auto`; uses `tinylid.bin`) |
| `--model <name>` | Language pack (default `en-ru-uk`) |
| `--models-dir <dir>` | Directory with `.tzf` / `.onnx` / `.tpar` / `.bin` (or `.gz`) |
| `--beam <n>` | Beam width, 1 = fastest, default 4 |
| `--format text\|json\|srt` | `transcribe` output format (default `text`) |
| `--out <file>` | Output JSON path for `export` |
| `--no-paste` | `dictate`: copy to clipboard but do not press Ctrl+V |

### Examples

```bash
# Telegram voice message, auto language
tgvoice transcribe voice.oga --lang auto

# Explicit language, JSON with word timings, or SRT subtitles
tgvoice transcribe voice.oga --lang ru --format json
tgvoice transcribe voice.oga --lang en --format srt

# Any audio file
tgvoice transcribe recording.m4a --lang auto

# Batch a Telegram Desktop export (result.json + voice_messages/)
tgvoice export "/path/to/Telegram Desktop/Export" --out diary.json

# Dictation from a terminal (1st call starts, 2nd stops and pastes)
tgvoice dictate
tgvoice dictate --no-paste --lang en
```

### Output formats

- `text` — plain transcript.
- `json` — `{ "file", "lang", "duration", "text", "words": [{"text","start","end","join"}] }`.
- `srt` — cues split at sentence ends, pauses > 1.2 s, or every 10 words.
- Telegram export — `{ "source", "count": N, "entries": [{"message_index", "date", "from", "file", "lang", "duration", "text", "words"}] }`.

### Dictation details

- State lives in `$XDG_RUNTIME_DIR/tgvoice/` (`dictate.pid`, `dictate.pcm`),
  falling back to `~/.local/state/tgvoice/` when `XDG_RUNTIME_DIR` is unset.
  The directory is private (`0700`) and checked for ownership; there is no
  shared `/tmp` fallback.
- Recording is raw 16 kHz mono s16le from `parecord`, falling back to `arecord`.
- On stop, TinyASR transcribes, `xclip` copies (fallback `wl-copy`), the
  clipboard is polled until it serves the transcript, then `ydotool` presses
  Ctrl+V (fallback `xdotool`). Errors/progress go through `notify-send`.
- If your input is wrong or silent, check the default source:
  `pactl get-default-source` / `pactl list short sources` and set it in
  GNOME Settings → Sound (or `pactl set-default-source <name>`).
- If Ctrl+V does not land in a specific app, the transcript is already in the
  clipboard — paste it manually. `ydotoold` must be running for `ydotool`.
- Change the shortcut later in Settings → Keyboard → View and Customize
  Shortcuts → Custom Shortcuts → "tgvoice dictate".

## How it works

1. `ffmpeg` decodes input to 16 kHz mono PCM (Telegram voice messages are
   48 kHz OGG/Opus; audio longer than 30 minutes is rejected). Dictation records
   raw PCM directly at 16 kHz. Telegram export voice paths are confined to the
   export directory.
2. TinyASR `Transcription` runs full-context beam search with Silero VAD and
   optional `tinypar` paragraph formatting; long audio is decoded piecewise.
3. `tinylid` detects the spoken language when `--lang auto`.
4. Dictation copies the transcript and sends Ctrl+V to the focused window.

The Rust TinyASR engine is vendored in `tinyasr/` from
[github.com/dkaraush/tinyasr](https://github.com/dkaraush/tinyasr) (API v10);
`src/lib.rs` holds decoding/transcription/export, `src/dictate.rs` the desktop
dictation flow, `src/main.rs` the CLI.

## Tests

```bash
cargo test                 # unit tests: formatting, JSON, SRT, PCM decoding
./tests/smoke.sh           # CLI checks: EN/RU fixtures, SRT, Telegram export, error path
```

`fixtures/` contains short EN/RU test clips (~11 s and ~7 s) used by the smoke
tests and examples.

## Limitations

- Dictation targets Ubuntu/GNOME; other Linux desktops lack the GNOME shortcut
  setup (the CLI still works). Clipboard uses X11 `xclip` first as it works
  without a focused Wayland surface; on a healthy GNOME session the clipboard is
  bridged to Wayland apps.
- One language per recognition. Models cover 70+ languages, but the default
  pack is EN/RU/UK; fetch other packs for other languages.
- Accuracy is typical for compact INT4 models: punctuation/casing and numerals
  may need a quick touch-up (use `--beam 4`, the default; `--beam 1` is faster
  but rougher).
- No built-in tray icon or live streaming overlay yet; feedback is via
  desktop notifications.
- Transcription speed is roughly 30–50× realtime on a modern CPU (beam 4).

## License

GPL-3.0-or-later. See [LICENSE](LICENSE). The bundled TinyASR engine and the
TinyASR model files are also GPL-3.0-or-later.

## Credits

- [TinyASR](https://github.com/dkaraush/tinyasr) by dkaraush — engine and
  INT4 models.
- Models hosted at
  [TelegramMessenger/TinyASR](https://huggingface.co/TelegramMessenger/TinyASR).
- Silero VAD (MIT) via the TinyASR model bundle.
