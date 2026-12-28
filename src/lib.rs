use serde_json::{Value, json};
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};

const MAX_AUDIO_SECONDS: usize = 30 * 60;
const MAX_MODEL_BYTES: u64 = 256 * 1024 * 1024;

pub use tinyasr::{DEFAULT_BEAM, Word};
pub mod dictate;

pub const DEFAULT_MODEL: &str = "en-ru-uk";

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct WordOut {
    pub text: String,
    pub start: f32,
    pub end: f32,
    pub join: bool,
}

#[derive(Debug, Clone)]
pub struct Transcript {
    pub file: String,
    pub lang: String,
    pub duration: f32,
    pub text: String,
    pub words: Vec<WordOut>,
}

impl Transcript {
    pub fn to_json(&self) -> String {
        json!({
            "file": self.file,
            "lang": self.lang,
            "duration": self.duration,
            "text": self.text,
            "words": self.words,
        })
        .to_string()
    }

    pub fn to_text(&self) -> String {
        self.text.clone()
    }

    /// SubRip cues: a new cue at sentence punctuation, a pause > 1.2 s, or every 10 words.
    pub fn to_srt(&self) -> String {
        let mut cues: Vec<Vec<&WordOut>> = Vec::new();
        let mut cur: Vec<&WordOut> = Vec::new();
        for w in &self.words {
            if w.text.trim().is_empty() {
                continue;
            }
            if let Some(prev) = cur.last() {
                if w.start - prev.end > 1.2 {
                    cues.push(std::mem::take(&mut cur));
                }
            }
            cur.push(w);
            let ends_sentence = w.text.ends_with('.')
                || w.text.ends_with('!')
                || w.text.ends_with('?')
                || w.text.ends_with('…');
            if ends_sentence || cur.len() >= 10 || w.text == "\n" {
                cues.push(std::mem::take(&mut cur));
            }
        }
        if !cur.is_empty() {
            cues.push(cur);
        }
        let mut out = String::new();
        for (i, cue) in cues.iter().enumerate() {
            if cue.is_empty() {
                continue;
            }
            let start = cue.first().unwrap().start;
            let end = cue.last().unwrap().end.max(start + 0.05);
            let text = join_words(cue.iter().map(|w| (w.text.as_str(), w.join)));
            out.push_str(&format!(
                "{}\n{} --> {}\n{}\n\n",
                i + 1,
                srt_time(start),
                srt_time(end),
                text.trim()
            ));
        }
        out
    }
}

pub fn join_words<'a>(words: impl Iterator<Item = (&'a str, bool)>) -> String {
    let mut s = String::new();
    for (text, join) in words {
        if text == "\n" || text == "\n\n" {
            s.push('\n');
            continue;
        }
        if !s.is_empty() && !s.ends_with('\n') && !join {
            s.push(' ');
        }
        s.push_str(text);
    }
    s
}

pub fn srt_time(sec: f32) -> String {
    let ms = (sec.max(0.0) * 1000.0).round() as u64;
    let (h, m, s, ms) = (ms / 3_600_000, (ms / 60_000) % 60, (ms / 1000) % 60, ms % 1000);
    format!("{h:02}:{m:02}:{s:02},{ms:03}")
}

