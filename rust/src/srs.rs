use crate::model::{
    AppState, MasteryLevel, TrickyPattern, Trophy, WordEntry, WordList, WordProgress,
};
use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct LetterDiff {
    pub expected: Option<char>,
    pub typed: Option<char>,
    pub status: String, // "match", "wrong", "missing", "extra"
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnswerResult {
    pub word_id: String,
    pub correct: bool,
    pub expected: String,
    pub typed: String,
    pub feedback: String,
    pub diff: Vec<LetterDiff>,
    pub detected_patterns: Vec<String>,
    pub mastery_level: MasteryLevel,
    pub stars_earned: u32,
    pub new_trophies: Vec<Trophy>,
    pub next_due_in_hours: f64,
}

/// Normalizes a spelling attempt for comparison (case-insensitive, trimmed, collapsed spaces).
pub fn normalize_spelling(input: &str) -> String {
    input
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_ascii_lowercase()
}

/// Computes a kid-friendly letter-by-letter alignment between `expected` and `typed` via DP.
pub fn compute_letter_diff(expected: &str, typed: &str) -> Vec<LetterDiff> {
    let a: Vec<char> = expected.chars().collect();
    let b: Vec<char> = typed.chars().collect();
    let n = a.len();
    let m = b.len();

    let mut dp = vec![vec![0usize; m + 1]; n + 1];
    for (i, row) in dp.iter_mut().enumerate().take(n + 1) {
        row[0] = i;
    }
    for (j, val) in dp[0].iter_mut().enumerate().take(m + 1) {
        *val = j;
    }
    for i in 1..=n {
        for j in 1..=m {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            dp[i][j] = (dp[i - 1][j] + 1)
                .min(dp[i][j - 1] + 1)
                .min(dp[i - 1][j - 1] + cost);
        }
    }

    let mut out = Vec::new();
    let (mut i, mut j) = (n, m);
    while i > 0 || j > 0 {
        if i > 0 && j > 0 && a[i - 1] == b[j - 1] && dp[i][j] == dp[i - 1][j - 1] {
            out.push(LetterDiff {
                expected: Some(a[i - 1]),
                typed: Some(b[j - 1]),
                status: "match".to_string(),
            });
            i -= 1;
            j -= 1;
        } else if i > 0 && j > 0 && dp[i][j] == dp[i - 1][j - 1] + 1 {
            out.push(LetterDiff {
                expected: Some(a[i - 1]),
                typed: Some(b[j - 1]),
                status: "wrong".to_string(),
            });
            i -= 1;
            j -= 1;
        } else if i > 0 && dp[i][j] == dp[i - 1][j] + 1 {
            out.push(LetterDiff {
                expected: Some(a[i - 1]),
                typed: None,
                status: "missing".to_string(),
            });
            i -= 1;
        } else {
            out.push(LetterDiff {
                expected: None,
                typed: Some(b[j - 1]),
                status: "extra".to_string(),
            });
            j -= 1;
        }
    }
    out.reverse();
    out
}

/// Detects common English spelling mistake patterns so parents and kids can see what is tricky.
pub fn analyze_mistake_patterns(expected: &str, typed: &str) -> Vec<(String, String)> {
    let mut found: Vec<(String, String)> = Vec::new();
    if expected == typed || typed.is_empty() {
        return found;
    }

    // 1. ie / ei swap (e.g. "freind" for "friend")
    if (expected.contains("ie") && typed.contains("ei"))
        || (expected.contains("ei") && typed.contains("ie"))
    {
        found.push(("ie_ei_swap".to_string(), "ie / ei vowel order".to_string()));
    }

    // 2. Missing silent trailing 'e'
    if expected.ends_with('e') && !typed.ends_with('e') && expected.len() >= 3 {
        let without_e = &expected[..expected.len() - 1];
        if without_e == typed || typed.ends_with(&expected[expected.len() - 2..expected.len() - 1])
        {
            found.push((
                "silent_e".to_string(),
                "missing silent magic 'e' at the end".to_string(),
            ));
        }
    }

    // 3. Double consonant omission or extra double
    let doubles = [
        "bb", "dd", "ff", "gg", "ll", "mm", "nn", "pp", "rr", "ss", "tt", "zz",
    ];
    for dbl in doubles {
        if expected.contains(dbl) && !typed.contains(dbl) {
            found.push((
                "double_letter".to_string(),
                format!("double '{dbl}' letter"),
            ));
            break;
        }
    }

    // 4. Adjacent letter transposition (Damerau-style)
    let a: Vec<char> = expected.chars().collect();
    let b: Vec<char> = typed.chars().collect();
    if a.len() == b.len() {
        for idx in 0..a.len().saturating_sub(1) {
            if a[idx] != b[idx] && a[idx] == b[idx + 1] && a[idx + 1] == b[idx] {
                found.push((
                    "transposition".to_string(),
                    format!("swapped '{}{}'", a[idx], a[idx + 1]),
                ));
                break;
            }
        }
    }

    // 5. Common digraph / vowel team misses
    let phonics_groups = [
        ("igh", "vowel_team"),
        ("ough", "vowel_team"),
        ("tion", "suffix"),
        ("sion", "suffix"),
        ("ea", "vowel_team"),
        ("ee", "vowel_team"),
        ("ai", "vowel_team"),
        ("oa", "vowel_team"),
        ("ou", "vowel_team"),
        ("ph", "digraph"),
        ("kn", "silent_letter"),
        ("wr", "silent_letter"),
        ("wh", "digraph"),
        ("th", "digraph"),
        ("sh", "digraph"),
        ("ch", "digraph"),
    ];
    for (pat, kind) in phonics_groups {
        if expected.contains(pat) && !typed.contains(pat) {
            found.push((kind.to_string(), format!("phonics chunk '{pat}'")));
            break;
        }
    }

    if found.is_empty() {
        if typed.len() < expected.len() {
            found.push(("omission".to_string(), "missing letter(s)".to_string()));
        } else if typed.len() > expected.len() {
            found.push(("insertion".to_string(), "extra letter(s)".to_string()));
        } else {
            found.push(("substitution".to_string(), "letter substitution".to_string()));
        }
    }

    found
}

fn record_tricky_patterns(progress: &mut WordProgress, patterns: &[(String, String)]) {
    for (kind, detail) in patterns {
        if let Some(existing) = progress
            .tricky_patterns
            .iter_mut()
            .find(|p| p.kind == *kind && p.detail == *detail)
        {
            existing.count = existing.count.saturating_add(1);
        } else {
            progress.tricky_patterns.push(TrickyPattern {
                kind: kind.clone(),
                detail: detail.clone(),
                count: 1,
            });
        }
    }
    progress
        .tricky_patterns
        .sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.kind.cmp(&b.kind)));
    progress.tricky_patterns.truncate(6);
}

