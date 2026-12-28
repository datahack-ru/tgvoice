//! Toggle dictation: record the microphone, transcribe with TinyASR, paste into the focused app.
//!
//! First run starts a background recorder; next run stops it, transcribes the raw PCM,
//! copies the text to the clipboard and pastes with Ctrl+V through ydotool (or xdotool).

use crate::{Engine, resolve_models_dir};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread::sleep;
use std::time::Duration;
#[cfg(unix)]
use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};

const RATE: usize = 16_000;
const MIN_SAMPLES: usize = RATE * 3 / 10; // ignore accidental double-taps

fn state_dir() -> Result<PathBuf, String> {
    let base = match std::env::var_os("XDG_RUNTIME_DIR") {
        Some(v) if !v.is_empty() => PathBuf::from(v),
        _ => match std::env::var_os("HOME") {
            Some(v) if !v.is_empty() => PathBuf::from(v).join(".local/state"),
            _ => return Err("neither XDG_RUNTIME_DIR nor HOME is set".into()),
        },
    };
    let dir = base.join("tgvoice");
    #[cfg(unix)]
    {
        let mut builder = fs::DirBuilder::new();
        builder.recursive(true).mode(0o700);
        builder.create(&dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
        let md = fs::symlink_metadata(&dir)
            .map_err(|e| format!("cannot inspect {}: {e}", dir.display()))?;
        if !md.is_dir() {
            return Err(format!("{} is not a directory", dir.display()));
        }
        let self_uid = fs::metadata("/proc/self").ok().map(|m| m.uid());
        if self_uid.is_some_and(|u| md.uid() != u) {
            return Err(format!("{} is not owned by this user", dir.display()));
        }
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o700))
            .map_err(|e| format!("cannot secure {}: {e}", dir.display()))?;
    }
    #[cfg(not(unix))]
    {
        fs::create_dir_all(&dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    }
    Ok(dir)
}

fn notify(summary: &str, body: &str) {
    // Fire and forget with a timeout: a wedged notification daemon must never
    // block recording or pasting.
    let _ = Command::new("timeout")
        .args(["2", "notify-send", "-a", "tgvoice", "-t", "3000", summary, body])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
}

fn alive(pid: u32) -> bool {
    let proc = Path::new("/proc").join(pid.to_string());
    let Ok(cmd) = fs::read_to_string(proc.join("cmdline")) else {
        return false;
    };
    cmd.contains("parecord") || cmd.contains("arecord")
}

fn read_pid() -> Option<u32> {
    let dir = state_dir().ok()?;
    fs::read_to_string(dir.join("dictate.pid"))
        .ok()?
        .trim()
        .parse()
        .ok()
}

fn decode_s16le(bytes: &[u8]) -> Vec<f32> {
    bytes
        .chunks_exact(2)
        .map(|c| i16::from_le_bytes([c[0], c[1]]) as f32 / 32768.0)
        .collect()
}

/// Shorten for notification bodies.
fn preview(text: &str, max_chars: usize) -> String {
    let mut out: String = text.chars().take(max_chars).collect();
    if text.chars().count() > max_chars {
        out.push('…');
    }
    out
}

fn start() -> Result<(), String> {
    let dir = state_dir()?;
    let pcm = dir.join("dictate.pcm");
    let pidfile = dir.join("dictate.pid");
    let _ = fs::remove_file(&pcm);
    let _ = fs::remove_file(&pidfile);

    let parecord = Command::new("parecord")
        .args(["--raw", "--format=s16le", "--rate=16000", "--channels=1"])
        .arg(&pcm)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    let mut child = match parecord {
        Ok(c) => c,
        Err(_) => Command::new("arecord")
            .args(["-q", "-t", "raw", "-f", "S16_LE", "-r", "16000", "-c", "1"])
            .arg(&pcm)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("no recorder found (parecord or arecord): {e}"))?,
    };
    let mut pf = match OpenOptions::new().write(true).create_new(true).open(&pidfile) {
        Ok(f) => f,
        Err(e) => {
            let _ = child.kill();
            return Err(format!("cannot write pid: {e}"));
        }
    };
    if let Err(e) = pf.write_all(child.id().to_string().as_bytes()) {
        let _ = child.kill();
        let _ = fs::remove_file(&pidfile);
        return Err(format!("cannot write pid: {e}"));
    }
    notify("Recording…", "Press the shortcut again to stop");
    Ok(())
}