/// Decode any audio file to 16 kHz mono f32 PCM in [-1, 1] via ffmpeg.
pub fn decode_audio(path: &Path) -> Result<Vec<f32>, String> {
    let meta = std::fs::metadata(path).map_err(|_| format!("file not found: {}", path.display()))?;
    if !meta.is_file() {
        return Err(format!("not a regular file: {}", path.display()));
    }
    let path = path.canonicalize().map_err(|e| format!("cannot resolve {}: {e}", path.display()))?;
    let mut child = Command::new("ffmpeg")
        .args(["-v", "error", "-nostdin", "-protocol_whitelist", "file,pipe", "-i"])
        .arg(&path)
        .args(["-vn", "-f", "s16le", "-ac", "1", "-ar", "16000", "-"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("failed to run ffmpeg (is it installed?): {e}"))?;
    let mut stderr = child.stderr.take().ok_or("failed to capture ffmpeg stderr")?;
    let err_thread = std::thread::spawn(move || {
        let mut s = String::new();
        let mut buf = [0u8; 4096];
        loop {
            match stderr.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    let keep = (64 * 1024usize).saturating_sub(s.len()).min(n);
                    if keep > 0 {
                        s.push_str(&String::from_utf8_lossy(&buf[..keep]));
                    }
                }
            }
        }
        s
    });
    let mut stdout = child.stdout.take().ok_or("failed to capture ffmpeg stdout")?;
    let max_samples = MAX_AUDIO_SECONDS * 16_000;
    let mut pcm = Vec::new();
    let mut carry: Option<u8> = None;
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = match stdout.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = err_thread.join();
                return Err(format!("failed to read ffmpeg output: {e}"));
            }
        };
        let mut slice = &buf[..n];
        if let Some(c) = carry.take() {
            pcm.push(i16::from_le_bytes([c, slice[0]]) as f32 / 32768.0);
            slice = &slice[1..];
        }
        for c in slice.chunks_exact(2) {
            pcm.push(i16::from_le_bytes([c[0], c[1]]) as f32 / 32768.0);
        }
        if slice.len() % 2 == 1 {
            carry = Some(slice[slice.len() - 1]);
        }
        if pcm.len() > max_samples {
            let _ = child.kill();
            let _ = child.wait();
            let _ = err_thread.join();
            return Err(format!("audio is longer than {} minutes", MAX_AUDIO_SECONDS / 60));
        }
    }
    let status = child.wait().map_err(|e| format!("failed to wait for ffmpeg: {e}"))?;
    let stderr = err_thread.join().unwrap_or_default();
    if !status.success() {
        return Err(format!("ffmpeg could not decode {}: {}", path.display(), stderr.trim()));
    }
    if pcm.is_empty() {
        return Err(format!("no audio decoded from {}", path.display()));
    }
    Ok(pcm)
}

fn cache_dir() -> PathBuf {
    if let Ok(d) = std::env::var("XDG_CACHE_HOME") {
        PathBuf::from(d).join("tgvoice")
    } else if let Ok(h) = std::env::var("HOME") {
        PathBuf::from(h).join(".cache/tgvoice")
    } else {
        std::env::temp_dir().join("tgvoice")
    }
}

/// Resolve a model file in `dir`: use it directly, or gunzip `<name>.gz` into the cache.
pub fn ensure_model(dir: &Path, file: &str) -> Result<PathBuf, String> {
    if file.is_empty()
        || file == "."
        || file == ".."
        || file.contains(['/', '\\'])
        || Path::new(file).components().count() != 1
    {
        return Err(format!("invalid model file name: {file}"));
    }
    let direct = dir.join(file);
    if direct.exists() {
        return Ok(direct);
    }
    let gz = dir.join(format!("{file}.gz"));
    if gz.exists() {
        let cache = cache_dir();
        std::fs::create_dir_all(&cache).map_err(|e| format!("cannot create cache dir: {e}"))?;
        let target = cache.join(file);
        if !target.exists() {
            let mut child = Command::new("gunzip")
                .arg("-c")
                .arg(&gz)
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
                .map_err(|e| format!("failed to run gunzip: {e}"))?;
            let mut stdout = child.stdout.take().ok_or("failed to capture gunzip output")?;
            let mut out = std::fs::File::create(&target).map_err(|e| e.to_string())?;
            let mut total = 0u64;
            let mut buf = [0u8; 64 * 1024];
            let mut too_big = false;
            loop {
                let n = match stdout.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => n,
                    Err(_) => break,
                };
                total += n as u64;
                if total > MAX_MODEL_BYTES {
                    too_big = true;
                    let _ = child.kill();
                    break;
                }
                out.write_all(&buf[..n]).map_err(|e| e.to_string())?;
            }
            let status = child.wait().map_err(|e| format!("failed to wait for gunzip: {e}"))?;
            if too_big || !status.success() {
                let _ = std::fs::remove_file(&target);
                return Err(if too_big {
                    format!("unpacked model exceeds {} MiB limit", MAX_MODEL_BYTES / (1024 * 1024))
                } else {
                    format!("failed to unpack {}", gz.display())
                });
            }
        }
        return Ok(target);
    }
    Err(format!(
        "model file {file} not found in {} (also tried {file}.gz). Pass --models-dir or copy the model there.",
        dir.display()
    ))
}