/// Applies an SM-2/FSRS-inspired review update to a single `WordProgress`.
pub fn update_sm2(
    progress: &mut WordProgress,
    correct: bool,
    hints_used: u32,
    now: DateTime<Utc>,
) {
    progress.attempts = progress.attempts.saturating_add(1);
    progress.hint_uses = progress.hint_uses.saturating_add(hints_used);
    progress.last_reviewed = Some(now);

    let quality: f64 = if !correct {
        1.0
    } else if hints_used == 0 {
        5.0
    } else if hints_used == 1 {
        4.0
    } else {
        3.0
    };

    if correct {
        progress.correct = progress.correct.saturating_add(1);
        progress.repetitions = progress.repetitions.saturating_add(1);

        let next_interval_days = match progress.repetitions {
            1 => {
                if hints_used == 0 {
                    1.0
                } else {
                    0.5
                }
            }
            2 => {
                if hints_used == 0 {
                    3.0
                } else {
                    1.5
                }
            }
            _ => (progress.interval_days.max(1.0) * progress.ease_factor).min(60.0),
        };
        progress.interval_days = next_interval_days;

        // SM-2 ease factor update
        let ef_delta = 0.1 - (5.0 - quality) * (0.08 + (5.0 - quality) * 0.02);
        progress.ease_factor = (progress.ease_factor + ef_delta).clamp(1.3, 3.0);

        let secs = (progress.interval_days * 86_400.0).round() as i64;
        progress.due_at = now + Duration::seconds(secs.max(1800));
    } else {
        progress.lapses = progress.lapses.saturating_add(1);
        progress.repetitions = 0;
        progress.interval_days = 0.0;
        progress.ease_factor = (progress.ease_factor - 0.25).max(1.3);
        // Re-surface tricky word soon (within 3 minutes) so the child reinforces it right away.
        progress.due_at = now + Duration::minutes(3);
    }

    progress.mastery_level = classify_mastery(progress);
}

