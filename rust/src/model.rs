use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const STATE_SCHEMA_VERSION: u32 = 1;
pub const PROTOCOL_VERSION: u32 = 1;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct WordEntry {
    pub id: String,
    pub word: String,
    pub display: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sentence: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_phonemes: Option<Vec<String>>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct WordList {
    pub id: String,
    pub name: String,
    pub week_label: String,
    pub grade_level: String,
    pub active: bool,
    pub builtin: bool,
    pub words: Vec<WordEntry>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum MasteryLevel {
    New,
    Learning,
    Tricky,
    Mastered,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TrickyPattern {
    pub kind: String,
    pub detail: String,
    pub count: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WordProgress {
    pub word_key: String,
    pub ease_factor: f64,
    pub interval_days: f64,
    pub repetitions: u32,
    pub lapses: u32,
    pub attempts: u32,
    pub correct: u32,
    pub hint_uses: u32,
    pub last_reviewed: Option<DateTime<Utc>>,
    pub due_at: DateTime<Utc>,
    pub mastery_level: MasteryLevel,
    #[serde(default)]
    pub tricky_patterns: Vec<TrickyPattern>,
}

impl WordProgress {
    pub fn new(word_key: impl Into<String>, now: DateTime<Utc>) -> Self {
        Self {
            word_key: word_key.into(),
            ease_factor: 2.5,
            interval_days: 0.0,
            repetitions: 0,
            lapses: 0,
            attempts: 0,
            correct: 0,
            hint_uses: 0,
            last_reviewed: None,
            due_at: now,
            mastery_level: MasteryLevel::New,
            tricky_patterns: Vec::new(),
        }
    }

    pub fn accuracy(&self) -> f64 {
        if self.attempts == 0 {
            0.0
        } else {
            (self.correct as f64) / (self.attempts as f64)
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Trophy {
    pub id: String,
    pub title: String,
    pub description: String,
    pub icon: String,
    pub earned_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProfileStats {
    pub current_streak_days: u32,
    pub longest_streak_days: u32,
    pub last_practice_date: Option<NaiveDate>,
    pub total_stars: u64,
    pub session_correct_streak: u32,
    pub today_completed: u32,
    pub today_date: Option<NaiveDate>,
    pub daily_goal: u32,
    #[serde(default)]
    pub trophies: Vec<Trophy>,
}

impl Default for ProfileStats {
    fn default() -> Self {
        Self {
            current_streak_days: 0,
            longest_streak_days: 0,
            last_practice_date: None,
            total_stars: 0,
            session_correct_streak: 0,
            today_completed: 0,
            today_date: None,
            daily_goal: 10,
            trophies: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum TtsBackendPreference {
    #[default]
    Auto,
    Piper,
    EspeakNg,
    SpdSay,
    None,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Settings {
    pub tts_backend: TtsBackendPreference,
    pub speech_rate: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub piper_model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio_dir: Option<String>,
    pub daily_goal: u32,
    pub speak_sentence: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            tts_backend: TtsBackendPreference::Auto,
            speech_rate: 0.9,
            piper_model: None,
            audio_dir: None,
            daily_goal: 10,
            speak_sentence: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppState {
    pub schema_version: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_pin_hash: Option<String>,
    pub lists: Vec<WordList>,
    pub progress: BTreeMap<String, WordProgress>,
    pub stats: ProfileStats,
    pub settings: Settings,
}

impl AppState {
    pub fn find_word_by_id(&self, word_id: &str) -> Option<(&WordList, &WordEntry)> {
        for list in &self.lists {
            if let Some(word) = list.words.iter().find(|w| w.id == word_id) {
                return Some((list, word));
            }
        }
        None
    }

    pub fn active_words(&self) -> Vec<(&WordList, &WordEntry)> {
        let mut seen = std::collections::HashSet::new();
        let mut out = Vec::new();
        for list in &self.lists {
            if !list.active {
                continue;
            }
            for word in &list.words {
                if seen.insert(word.word.clone()) {
                    out.push((list, word));
                }
            }
        }
        out
    }

    pub fn normalize_today(&mut self, today: NaiveDate) {
        if self.stats.today_date != Some(today) {
            self.stats.today_date = Some(today);
            self.stats.today_completed = 0;
        }
        if let Some(last) = self.stats.last_practice_date {
            let days_gap = (today - last).num_days();
            if days_gap > 1 {
                self.stats.current_streak_days = 0;
            }
        }
    }
}