/// Default models directory: `$XDG_DATA_HOME/tgvoice/models` (`~/.local/share/tgvoice/models`).
pub fn default_models_dir() -> PathBuf {
    let data = match std::env::var("XDG_DATA_HOME") {
        Ok(d) if !d.trim().is_empty() => PathBuf::from(d),
        _ => std::env::var("HOME")
            .map(|h| PathBuf::from(h).join(".local/share"))
            .unwrap_or_else(|_| std::env::temp_dir()),
    };
    data.join("tgvoice/models")
}

/// Locate models: `--models-dir`, `TINYASR_MODELS`, `./models` (when it has the
/// default pack), else the XDG data directory.
pub fn resolve_models_dir(arg: Option<&str>) -> PathBuf {
    if let Some(d) = arg {
        return PathBuf::from(d);
    }
    if let Ok(d) = std::env::var("TINYASR_MODELS") {
        if !d.trim().is_empty() {
            return PathBuf::from(d);
        }
    }
    let local = PathBuf::from("models");
    if local.join(format!("{DEFAULT_MODEL}.tzf")).exists()
        || local.join(format!("{DEFAULT_MODEL}.tzf.gz")).exists()
    {
        return local;
    }
    default_models_dir()
}

pub struct Engine {
    pub models: tinyasr::Models,
    pub lid: Option<tinyasr::lid::Model>,
    pub langs: Vec<String>,
}

impl Engine {
    pub fn load(models_dir: &Path, model: &str) -> Result<Engine, String> {
        let asr = ensure_model(models_dir, &format!("{model}.tzf"))?;
        let vad = ensure_model(models_dir, "silero_vad.onnx")?;
        let mut models = tinyasr::Models::load_file(&asr, &vad)
            .map_err(|e| format!("failed to load models ({}, {}): {e}", asr.display(), vad.display()))?;
        let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1).min(4);
        models.set_threads(threads);
        if let Ok(para) = ensure_model(models_dir, "tinypar.tpar") {
            models.set_para_file(Some(&para)).map_err(|e| format!("failed to load tinypar: {e}"))?;
        }
        let langs: Vec<String> = models.langs().iter().map(|s| s.to_string()).collect();
        let vad_bytes = std::fs::read(&vad).map_err(|e| e.to_string())?;
        let lid_bytes = ensure_model(models_dir, "tinylid.bin").ok().and_then(|p| std::fs::read(p).ok());
        let lid = lid_bytes.as_ref().and_then(|b| {
            let mut lid = tinyasr::lid::Model::from_bytes(b).ok()?;
            lid.set_vad(&vad_bytes).ok()?;
            Some(lid)
        });
        Ok(Engine { models, lid, langs })
    }

    /// Resolve the language to use: explicit code, or detect with tinylid when `lang` is "auto"/"".
    pub fn pick_lang(&self, pcm: &[f32], lang: &str) -> String {
        let lang = lang.trim();
        if !lang.is_empty() && !lang.eq_ignore_ascii_case("auto") {
            return lang.to_string();
        }
        if let Some(lid) = &self.lid {
            let cands: Vec<&str> = self.langs.iter().map(String::as_str).collect();
            if let Some((code, _p)) = lid.detect(pcm, &cands) {
                return code;
            }
        }
        // no detection (no tinylid or no speech): if model has one language use it, else "en" if present else first
        if let Some(en) = self.langs.iter().find(|l| l.eq_ignore_ascii_case("en")) {
            en.clone()
        } else {
            self.langs.first().cloned().unwrap_or_else(|| "en".into())
        }
    }

    pub fn transcribe_pcm(&self, file: &str, pcm: &[f32], lang: &str, beam: usize) -> Result<Transcript, String> {
        let lang = self.pick_lang(pcm, lang);
        let mut tr = tinyasr::Transcription::new(&self.models, &lang, beam.max(1))?;
        tr.push(pcm);
        tr.finish();
        let mut words = Vec::new();
        for piece in &mut tr {
            for w in piece {
                words.push(WordOut { text: w.text, start: w.start, end: w.end, join: w.join });
            }
        }
        let text = join_words(words.iter().map(|w| (w.text.as_str(), w.join)));
        Ok(Transcript {
            file: file.to_string(),
            lang: tr.lang().to_string(),
            duration: pcm.len() as f32 / tinyasr::SAMPLE_RATE as f32,
            text,
            words,
        })
    }
}