fn classify_mastery(progress: &WordProgress) -> MasteryLevel {
    if progress.attempts == 0 {
        return MasteryLevel::New;
    }
    if progress.repetitions >= 3 && progress.accuracy() >= 0.8 && progress.interval_days >= 3.0 {
        return MasteryLevel::Mastered;
    }
    if progress.lapses >= 2 || (progress.attempts >= 2 && progress.accuracy() < 0.65) {
        return MasteryLevel::Tricky;
    }
    if progress.correct == 0 && progress.lapses >= 1 {
        return MasteryLevel::Tricky;
    }
    MasteryLevel::Learning
}

/// Evaluates an answer, updates spaced repetition, streaks, stars, and trophies.
pub fn submit_answer(
    state: &mut AppState,
    word_id: &str,
    typed_raw: &str,
    hints_used: u32,
    now: DateTime<Utc>,
) -> Option<AnswerResult> {
    let (_, entry) = state.find_word_by_id(word_id)?;
    let expected = entry.word.clone();
    let display = entry.display.clone();
    let typed = normalize_spelling(typed_raw);
    let correct = typed == expected;

    let diff = compute_letter_diff(&expected, &typed);
    let patterns = if correct {
        Vec::new()
    } else {
        analyze_mistake_patterns(&expected, &typed)
    };

    let progress = state
        .progress
        .entry(expected.clone())
        .or_insert_with(|| WordProgress::new(&expected, now));
    let was_tricky = progress.mastery_level == MasteryLevel::Tricky;
    update_sm2(progress, correct, hints_used, now);
    if !patterns.is_empty() {
        record_tricky_patterns(progress, &patterns);
    }
    let mastery_level = progress.mastery_level;
    let next_due_in_hours = ((progress.due_at - now).num_seconds().max(0) as f64) / 3600.0;

    // Update daily stats & streaks
    let today = now.date_naive();
    state.normalize_today(today);

    let mut stars_earned = 0u32;
    if correct {
        stars_earned = match hints_used {
            0 => 3,
            1 => 2,
            _ => 1,
        };
        if was_tricky {
            stars_earned += 1;
        }
        state.stats.total_stars = state.stats.total_stars.saturating_add(u64::from(stars_earned));
        state.stats.today_completed = state.stats.today_completed.saturating_add(1);
        state.stats.session_correct_streak = state.stats.session_correct_streak.saturating_add(1);

        match state.stats.last_practice_date {
            Some(last) if last == today => {}
            Some(last) if (today - last).num_days() == 1 => {
                state.stats.current_streak_days =
                    state.stats.current_streak_days.saturating_add(1);
                state.stats.last_practice_date = Some(today);
            }
            _ => {
                state.stats.current_streak_days = 1;
                state.stats.last_practice_date = Some(today);
            }
        }
        if state.stats.current_streak_days > state.stats.longest_streak_days {
            state.stats.longest_streak_days = state.stats.current_streak_days;
        }
    } else {
        state.stats.session_correct_streak = 0;
    }

    let new_trophies = evaluate_trophies(state, was_tricky && correct, now);

    let feedback = if correct {
        if hints_used == 0 {
            format!("Spot on! \"{display}\" (+{stars_earned} stars)")
        } else {
            format!("Great job! \"{display}\" (+{stars_earned} stars)")
        }
    } else if let Some((_, detail)) = patterns.first() {
        format!("Almost! Watch the {detail}. Try again or tap Hint.")
    } else {
        "Nice try! Listen again or tap Hint for a clue.".to_string()
    };

    Some(AnswerResult {
        word_id: word_id.to_string(),
        correct,
        expected: display,
        typed,
        feedback,
        diff,
        detected_patterns: patterns.into_iter().map(|(_, d)| d).collect(),
        mastery_level,
        stars_earned,
        new_trophies,
        next_due_in_hours,
    })
}

