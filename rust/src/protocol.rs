use crate::import::{import_json, import_plain_text};
use crate::model::{
    AppState, MasteryLevel, Settings, TtsBackendPreference, PROTOCOL_VERSION,
};
use crate::phonics::{build_hint, split_syllables};
use crate::pin::{hash_pin, PinGuard};
use crate::srs::{build_practice_queue, count_due_and_tricky, submit_answer};
use crate::storage::{load_or_init, with_locked_state};
use crate::tts::{detect_capabilities, speak_word};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::Path;

#[derive(Debug, Deserialize)]
pub struct Request {
    #[serde(default)]
    pub id: Option<String>,
    pub cmd: String,
    #[serde(default)]
    pub params: Value,
}

#[derive(Debug, Serialize)]
pub struct Response {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    pub ok: bool,
    pub protocol_version: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

impl Response {
    pub fn ok(id: Option<String>, data: Value) -> Self {
        Self {
            id,
            ok: true,
            protocol_version: PROTOCOL_VERSION,
            data: Some(data),
            error: None,
        }
    }

    pub fn err(id: Option<String>, message: impl Into<String>) -> Self {
        Self {
            id,
            ok: false,
            protocol_version: PROTOCOL_VERSION,
            data: None,
            error: Some(message.into()),
        }
    }
}

pub fn build_module_summary(state: &AppState) -> Value {
    let now = Utc::now();
    let (due_count, tricky_count) = count_due_and_tricky(state, now);
    let daily_goal = state.settings.daily_goal.max(1);
    let today_done = state.stats.today_completed;
    let remaining_goal = daily_goal.saturating_sub(today_done);
    let active_lists: Vec<&str> = state
        .lists
        .iter()
        .filter(|l| l.active)
        .map(|l| l.name.as_str())
        .collect();
    let active_words = state.active_words().len();
    let caps = detect_capabilities(&state.settings);

    let bar_text = if remaining_goal == 0 {
        format!("★ {}d · Done", state.stats.current_streak_days)
    } else if state.stats.current_streak_days > 0 {
        format!("★ {}d · {} left", state.stats.current_streak_days, remaining_goal)
    } else {
        format!("★ {} left", remaining_goal)
    };

    let tooltip = format!(
        "Kids Spelling Bee\nStreak: {} day(s) | Stars: {}\nToday: {}/{} words | Due: {} | Tricky: {}\nActive: {}",
        state.stats.current_streak_days,
        state.stats.total_stars,
        today_done,
        daily_goal,
        due_count,
        tricky_count,
        if active_lists.is_empty() {
            "None".to_string()
        } else {
            active_lists.join(", ")
        }
    );

    json!({
        "protocol_version": PROTOCOL_VERSION,
        "bar_text": bar_text,
        "tooltip": tooltip,
        "streak_days": state.stats.current_streak_days,
        "longest_streak_days": state.stats.longest_streak_days,
        "total_stars": state.stats.total_stars,
        "today_completed": today_done,
        "daily_goal": daily_goal,
        "remaining_goal": remaining_goal,
        "due_count": due_count,
        "tricky_count": tricky_count,
        "active_word_count": active_words,
        "active_lists": active_lists,
        "pin_configured": state.parent_pin_hash.is_some(),
        "tts": caps,
        "trophies_count": state.stats.trophies.len(),
    })
}

pub fn handle_request(
    req: Request,
    state: &mut AppState,
    state_path: &Path,
    pin_guard: &mut PinGuard,
) -> Response {
    let id = req.id.clone();
    let now = Utc::now();

    if req.cmd == "speak" {
        let Some(word_id) = req.params.get("word_id").and_then(Value::as_str) else {
            return Response::err(id, "missing 'word_id'");
        };
        let mode = req
            .params
            .get("mode")
            .and_then(Value::as_str)
            .unwrap_or("word");
        let latest = match load_or_init(state_path) {
            Ok(s) => s,
            Err(err) => return Response::err(id, format!("failed to load state: {err}")),
        };
        *state = latest;
        return match state.find_word_by_id(word_id) {
            Some((_, entry)) => {
                let outcome = speak_word(entry, mode, &state.settings);
                Response::ok(id, serde_json::to_value(outcome).unwrap_or(Value::Null))
            }
            None => Response::err(id, format!("unknown word_id '{word_id}'")),
        };
    }

    let tx = with_locked_state(state_path, |staged| {
        staged.normalize_today(now.date_naive());
        dispatch_command(&req, staged, pin_guard, now)
    });

    match tx {
        Ok((latest, data)) => {
            *state = latest;
            Response::ok(id, data)
        }
        Err(msg) => Response::err(id, msg),
    }
}

fn dispatch_command(
    req: &Request,
    state: &mut AppState,
    pin_guard: &mut PinGuard,
    now: chrono::DateTime<Utc>,
) -> Result<(Value, bool), String> {
    match req.cmd.as_str() {
        "status" => Ok((
            json!({
                "summary": build_module_summary(state),
                "stats": &state.stats,
                "settings": &state.settings,
            }),
            false,
        )),

        "next_word" => {
            let exclude = req.params.get("exclude_word_id").and_then(Value::as_str);
            let queue = build_practice_queue(state, now, exclude);
            if let Some(next) = queue.first() {
                let syllables = split_syllables(&next.entry.word);
                let hint1 = build_hint(
                    &next.entry.word,
                    1,
                    next.entry.custom_phonemes.as_deref(),
                );
                let prog = state.progress.get(&next.entry.word);
                Ok((
                    json!({
                        "word_id": next.entry.id,
                        "list_id": next.list.id,
                        "list_name": next.list.name,
                        "week_label": next.list.week_label,
                        "letter_count": next.entry.word.chars().filter(|c| c.is_alphabetic()).count(),
                        "syllable_count": syllables.len().max(1),
                        "masked": hint1.masked,
                        "has_sentence": next.entry.sentence.is_some(),
                        "mastery_level": next.mastery,
                        "is_due": next.is_due,
                        "attempts": prog.map_or(0, |p| p.attempts),
                        "accuracy": prog.map_or(0.0, |p| p.accuracy()),
                        "queue_remaining": queue.len(),
                    }),
                    false,
                ))
            } else {
                Ok((
                    json!({
                        "word_id": Value::Null,
                        "queue_remaining": 0,
                        "message": "No active word lists. Open the Parents tab to enable a starter pack or import a weekly list."
                    }),
                    false,
                ))
            }
        }

        "get_hint" => {
            let Some(word_id) = req.params.get("word_id").and_then(Value::as_str) else {
                return Err("missing 'word_id'".to_string());
            };
            let level = req
                .params
                .get("level")
                .and_then(Value::as_u64)
                .unwrap_or(1)
                .clamp(1, 4) as u8;

            match state.find_word_by_id(word_id) {
                Some((_, entry)) => {
                    let hint = build_hint(
                        &entry.word,
                        level,
                        entry.custom_phonemes.as_deref(),
                    );
                    Ok((serde_json::to_value(hint).unwrap_or(Value::Null), false))
                }
                None => Err(format!("unknown word_id '{word_id}'")),
            }
        }

        "check_answer" => {
            let Some(word_id) = req.params.get("word_id").and_then(Value::as_str) else {
                return Err("missing 'word_id'".to_string());
            };
            let Some(typed) = req.params.get("typed").and_then(Value::as_str) else {
                return Err("missing 'typed'".to_string());
            };
            let hints_used = req
                .params
                .get("hints_used")
                .and_then(Value::as_u64)
                .unwrap_or(0) as u32;

            match submit_answer(state, word_id, typed, hints_used, now) {
                Some(answer) => {
                    let summary = build_module_summary(state);
                    Ok((
                        json!({
                            "answer": answer,
                            "summary": summary,
                            "stats": &state.stats,
                        }),
                        true,
                    ))
                }
                None => Err(format!("unknown word_id '{word_id}'")),
            }
        }

        "speak" => {
            let Some(word_id) = req.params.get("word_id").and_then(Value::as_str) else {
                return Err("missing 'word_id'".to_string());
            };
            let mode = req
                .params
                .get("mode")
                .and_then(Value::as_str)
                .unwrap_or("word");
            match state.find_word_by_id(word_id) {
                Some((_, entry)) => {
                    let outcome = speak_word(entry, mode, &state.settings);
                    Ok((serde_json::to_value(outcome).unwrap_or(Value::Null), false))
                }
                None => Err(format!("unknown word_id '{word_id}'")),
            }
        }

        "list_word_lists" => {
            let lists: Vec<Value> = state
                .lists
                .iter()
                .map(|list| {
                    let mastered = list
                        .words
                        .iter()
                        .filter(|w| {
                            state
                                .progress
                                .get(&w.word)
                                .is_some_and(|p| p.mastery_level == MasteryLevel::Mastered)
                        })
                        .count();
                    let tricky = list
                        .words
                        .iter()
                        .filter(|w| {
                            state
                                .progress
                                .get(&w.word)
                                .is_some_and(|p| p.mastery_level == MasteryLevel::Tricky)
                        })
                        .count();
                    json!({
                        "id": list.id,
                        "name": list.name,
                        "week_label": list.week_label,
                        "grade_level": list.grade_level,
                        "active": list.active,
                        "builtin": list.builtin,
                        "word_count": list.words.len(),
                        "mastered_count": mastered,
                        "tricky_count": tricky,
                        "sample_words": list.words.iter().take(5).map(|w| &w.display).collect::<Vec<_>>(),
                    })
                })
                .collect();
            Ok((json!({ "lists": lists }), false))
        }

        "tricky_words" => {
            let mut items: Vec<Value> = state
                .progress
                .values()
                .filter(|p| p.mastery_level == MasteryLevel::Tricky || p.lapses > 0)
                .map(|p| {
                    json!({
                        "word": p.word_key,
                        "mastery_level": p.mastery_level,
                        "attempts": p.attempts,
                        "correct": p.correct,
                        "lapses": p.lapses,
                        "accuracy": (p.accuracy() * 100.0).round() as u32,
                        "patterns": p.tricky_patterns,
                    })
                })
                .collect();
            items.sort_by(|a, b| {
                let la = a.get("lapses").and_then(Value::as_u64).unwrap_or(0);
                let lb = b.get("lapses").and_then(Value::as_u64).unwrap_or(0);
                lb.cmp(&la)
            });
            Ok((json!({ "tricky_words": items }), false))
        }

        "parent_status" => Ok((
            json!({
                "pin_configured": state.parent_pin_hash.is_some(),
            }),
            false,
        )),

        "verify_pin" => {
            let provided = req.params.get("pin").and_then(Value::as_str);
            pin_guard
                .check_and_verify(state.parent_pin_hash.as_deref(), provided)
                .map(|()| (json!({ "verified": true }), false))
                .map_err(|e| e.to_string())
        }

        "set_pin" => {
            let current = req.params.get("current_pin").and_then(Value::as_str);
            let Some(new_pin) = req.params.get("new_pin").and_then(Value::as_str) else {
                return Err("missing 'new_pin'".to_string());
            };
            pin_guard
                .check_and_verify(state.parent_pin_hash.as_deref(), current)
                .map_err(|e| e.to_string())
                .and_then(|()| {
                    let hashed = hash_pin(new_pin).map_err(|e| e.to_string())?;
                    state.parent_pin_hash = Some(hashed);
                    Ok((json!({ "pin_configured": true }), true))
                })
        }

        "clear_pin" => {
            let current = req.params.get("current_pin").and_then(Value::as_str);
            pin_guard
                .check_and_verify(state.parent_pin_hash.as_deref(), current)
                .map_err(|e| e.to_string())
                .map(|()| {
                    state.parent_pin_hash = None;
                    (json!({ "pin_configured": false }), true)
                })
        }

        "import_list" => {
            let pin = req.params.get("pin").and_then(Value::as_str);
            pin_guard
                .check_and_verify(state.parent_pin_hash.as_deref(), pin)
                .map_err(|e| e.to_string())
                .and_then(|()| {
                    let name = req
                        .params
                        .get("name")
                        .and_then(Value::as_str)
                        .unwrap_or("Weekly Spelling List");
                    let week_label = req
                        .params
                        .get("week_label")
                        .and_then(Value::as_str)
                        .unwrap_or("");
                    let grade_level = req
                        .params
                        .get("grade_level")
                        .and_then(Value::as_str)
                        .unwrap_or("Custom");
                    let format = req
                        .params
                        .get("format")
                        .and_then(Value::as_str)
                        .unwrap_or("text");
                    let content = req
                        .params
                        .get("content")
                        .and_then(Value::as_str)
                        .unwrap_or("");
                    let activate = req
                        .params
                        .get("activate")
                        .and_then(Value::as_bool)
                        .unwrap_or(true);

                    let list = if format.eq_ignore_ascii_case("json") {
                        import_json(name, week_label, grade_level, content, activate, now)
                    } else {
                        import_plain_text(name, week_label, grade_level, content, activate, now)
                    }
                    .map_err(|e| e.to_string())?;

                    let count = list.words.len();
                    let list_id = list.id.clone();
                    let list_name = list.name.clone();
                    state.lists.insert(0, list);

                    Ok((
                        json!({
                            "list_id": list_id,
                            "name": list_name,
                            "word_count": count,
                            "summary": build_module_summary(state),
                        }),
                        true,
                    ))
                })
        }

        "set_list_active" => {
            let pin = req.params.get("pin").and_then(Value::as_str);
            let Some(list_id) = req.params.get("list_id").and_then(Value::as_str) else {
                return Err("missing 'list_id'".to_string());
            };
            let active = req
                .params
                .get("active")
                .and_then(Value::as_bool)
                .unwrap_or(true);

            pin_guard
                .check_and_verify(state.parent_pin_hash.as_deref(), pin)
                .map_err(|e| e.to_string())
                .and_then(|()| {
                    let Some(list) = state.lists.iter_mut().find(|l| l.id == list_id) else {
                        return Err(format!("unknown list_id '{list_id}'"));
                    };
                    list.active = active;
                    Ok((
                        json!({
                            "list_id": list_id,
                            "active": active,
                            "summary": build_module_summary(state),
                        }),
                        true,
                    ))
                })
        }

        "delete_list" => {
            let pin = req.params.get("pin").and_then(Value::as_str);
            let Some(list_id) = req.params.get("list_id").and_then(Value::as_str) else {
                return Err("missing 'list_id'".to_string());
            };
            pin_guard
                .check_and_verify(state.parent_pin_hash.as_deref(), pin)
                .map_err(|e| e.to_string())
                .and_then(|()| {
                    let Some(pos) = state.lists.iter().position(|l| l.id == list_id) else {
                        return Err(format!("unknown list_id '{list_id}'"));
                    };
                    if state.lists[pos].builtin {
                        return Err("built-in starter packs cannot be deleted (disable instead)".to_string());
                    }
                    state.lists.remove(pos);
                    Ok((
                        json!({
                            "deleted": list_id,
                            "summary": build_module_summary(state),
                        }),
                        true,
                    ))
                })
        }

        "update_settings" => {
            let pin = req.params.get("pin").and_then(Value::as_str);
            pin_guard
                .check_and_verify(state.parent_pin_hash.as_deref(), pin)
                .map_err(|e| e.to_string())
                .map(|()| {
                    apply_settings_patch(&mut state.settings, &req.params);
                    state.stats.daily_goal = state.settings.daily_goal;
                    (
                        json!({
                            "settings": &state.settings,
                            "summary": build_module_summary(state),
                        }),
                        true,
                    )
                })
        }

        "reset_progress" => {
            let pin = req.params.get("pin").and_then(Value::as_str);
            pin_guard
                .check_and_verify(state.parent_pin_hash.as_deref(), pin)
                .map_err(|e| e.to_string())
                .map(|()| {
                    state.progress.clear();
                    state.stats = Default::default();
                    state.stats.daily_goal = state.settings.daily_goal;
                    state.normalize_today(now.date_naive());
                    (
                        json!({
                            "reset": true,
                            "summary": build_module_summary(state),
                        }),
                        true,
                    )
                })
        }

        other => Err(format!("unknown command '{other}'")),
    }
}

fn apply_settings_patch(settings: &mut Settings, params: &Value) {
    if let Some(rate) = params.get("speech_rate").and_then(Value::as_f64) {
        settings.speech_rate = (rate as f32).clamp(0.55, 1.5);
    }
    if let Some(goal) = params.get("daily_goal").and_then(Value::as_u64) {
        settings.daily_goal = (goal as u32).clamp(1, 100);
    }
    if let Some(speak_sentence) = params.get("speak_sentence").and_then(Value::as_bool) {
        settings.speak_sentence = speak_sentence;
    }
    if let Some(backend) = params.get("tts_backend").and_then(Value::as_str) {
        settings.tts_backend = match backend {
            "piper" => TtsBackendPreference::Piper,
            "espeak-ng" | "espeak_ng" => TtsBackendPreference::EspeakNg,
            "spd-say" | "spd_say" => TtsBackendPreference::SpdSay,
            "none" => TtsBackendPreference::None,
            _ => TtsBackendPreference::Auto,
        };
    }
    if let Some(model) = params.get("piper_model").and_then(Value::as_str) {
        let trimmed = model.trim();
        settings.piper_model = if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_string())
        };
    }
    if let Some(dir) = params.get("audio_dir").and_then(Value::as_str) {
        let trimmed = dir.trim();
        settings.audio_dir = if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_string())
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::load_or_init;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_state_path(tag: &str) -> std::path::PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!("omarchy-spelling-bee-test-{tag}-{nanos}.json"))
    }

    #[test]
    fn full_json_protocol_flow_with_pin_and_import() {
        let path = temp_state_path("protocol");
        let mut state = load_or_init(&path).unwrap();
        let mut guard = PinGuard::default();

        // 1. Set parent PIN
        let r = handle_request(
            Request {
                id: Some("1".into()),
                cmd: "set_pin".into(),
                params: json!({ "new_pin": "4321" }),
            },
            &mut state,
            &path,
            &mut guard,
        );
        assert!(r.ok);

        // 2. Import without PIN should fail
        let r_fail = handle_request(
            Request {
                id: Some("2".into()),
                cmd: "import_list".into(),
                params: json!({
                    "name": "Week 9",
                    "format": "text",
                    "content": "galaxy | We live in the Milky Way galaxy."
                }),
            },
            &mut state,
            &path,
            &mut guard,
        );
        assert!(!r_fail.ok);

        // 3. Import with valid PIN succeeds
        let r_ok = handle_request(
            Request {
                id: Some("3".into()),
                cmd: "import_list".into(),
                params: json!({
                    "pin": "4321",
                    "name": "Week 9",
                    "week_label": "Week 9",
                    "grade_level": "3",
                    "format": "text",
                    "content": "galaxy | We live in the Milky Way galaxy.\ncomet"
                }),
            },
            &mut state,
            &path,
            &mut guard,
        );
        assert!(r_ok.ok);
        let list_id = r_ok.data.unwrap()["list_id"].as_str().unwrap().to_string();

        // 4. Get next word, request hint, and check answer
        let r_next = handle_request(
            Request {
                id: Some("4".into()),
                cmd: "next_word".into(),
                params: json!({}),
            },
            &mut state,
            &path,
            &mut guard,
        );
        assert!(r_next.ok);
        let word_id = r_next.data.unwrap()["word_id"].as_str().unwrap().to_string();

        let r_hint = handle_request(
            Request {
                id: Some("5".into()),
                cmd: "get_hint".into(),
                params: json!({ "word_id": word_id, "level": 3 }),
            },
            &mut state,
            &path,
            &mut guard,
        );
        assert!(r_hint.ok);

        let expected = state.find_word_by_id(&word_id).unwrap().1.word.clone();
        let r_ans = handle_request(
            Request {
                id: Some("6".into()),
                cmd: "check_answer".into(),
                params: json!({ "word_id": word_id, "typed": expected, "hints_used": 1 }),
            },
            &mut state,
            &path,
            &mut guard,
        );
        assert!(r_ans.ok);
        assert_eq!(r_ans.data.unwrap()["answer"]["correct"], true);

        // 5. Delete custom list with PIN
        let r_del = handle_request(
            Request {
                id: Some("7".into()),
                cmd: "delete_list".into(),
                params: json!({ "pin": "4321", "list_id": list_id }),
            },
            &mut state,
            &path,
            &mut guard,
        );
        assert!(r_del.ok);

        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn independent_panels_do_not_overwrite_each_others_saved_changes() {
        let path = temp_state_path("multi-panel");
        let mut panel_a_state = load_or_init(&path).unwrap();
        let mut panel_b_state = load_or_init(&path).unwrap();
        let mut guard_a = PinGuard::default();
        let mut guard_b = PinGuard::default();

        // Panel A answers a word and saves progress.
        let r_next = handle_request(
            Request {
                id: Some("a1".into()),
                cmd: "next_word".into(),
                params: json!({}),
            },
            &mut panel_a_state,
            &path,
            &mut guard_a,
        );
        assert!(r_next.ok);
        let word_id = r_next.data.unwrap()["word_id"].as_str().unwrap().to_string();
        let expected = panel_a_state.find_word_by_id(&word_id).unwrap().1.word.clone();

        let r_ans = handle_request(
            Request {
                id: Some("a2".into()),
                cmd: "check_answer".into(),
                params: json!({ "word_id": word_id, "typed": expected, "hints_used": 0 }),
            },
            &mut panel_a_state,
            &path,
            &mut guard_a,
        );
        assert!(r_ans.ok);
        assert_eq!(panel_a_state.stats.today_completed, 1);

        // Panel B still holds stale in-memory state (0 completed), then updates settings.
        assert_eq!(panel_b_state.stats.today_completed, 0);
        let r_set = handle_request(
            Request {
                id: Some("b1".into()),
                cmd: "update_settings".into(),
                params: json!({ "daily_goal": 15 }),
            },
            &mut panel_b_state,
            &path,
            &mut guard_b,
        );
        assert!(r_set.ok);

        // Both Panel A's completed word and Panel B's daily_goal must be preserved on disk.
        let reloaded = load_or_init(&path).unwrap();
        assert_eq!(reloaded.stats.today_completed, 1);
        assert_eq!(reloaded.settings.daily_goal, 15);
        assert_eq!(panel_b_state.stats.today_completed, 1);
        assert_eq!(panel_b_state.settings.daily_goal, 15);

        let _ = std::fs::remove_file(&path);
    }
}