/// Copy text, returning the reader client that can verify the selection.
fn copy_to_clipboard(text: &str) -> Result<&'static str, String> {
    // xclip first: it works without a focused Wayland surface (wl-copy can
    // block), and GNOME bridges the X11 clipboard to Wayland apps.
    let clients: [(&str, &[&str], &str); 2] = [
        ("xclip", &["-selection", "clipboard"], "xclip"),
        ("wl-copy", &[], "wl-paste"),
    ];
    let mut last_err = String::from("no clipboard tool found (install wl-clipboard or xclip)");
    for (cmd, args, reader) in clients {
        let child = Command::new(cmd)
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
        let Ok(mut child) = child else { continue };
        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(text.as_bytes());
        }
        // xclip/wl-copy fork a daemon that keeps serving the selection, so a
        // process still running after a moment means the copy worked; wait
        // only for clients that exit on their own (errors).
        for _ in 0..12 {
            match child.try_wait() {
                Ok(Some(s)) if s.success() => return Ok(reader),
                Ok(Some(s)) => {
                    last_err = format!("{cmd} failed: {s}");
                    break;
                }
                Ok(None) => sleep(Duration::from_millis(50)),
                Err(e) => {
                    last_err = format!("{cmd} failed: {e}");
                    break;
                }
            }
        }
        if child.try_wait().ok().flatten().is_none() {
            return Ok(reader);
        }
    }
    Err(last_err)
}

/// Poll the clipboard until it actually serves `text` (avoids pasting stale content).
fn clipboard_ready(reader: &str, text: &str) -> bool {
    let args: &[&str] = if reader == "xclip" {
        &["-selection", "clipboard", "-o"]
    } else {
        &[]
    };
    for _ in 0..20 {
        if let Ok(out) = Command::new("timeout")
            .arg("1")
            .arg(reader)
            .args(args)
            .stderr(Stdio::null())
            .output()
        {
            if out.status.success() && String::from_utf8_lossy(&out.stdout).trim_end() == text.trim_end() {
                return true;
            }
        }
        sleep(Duration::from_millis(50));
    }
    false
}

fn paste() -> bool {
    if Command::new("ydotool")
        .args(["key", "29:1", "47:1", "47:0", "29:0"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
    {
        return true;
    }
    Command::new("xdotool")
        .args(["key", "ctrl+v"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

fn stop(model: &str, models_dir: Option<&str>, lang: &str, beam: usize, no_paste: bool) -> Result<(), String> {
    let dir = state_dir()?;
    let pcm_path = dir.join("dictate.pcm");
    let pidfile = dir.join("dictate.pid");
    let pid = read_pid().ok_or("recorder pid missing")?;

    let _ = Command::new("kill").arg("-TERM").arg(pid.to_string()).status();
    for _ in 0..40 {
        if !alive(pid) {
            break;
        }
        sleep(Duration::from_millis(50));
    }
    let bytes = fs::read(&pcm_path).map_err(|e| format!("cannot read recording: {e}"))?;
    let _ = fs::remove_file(&pcm_path);
    let _ = fs::remove_file(&pidfile);

    let pcm = decode_s16le(&bytes);
    if pcm.len() < MIN_SAMPLES {
        notify("tgvoice", "Recording too short");
        return Ok(());
    }
    notify("Transcribing…", "");
    let dir = resolve_models_dir(models_dir);
    let engine = Engine::load(&dir, model)?;
    let t = engine.transcribe_pcm("microphone", &pcm, lang, beam)?;
    let text = t.text.trim().to_string();
    if text.is_empty() {
        notify("tgvoice", "No speech detected");
        return Ok(());
    }
    println!("{text}");
    let reader = copy_to_clipboard(&text)?;
    let ready = clipboard_ready(reader, &text);
    let pasted = !no_paste && ready && paste();
    if !ready {
        notify("tgvoice (clipboard not ready)", &preview(&text, 140));
    } else if pasted {
        notify("tgvoice", &preview(&text, 140));
    } else {
        notify("tgvoice (copied to clipboard)", &preview(&text, 140));
    }
    Ok(())
}

/// Entry point for `tgvoice dictate`: starts recording, or stops + transcribes if already recording.
pub fn run(
    model: &str,
    models_dir: Option<&str>,
    lang: &str,
    beam: usize,
    no_paste: bool,
) -> Result<(), String> {
    if read_pid().is_some_and(|p| alive(p)) {
        let result = stop(model, models_dir, lang, beam, no_paste);
        if let Err(e) = &result {
            notify("tgvoice error", &preview(e, 160));
        }
        result
    } else {
        start()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_s16le_mono() {
        let bytes: Vec<u8> = [0i16, i16::MAX, i16::MIN]
            .iter()
            .flat_map(|s| s.to_le_bytes())
            .collect();
        let pcm = decode_s16le(&bytes);
        assert_eq!(pcm.len(), 3);
        assert_eq!(pcm[0], 0.0);
        assert!((pcm[1] - 1.0).abs() < 1e-4);
        assert_eq!(pcm[2], -1.0);
    }

    #[test]
    fn preview_truncates_by_chars() {
        assert_eq!(preview("abcdef", 3), "abc…");
        assert_eq!(preview("abc", 3), "abc");
    }
}
