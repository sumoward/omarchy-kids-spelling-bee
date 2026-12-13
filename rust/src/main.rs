mod import;
mod model;
mod phonics;
mod pin;
mod protocol;
mod srs;
mod starter_packs;
mod storage;
mod tts;

use pin::PinGuard;
use protocol::{build_module_summary, handle_request, Request, Response};
use std::io::{self, BufRead, Write};
use std::process::ExitCode;
use storage::{default_state_path, load_existing_read_only, load_or_init};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mode = args.first().map(String::as_str).unwrap_or("module");

    let state_path = default_state_path();
    let state_res = if mode == "module" {
        match load_existing_read_only(&state_path) {
            Ok(Some(existing)) => Ok(existing),
            Ok(None) => load_or_init(&state_path),
            Err(err) => Err(err),
        }
    } else {
        load_or_init(&state_path)
    };
    let mut state = match state_res {
        Ok(s) => s,
        Err(err) => {
            let resp = Response::err(None, format!("failed to load state: {err}"));
            let _ = writeln!(io::stdout(), "{}", serde_json::to_string(&resp).unwrap_or_default());
            return ExitCode::FAILURE;
        }
    };

    match mode {
        "module" => {
            let summary = build_module_summary(&state);
            if let Ok(line) = serde_json::to_string(&summary) {
                let _ = writeln!(io::stdout(), "{line}");
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        "request" => {
            let mut input = String::new();
            if let Err(err) = io::stdin().read_line(&mut input) {
                let resp = Response::err(None, format!("failed to read stdin: {err}"));
                let _ = writeln!(io::stdout(), "{}", serde_json::to_string(&resp).unwrap_or_default());
                return ExitCode::FAILURE;
            }
            let mut guard = PinGuard::default();
            let resp = match serde_json::from_str::<Request>(input.trim()) {
                Ok(req) => handle_request(req, &mut state, &state_path, &mut guard),
                Err(err) => Response::err(None, format!("invalid JSON request: {err}")),
            };
            let _ = writeln!(io::stdout(), "{}", serde_json::to_string(&resp).unwrap_or_default());
            ExitCode::SUCCESS
        }
        "daemon" => {
            let stdin = io::stdin();
            let mut stdout = io::stdout();
            let mut guard = PinGuard::default();

            for line_res in stdin.lock().lines() {
                let Ok(line) = line_res else {
                    break;
                };
                let trimmed = line.trim();
                if trimmed.is_empty() {
                    continue;
                }
                let resp = match serde_json::from_str::<Request>(trimmed) {
                    Ok(req) => handle_request(req, &mut state, &state_path, &mut guard),
                    Err(err) => Response::err(None, format!("invalid JSON request: {err}")),
                };
                if let Ok(encoded) = serde_json::to_string(&resp) {
                    if writeln!(stdout, "{encoded}").is_err() || stdout.flush().is_err() {
                        break;
                    }
                }
            }
            ExitCode::SUCCESS
        }
        "--version" | "-V" | "version" => {
            let _ = writeln!(
                io::stdout(),
                "{} {}",
                env!("CARGO_PKG_NAME"),
                env!("CARGO_PKG_VERSION")
            );
            ExitCode::SUCCESS
        }
        _ => {
            let _ = writeln!(
                io::stderr(),
                "Usage: {} <module|request|daemon|version>\nNote: Parent PINs and payloads are accepted only over stdin JSON-lines.",
                env!("CARGO_PKG_NAME")
            );
            ExitCode::from(2)
        }
    }
}