pub fn transcribe_file(engine: &Engine, path: &Path, lang: &str, beam: usize) -> Result<Transcript, String> {
    let pcm = decode_audio(path)?;
    let name = path.to_string_lossy().to_string();
    engine.transcribe_pcm(&name, &pcm, lang, beam)
}

fn safe_export_path(base: &Path, base_canon: &Path, rel: &str) -> Option<PathBuf> {
    let rel_path = Path::new(rel);
    if rel.is_empty()
        || rel_path.is_absolute()
        || rel_path.components().any(|c| {
            matches!(c, Component::Prefix(_) | Component::RootDir | Component::ParentDir)
        })
    {
        return None;
    }
    let canon = base.join(rel_path).canonicalize().ok()?;
    if !canon.starts_with(base_canon) || !canon.is_file() {
        return None;
    }
    Some(canon)
}

fn printable(s: &str) -> String {
    s.chars().map(|c| if c.is_control() { '?' } else { c }).collect()
}

/// Transcribe every voice message of a Telegram Desktop chat export (`result.json` + `voice_messages/`).
pub fn export_telegram(
    engine: &Engine,
    dir: &Path,
    lang: &str,
    beam: usize,
    progress: &mut dyn FnMut(usize, usize, &str),
) -> Result<Vec<Value>, String> {
    let result_path = if dir.join("result.json").exists() {
        dir.join("result.json")
    } else if dir.is_dir() {
        dir.join("result.json")
    } else {
        dir.to_path_buf()
    };
    let raw = std::fs::read_to_string(&result_path)
        .map_err(|e| format!("cannot read {}: {e}", result_path.display()))?;
    let root: Value = serde_json::from_str(&raw).map_err(|e| format!("invalid result.json: {e}"))?;
    let base = result_path.parent().unwrap_or(dir);
    let base_canon = base
        .canonicalize()
        .map_err(|e| format!("cannot resolve {}: {e}", base.display()))?;
    let messages = root.get("messages").and_then(Value::as_array).cloned().unwrap_or_default();

    // collect candidate voice files first
    let mut items: Vec<(usize, String, String, String)> = Vec::new(); // (msg idx, rel file, date, from)
    for (i, m) in messages.iter().enumerate() {
        let rel = m
            .get("voice_message")
            .and_then(Value::as_str)
            .or_else(|| {
                m.get("media_type")
                    .and_then(Value::as_str)
                    .filter(|t| *t == "voice_message" || *t == "video_message")
                    .and_then(|_| m.get("file").and_then(Value::as_str))
            });
        let Some(rel) = rel else { continue };
        let date = m
            .get("date_unixtime")
            .and_then(|v| v.as_str().map(String::from).or_else(|| v.as_i64().map(|n| n.to_string())))
            .or_else(|| m.get("date").and_then(Value::as_str).map(String::from))
            .unwrap_or_default();
        let from = m.get("from").and_then(Value::as_str).unwrap_or("").to_string();
        items.push((i, rel.to_string(), date, from));
    }

    let total = items.len();
    let mut out = Vec::new();
    for (n, (msg_idx, rel, date, from)) in items.into_iter().enumerate() {
        let shown = printable(&rel);
        progress(n + 1, total, &shown);
        let Some(path) = safe_export_path(base, &base_canon, &rel) else {
            eprintln!("warning: missing or unsafe file {shown}, skipped (message #{msg_idx})");
            continue;
        };
        match transcribe_file(engine, &path, lang, beam) {
            Ok(t) => out.push(json!({
                "message_index": msg_idx,
                "date": date,
                "from": from,
                "file": rel,
                "lang": t.lang,
                "duration": t.duration,
                "text": t.text,
                "words": t.words,
            })),
            Err(e) => eprintln!("warning: {shown}: {}", printable(&e)),
        }
    }
    Ok(out)
}

