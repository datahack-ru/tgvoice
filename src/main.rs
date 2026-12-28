use std::path::Path;
use std::process::ExitCode;
use tgvoice::{DEFAULT_BEAM, DEFAULT_MODEL, Engine, export_telegram, list_models, resolve_models_dir, transcribe_file};

const HELP: &str = "\
tgvoice — offline voice dictation and Telegram voice-message transcription (TinyASR)

USAGE:
  tgvoice transcribe <audio-file> [options]
  tgvoice export <telegram-export-dir> --out <file.json> [options]
  tgvoice models [--models-dir <dir>]
  tgvoice dictate [options]        start/stop dictation (records the mic, pastes the transcript)

OPTIONS:
  --lang <code|auto>     Language to recognize (default: auto)
  --model <name>         Model pack (default: en-ru-uk)
  --models-dir <dir>     Directory with .tzf / .onnx / .tpar / .bin (or .gz)
  --beam <n>             Beam width, 1 = fastest (default: 4)
  --format <fmt>         transcribe output: text | json | srt (default: text)
  --out <file>           export output JSON path (required)
  --no-paste             dictate: copy to clipboard but do not press Ctrl+V

EXAMPLES:
  tgvoice transcribe voice.oga --lang auto
  tgvoice transcribe voice.ogg --lang en --format srt
  tgvoice export ~/Downloads/Telegram\\ Desktop/Export --out diary.json
  tgvoice transcribe audio.wav --models-dir ~/.local/share/tgvoice/models --model en-ru-uk
";

struct Opts {
    lang: String,
    model: String,
    models_dir: Option<String>,
    beam: usize,
    format: String,
    out: Option<String>,
    no_paste: bool,
}

fn parse_opts(args: &[String]) -> Result<Opts, String> {
    let mut o = Opts {
        lang: "auto".into(),
        model: DEFAULT_MODEL.into(),
        models_dir: None,
        beam: DEFAULT_BEAM,
        format: "text".into(),
        out: None,
        no_paste: false,
    };
    let mut i = 0;
    while i < args.len() {
        let a = args[i].as_str();
        let mut next = |name: &str| -> Result<String, String> {
            i += 1;
            args.get(i).cloned().ok_or_else(|| format!("{name} needs a value"))
        };
        match a {
            "--lang" => o.lang = next("--lang")?,
            "--model" => o.model = next("--model")?,
            "--models-dir" => o.models_dir = Some(next("--models-dir")?),
            "--beam" => {
                let v = next("--beam")?;
                o.beam = v.parse().map_err(|_| format!("invalid --beam: {v}"))?;
            }
            "--format" => o.format = next("--format")?,
            "--out" => o.out = Some(next("--out")?),
            "--no-paste" => o.no_paste = true,
            other => return Err(format!("unknown option: {other}")),
        }
        i += 1;
    }
    Ok(o)
}

fn run() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() || args[0] == "-h" || args[0] == "--help" || args[0] == "help" {
        print!("{HELP}");
        return Ok(());
    }
    let cmd = args[0].as_str();
    match cmd {
        "models" => {
            let opts = parse_opts(&args[1..])?;
            let dir = resolve_models_dir(opts.models_dir.as_deref());
            println!("models dir: {}", dir.display());
            for m in list_models(&dir) {
                println!("{m}");
            }
            Ok(())
        }
        "dictate" => {
            let opts = parse_opts(&args[1..])?;
            tgvoice::dictate::run(&opts.model, opts.models_dir.as_deref(), &opts.lang, opts.beam, opts.no_paste)
        }
        "transcribe" => {
            let file = args.get(1).ok_or("transcribe needs an audio file")?;
            if file.starts_with("--") {
                return Err("transcribe needs an audio file before options".into());
            }
            let opts = parse_opts(&args[2..])?;
            let dir = resolve_models_dir(opts.models_dir.as_deref());
            let engine = Engine::load(&dir, &opts.model)?;
            let t = transcribe_file(&engine, Path::new(file), &opts.lang, opts.beam)?;
            match opts.format.as_str() {
                "text" => println!("{}", t.to_text()),
                "json" => println!("{}", t.to_json()),
                "srt" => print!("{}", t.to_srt()),
                other => return Err(format!("unknown --format: {other} (use text|json|srt)")),
            }
            Ok(())
        }
        "export" => {
            let dir_arg = args.get(1).ok_or("export needs a Telegram export directory")?;
            if dir_arg.starts_with("--") {
                return Err("export needs a Telegram export directory before options".into());
            }
            let opts = parse_opts(&args[2..])?;
            let out = opts.out.clone().ok_or("export needs --out <file.json>")?;
            let models_dir = resolve_models_dir(opts.models_dir.as_deref());
            let engine = Engine::load(&models_dir, &opts.model)?;
            let mut progress = |n: usize, total: usize, file: &str| {
                eprintln!("[{n}/{total}] {file}");
            };
            let entries = export_telegram(&engine, Path::new(dir_arg), &opts.lang, opts.beam, &mut progress)?;
            let payload = serde_json::json!({
                "source": dir_arg,
                "count": entries.len(),
                "entries": entries,
            });
            std::fs::write(&out, serde_json::to_string_pretty(&payload).unwrap())
                .map_err(|e| format!("cannot write {out}: {e}"))?;
            println!("wrote {} entries to {out}", payload["count"]);
            Ok(())
        }
        other => Err(format!("unknown command: {other}\n\n{HELP}")),
    }
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}
