# Models

Model binaries are not committed to this repository (they are large and
covered by the TinyASR GPL-3.0-or-later license). `tgvoice` downloads nothing
on its own; fetch them once with:

```bash
./scripts/fetch-models.sh              # default pack: en-ru-uk (~40 MB with helpers)
./scripts/fetch-models.sh fr-de        # another language pack
```

By default files land in `$XDG_DATA_HOME/tgvoice/models`
(`~/.local/share/tgvoice/models`), where the installed app finds them. To keep
them inside the repo instead, pass a destination:

```bash
./scripts/fetch-models.sh en-ru-uk ./models
```

Files needed for a pack `<name>`:

- `<name>.tzf` (or `.tzf.gz`) — recognizer weights, e.g. `en-ru-uk`
- `silero_vad.onnx` (or `.gz`) — required voice activity detector
- `tinylid.bin` (or `.gz`) — optional spoken-language detection for `--lang auto`
- `tinypar.tpar` (or `.gz`) — optional paragraph formatting for long transcripts

Packs and checksums come from
[huggingface.co/TelegramMessenger/TinyASR](https://huggingface.co/TelegramMessenger/TinyASR/tree/main/models).
`fetch-models.sh` pins a repository revision and verifies SHA-256 checksums
from its built-in manifest before keeping a download; mismatched existing
`.gz` files are rejected.