pub fn list_models(dir: &Path) -> Vec<String> {
    let mut names = Vec::new();
    if let Ok(rd) = std::fs::read_dir(dir) {
        for e in rd.flatten() {
            let p = e.path();
            let is_tzf = p.extension().is_some_and(|e| e == "tzf")
                || p.file_name().is_some_and(|n| n.to_string_lossy().ends_with(".tzf.gz"));
            if is_tzf && p.is_file() {
                let n = p.file_name().unwrap().to_string_lossy();
                let n = n.strip_suffix(".gz").unwrap_or(&n).strip_suffix(".tzf").unwrap_or(&n);
                names.push(n.to_string());
            }
        }
    }
    names.sort();
    names
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(text: &str, start: f32, end: f32, join: bool) -> WordOut {
        WordOut { text: text.into(), start, end, join }
    }

    #[test]
    fn joins_words_with_join_flag() {
        let words = [("Hello", false), (",", true), ("world", false), (".", true)];
        assert_eq!(join_words(words.into_iter()), "Hello, world.");
    }

    #[test]
    fn srt_time_formats() {
        assert_eq!(srt_time(0.0), "00:00:00,000");
        assert_eq!(srt_time(3661.5), "01:01:01,500");
    }

    #[test]
    fn export_path_stays_inside_base() {
        let base = std::env::temp_dir().join(format!("tgvoice-safe-export-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        std::fs::write(base.join("inside.oga"), b"x").unwrap();
        let outside = base.with_extension("outside");
        std::fs::write(&outside, b"x").unwrap();
        let base_canon = base.canonicalize().unwrap();
        assert!(safe_export_path(&base, &base_canon, "inside.oga").is_some());
        assert!(safe_export_path(&base, &base_canon, "../inside.oga").is_none());
        assert!(safe_export_path(&base, &base_canon, &outside.to_string_lossy()).is_none());
        let _ = std::fs::remove_file(&outside);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn transcript_formats() {
        let t = Transcript {
            file: "a.oga".into(),
            lang: "en".into(),
            duration: 3.0,
            text: "Hi there. Bye".into(),
            words: vec![
                w("Hi", 0.1, 0.3, false),
                w("there.", 0.4, 0.8, false),
                w("Bye", 2.5, 2.9, false),
            ],
        };
        let srt = t.to_srt();
        assert!(srt.contains("1\n00:00:00,100 --> 00:00:00,800\nHi there."), "{srt}");
        assert!(srt.contains("2\n00:00:02,500 --> 00:00:02,900\nBye"), "{srt}");
        let j: Value = serde_json::from_str(&t.to_json()).unwrap();
        assert_eq!(j["lang"], "en");
        assert_eq!(j["words"][0]["text"], "Hi");
    }
}