fn evaluate_trophies(
    state: &mut AppState,
    tamed_tricky: bool,
    now: DateTime<Utc>,
) -> Vec<Trophy> {
    let mut unlocked = Vec::new();
    let has = |state: &AppState, id: &str| state.stats.trophies.iter().any(|t| t.id == id);

    let candidates: Vec<(&str, &str, &str, &str, bool)> = vec![
        (
            "first_word",
            "First Buzz",
            "Spelled your very first word!",
            "★",
            state.stats.total_stars > 0,
        ),
        (
            "five_in_a_row",
            "Super Speller",
            "Spelled 5 words right in a row!",
            "⚡",
            state.stats.session_correct_streak >= 5,
        ),
        (
            "daily_goal",
            "Daily Champion",
            "Finished today's spelling goal!",
            "🏆",
            state.stats.today_completed >= state.settings.daily_goal.max(1),
        ),
        (
            "streak_3",
            "3-Day Streak",
            "Practiced spelling 3 days in a row!",
            "🔥",
            state.stats.current_streak_days >= 3,
        ),
        (
            "streak_7",
            "Weekly Bee",
            "Practiced spelling 7 days in a row!",
            "👑",
            state.stats.current_streak_days >= 7,
        ),
        (
            "tricky_tamer",
            "Tricky Tamer",
            "Conquered a tricky spelling word!",
            "🌟",
            tamed_tricky,
        ),
        (
            "stars_50",
            "50-Star Hive",
            "Collected 50 golden spelling stars!",
            "✨",
            state.stats.total_stars >= 50,
        ),
        (
            "stars_100",
            "100-Star Master",
            "Collected 100 golden spelling stars!",
            "🎖",
            state.stats.total_stars >= 100,
        ),
    ];

    for (id, title, desc, icon, condition) in candidates {
        if condition && !has(state, id) {
            let trophy = Trophy {
                id: id.to_string(),
                title: title.to_string(),
                description: desc.to_string(),
                icon: icon.to_string(),
                earned_at: now,
            };
            state.stats.trophies.push(trophy.clone());
            unlocked.push(trophy);
        }
    }

    unlocked
}

#[derive(Debug, Clone)]
pub struct QueuedWord<'a> {
    pub list: &'a WordList,
    pub entry: &'a WordEntry,
    pub mastery: MasteryLevel,
    pub is_due: bool,
}

/// Builds a prioritized practice queue from all active word lists.
/// Priority: (0) due Tricky, (1) due Learning, (2) New, (3) due Mastered, (4) non-due Tricky/Learning, (5) other.
pub fn build_practice_queue<'a>(
    state: &'a AppState,
    now: DateTime<Utc>,
    exclude_word_id: Option<&str>,
) -> Vec<QueuedWord<'a>> {
    let active = state.active_words();
    let mut scored: Vec<(u8, i64, QueuedWord<'a>)> = active
        .into_iter()
        .map(|(list, entry)| {
            let prog = state.progress.get(&entry.word);
            let (mastery, is_due, due_ts) = match prog {
                None => (MasteryLevel::New, true, 0),
                Some(p) => (p.mastery_level, p.due_at <= now, p.due_at.timestamp()),
            };
            let priority = match (mastery, is_due) {
                (MasteryLevel::Tricky, true) => 0,
                (MasteryLevel::Learning, true) => 1,
                (MasteryLevel::New, _) => 2,
                (MasteryLevel::Mastered, true) => 3,
                (MasteryLevel::Tricky, false) => 4,
                (MasteryLevel::Learning, false) => 5,
                (MasteryLevel::Mastered, false) => 6,
            };
            (
                priority,
                due_ts,
                QueuedWord {
                    list,
                    entry,
                    mastery,
                    is_due,
                },
            )
        })
        .collect();

    scored.sort_by(|a, b| {
        a.0.cmp(&b.0)
            .then_with(|| a.1.cmp(&b.1))
            .then_with(|| a.2.entry.word.cmp(&b.2.entry.word))
    });

    // Avoid repeating the exact same word back-to-back if there are other words available.
    if let Some(ex) = exclude_word_id {
        if scored.len() > 1 && scored[0].2.entry.id == ex {
            scored.swap(0, 1);
        }
    }

    scored.into_iter().map(|(_, _, q)| q).collect()
}

