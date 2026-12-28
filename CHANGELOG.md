# Changelog

All notable changes to tgvoice are documented here. Format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/); versions use
[Semantic Versioning](https://semver.org/).

## [0.1.1] - 2026-12-29

### Security

- Restrict Telegram export voice paths to regular files inside the export
  directory; reject absolute paths and `..` traversal.
- Run ffmpeg on canonical regular files with `-protocol_whitelist file,pipe`.
- Bound audio decoding to 30 minutes and model decompression to 256 MiB.
- Keep dictation state in a private `0700` directory under `$XDG_RUNTIME_DIR`
  or `~/.local/state/tgvoice` (no `/tmp` fallback); verify ownership and write
  the PID file with `create_new`.
- Pin model downloads to a TinyASR revision and verify SHA-256 checksums before
  installing; enforce HTTPS-only, time and size limits.
- Replace Python `eval` in the GNOME installer with `ast.literal_eval`.
- Reject invalid model file names and sanitize untrusted export names/errors
  printed to the terminal.
- Bound explicit context phrases in TinyASR's `ContextGraph::from_phrases`
  (64 characters per phrase, 32 per word) to prevent CPU/memory DoS.

### Changed

- `scripts/fetch-models.sh` verifies existing `.gz` files against the pinned
  checksum manifest and rejects mismatches.

## [0.1.0] - 2026-12-28

### Added

- Initial release: offline transcription for Telegram voice messages and any
  ffmpeg-readable audio, batch Telegram Desktop export, SRT/JSON output,
  language auto-detection, and GNOME toggle dictation via TinyASR.
