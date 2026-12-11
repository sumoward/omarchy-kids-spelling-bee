use crate::model::{Settings, TtsBackendPreference, WordEntry};
use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TtsCapabilities {
    pub piper: bool,
    pub espeak_ng: bool,
    pub spd_say: bool,
    pub audio_player: Option<String>,
    pub active_backend: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SpeakOutcome {
    pub spoken: bool,
    pub backend_used: String,
    pub message: String,
}

fn command_exists(name: &str) -> bool {
    let Some(path_var) = std::env::var_os("PATH") else {
        return false;
    };
    for dir in std::env::split_paths(&path_var) {
        let candidate = dir.join(name);
        if candidate.is_file() {
            return true;
        }
    }
    false
}

fn detect_audio_player() -> Option<String> {
    for player in ["pw-play", "paplay", "aplay"] {
        if command_exists(player) {
            return Some(player.to_string());
        }
    }
    None
}

pub fn detect_capabilities(settings: &Settings) -> TtsCapabilities {
    let piper = command_exists("piper") && settings.piper_model.as_deref().is_some_and(|p| Path::new(p).is_file());
    let espeak_ng = command_exists("espeak-ng") || command_exists("espeak");
    let spd_say = command_exists("spd-say");
    let audio_player = detect_audio_player();

    let active_backend = match settings.tts_backend {
        TtsBackendPreference::None => "none",
        TtsBackendPreference::Piper if piper => "piper",
        TtsBackendPreference::EspeakNg if espeak_ng => "espeak-ng",
        TtsBackendPreference::SpdSay if spd_say => "spd-say",
        TtsBackendPreference::Auto => {
            if piper {
                "piper"
            } else if espeak_ng {
                "espeak-ng"
            } else if spd_say {
                "spd-say"
            } else {
                "none"
            }
        }
        _ => {
            // Fallback to any available local engine if preferred one is missing.
            if espeak_ng {
                "espeak-ng"
            } else if spd_say {
                "spd-say"
            } else if piper {
                "piper"
            } else {
                "none"
            }
        }
    }
    .to_string();

    TtsCapabilities {
        piper,
        espeak_ng,
        spd_say,
        audio_player,
        active_backend,
    }
}

fn find_prerecorded_audio(entry: &WordEntry, settings: &Settings) -> Option<PathBuf> {
    if let Some(ref explicit) = entry.audio_path {
        let p = PathBuf::from(explicit);
        if p.is_file() {
            return Some(p);
        }
    }
    if let Some(ref dir) = settings.audio_dir {
        let base = Path::new(dir);
        for ext in ["wav", "ogg", "flac", "mp3"] {
            let candidate = base.join(format!("{}.{ext}", entry.word));
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

fn play_audio_file(path: &Path, player: &str) -> Result<(), String> {
    let mut cmd = Command::new(player);
    cmd.arg(path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    cmd.spawn()
        .map(|_| ())
        .map_err(|e| format!("failed to start {player}: {e}"))
}

fn speak_with_espeak(text: &str, rate: f32) -> Result<(), String> {
    let bin = if command_exists("espeak-ng") {
        "espeak-ng"
    } else {
        "espeak"
    };
    let wpm = ((150.0 * rate.clamp(0.55, 1.5)).round() as u32).clamp(80, 240);
    let mut child = Command::new(bin)
        .args(["-s", &wpm.to_string(), "--stdin"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("failed to launch {bin}: {e}"))?;

    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(text.as_bytes());
        let _ = stdin.write_all(b"\n");
    }
    Ok(())
}

fn speak_with_spd_say(text: &str, rate: f32) -> Result<(), String> {
    // spd-say rate is -100..100 (0 is default).
    let spd_rate = (((rate.clamp(0.55, 1.5) - 1.0) * 100.0).round() as i32).clamp(-60, 60);
    Command::new("spd-say")
        .args(["-r", &spd_rate.to_string(), "--", text])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("failed to launch spd-say: {e}"))
}

fn speak_with_piper(text: &str, rate: f32, model_path: &str, player: &str) -> Result<(), String> {
    // Piper length_scale > 1.0 slows speech down.
    let length_scale = (1.0 / rate.clamp(0.55, 1.5)).clamp(0.65, 1.8);
    let mut piper = Command::new("piper")
        .args([
            "--model",
            model_path,
            "--length_scale",
            &format!("{length_scale:.2}"),
            "--output-raw",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("failed to launch piper: {e}"))?;

    if let Some(mut stdin) = piper.stdin.take() {
        let _ = stdin.write_all(text.as_bytes());
        let _ = stdin.write_all(b"\n");
    }

    let Some(piper_out) = piper.stdout.take() else {
        return Err("piper produced no stdout".to_string());
    };

    let mut play_cmd = Command::new(player);
    match player {
        "aplay" => {
            play_cmd.args(["-r", "22050", "-f", "S16_LE", "-t", "raw", "-"]);
        }
        "pw-play" => {
            play_cmd.args(["--rate", "22050", "--format", "s16", "--channels", "1", "-"]);
        }
        _ => {
            play_cmd.args(["--raw", "--rate=22050", "--format=s16le", "--channels=1"]);
        }
    }

    play_cmd
        .stdin(Stdio::from(piper_out))
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("failed to launch {player} for piper output: {e}"))
}

pub fn speak_word(entry: &WordEntry, mode: &str, settings: &Settings) -> SpeakOutcome {
    let caps = detect_capabilities(settings);

    // 1. Prerecorded audio takes priority for plain "word" mode when present.
    if mode == "word" {
        if let (Some(audio_path), Some(player)) =
            (find_prerecorded_audio(entry, settings), caps.audio_player.as_deref())
        {
            return match play_audio_file(&audio_path, player) {
                Ok(()) => SpeakOutcome {
                    spoken: true,
                    backend_used: format!("audio:{player}"),
                    message: "Playing prerecorded word audio.".to_string(),
                },
                Err(err) => SpeakOutcome {
                    spoken: false,
                    backend_used: "audio".to_string(),
                    message: err,
                },
            };
        }
    }

    let (text, effective_rate) = match mode {
        "slow" => (entry.display.clone(), (settings.speech_rate * 0.72).clamp(0.55, 1.0)),
        "sentence" => match &entry.sentence {
            Some(s) if !s.trim().is_empty() => (s.clone(), settings.speech_rate),
            _ => (
                format!("Spell the word: {}", entry.display),
                settings.speech_rate,
            ),
        },
        "spell" => {
            let spelled = entry
                .display
                .chars()
                .map(|c| c.to_string())
                .collect::<Vec<_>>()
                .join(", ");
            (spelled, (settings.speech_rate * 0.78).clamp(0.55, 1.0))
        }
        _ => (entry.display.clone(), settings.speech_rate),
    };

    match caps.active_backend.as_str() {
        "piper" => {
            if let (Some(model), Some(player)) =
                (settings.piper_model.as_deref(), caps.audio_player.as_deref())
            {
                match speak_with_piper(&text, effective_rate, model, player) {
                    Ok(()) => SpeakOutcome {
                        spoken: true,
                        backend_used: "piper".to_string(),
                        message: "Speaking with Piper.".to_string(),
                    },
                    Err(e) => SpeakOutcome {
                        spoken: false,
                        backend_used: "piper".to_string(),
                        message: e,
                    },
                }
            } else {
                SpeakOutcome {
                    spoken: false,
                    backend_used: "none".to_string(),
                    message: "Piper requires a local .onnx model and an audio player (pw-play/aplay).".to_string(),
                }
            }
        }
        "espeak-ng" => match speak_with_espeak(&text, effective_rate) {
            Ok(()) => SpeakOutcome {
                spoken: true,
                backend_used: "espeak-ng".to_string(),
                message: "Speaking with espeak-ng.".to_string(),
            },
            Err(e) => SpeakOutcome {
                spoken: false,
                backend_used: "espeak-ng".to_string(),
                message: e,
            },
        },
        "spd-say" => match speak_with_spd_say(&text, effective_rate) {
            Ok(()) => SpeakOutcome {
                spoken: true,
                backend_used: "spd-say".to_string(),
                message: "Speaking with spd-say.".to_string(),
            },
            Err(e) => SpeakOutcome {
                spoken: false,
                backend_used: "spd-say".to_string(),
                message: e,
            },
        },
        _ => SpeakOutcome {
            spoken: false,
            backend_used: "none".to_string(),
            message: "No local TTS engine found. Install espeak-ng, piper, or speech-dispatcher for spoken words.".to_string(),
        },
    }
}