pub fn count_due_and_tricky(state: &AppState, now: DateTime<Utc>) -> (usize, usize) {
    let mut due = 0usize;
    let mut tricky = 0usize;
    for (_, entry) in state.active_words() {
        match state.progress.get(&entry.word) {
            None => due += 1,
            Some(p) => {
                if p.due_at <= now {
                    due += 1;
                }
                if p.mastery_level == MasteryLevel::Tricky {
                    tricky += 1;
                }
            }
        }
    }
    (due, tricky)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{ProfileStats, Settings, STATE_SCHEMA_VERSION};
    use crate::starter_packs::builtin_starter_packs;
    use std::collections::BTreeMap;

    fn sample_state(now: DateTime<Utc>) -> AppState {
        AppState {
            schema_version: STATE_SCHEMA_VERSION,
            parent_pin_hash: None,
            lists: builtin_starter_packs(now),
            progress: BTreeMap::new(),
            stats: ProfileStats::default(),
            settings: Settings::default(),
        }
    }

    #[test]
    fn sm2_grows_interval_on_correct_and_resets_on_lapse() {
        let now = Utc::now();
        let mut prog = WordProgress::new("friend", now);

        update_sm2(&mut prog, true, 0, now);
        assert_eq!(prog.repetitions, 1);
        assert!(prog.interval_days >= 1.0);

        update_sm2(&mut prog, true, 0, now + Duration::days(1));
        assert_eq!(prog.repetitions, 2);
        assert!(prog.interval_days >= 3.0);

        update_sm2(&mut prog, true, 0, now + Duration::days(4));
        assert_eq!(prog.mastery_level, MasteryLevel::Mastered);

        // Now lapse twice -> becomes Tricky
        update_sm2(&mut prog, false, 0, now + Duration::days(10));
        assert_eq!(prog.repetitions, 0);
        update_sm2(&mut prog, false, 0, now + Duration::days(10));
        assert_eq!(prog.mastery_level, MasteryLevel::Tricky);
    }

    #[test]
    fn detects_tricky_spelling_patterns() {
        let p1 = analyze_mistake_patterns("friend", "freind");
        assert!(p1.iter().any(|(k, _)| k == "ie_ei_swap"));

        let p2 = analyze_mistake_patterns("cake", "cak");
        assert!(p2.iter().any(|(k, _)| k == "silent_e"));

        let p3 = analyze_mistake_patterns("apple", "aple");
        assert!(p3.iter().any(|(k, _)| k == "double_letter"));
    }

    #[test]
    fn submit_answer_updates_streaks_stars_and_trophies() {
        let now = Utc::now();
        let mut state = sample_state(now);
        let word_id = state.active_words()[0].1.id.clone();
        let expected = state.active_words()[0].1.word.clone();

        let res = submit_answer(&mut state, &word_id, &expected, 0, now).unwrap();
        assert!(res.correct);
        assert_eq!(res.stars_earned, 3);
        assert_eq!(state.stats.current_streak_days, 1);
        assert!(res.new_trophies.iter().any(|t| t.id == "first_word"));
    }

    #[test]
    fn queue_prioritizes_due_tricky_words_first() {
        let now = Utc::now();
        let mut state = sample_state(now);
        let target = state.active_words()[3].1.word.clone();
        let mut prog = WordProgress::new(&target, now);
        prog.lapses = 3;
        prog.attempts = 4;
        prog.correct = 1;
        prog.mastery_level = MasteryLevel::Tricky;
        prog.due_at = now - Duration::minutes(5);
        state.progress.insert(target.clone(), prog);

        let queue = build_practice_queue(&state, now, None);
        assert_eq!(queue[0].entry.word, target);
    }
}
