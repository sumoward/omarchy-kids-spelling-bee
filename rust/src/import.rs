use crate::model::{WordEntry, WordList};
use chrono::{DateTime, Utc};
use serde::Deserialize;
use std::collections::HashSet;
use thiserror::Error;

const MAX_WORD_LEN: usize = 64;
const MAX_LIST_WORDS: usize = 200;

#[derive(Debug, Error)]
pub enum ImportError {
    #[error("word list name cannot be empty")]
    EmptyName,
    #[error("no valid words found in input")]
    NoValidWords,
    #[error("invalid JSON word list: {0}")]
    InvalidJson(String),
    #[error("word list exceeds maximum of {MAX_LIST_WORDS} words")]
    TooManyWords,
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum JsonImportShape {
    Structured {
        #[serde(default)]
        name: Option<String>,
        #[serde(default)]
        week_label: Option<String>,
        #[serde(default)]
        grade_level: Option<String>,
        words: Vec<JsonWordItem>,
    },
    Items(Vec<JsonWordItem>),
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum JsonWordItem {
    Plain(String),
    Detailed {
        word: String,
        #[serde(default)]
        sentence: Option<String>,
        #[serde(default)]
        audio_path: Option<String>,
        #[serde(default)]
        phonemes: Option<Vec<String>>,
    },
}

fn sanitize_word(raw: &str) -> Option<(String, String)> {
    let trimmed = raw
        .trim()
        .trim_matches(|c: char| matches!(c, ',' | ';' | '.' | '"' | '•' | '*' | '\t'));
    // Strip leading numbering like "1. apple" or "12) friend"
    let stripped = strip_leading_number(trimmed);
    let collapsed = stripped
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if collapsed.is_empty() || collapsed.chars().count() > MAX_WORD_LEN {
        return None;
    }
    if !collapsed
        .chars()
        .all(|c| c.is_alphabetic() || matches!(c, '-' | '\'' | ' '))
    {
        return None;
    }
    if !collapsed.chars().any(char::is_alphabetic) {
        return None;
    }
    Some((collapsed.to_ascii_lowercase(), collapsed))
}

fn strip_leading_number(s: &str) -> &str {
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        i += 1;
    }
    if i > 0 && i < bytes.len() && matches!(bytes[i], b'.' | b')' | b':') {
        s[i + 1..].trim_start()
    } else {
        s
    }
}

fn slugify(name: &str, now: DateTime<Utc>) -> String {
    let slug: String = name
        .to_ascii_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect::<String>()
        .trim_matches('-')
        .to_string();
    let prefix = if slug.is_empty() { "list" } else { &slug };
    format!("custom-{prefix}-{}", now.timestamp())
}

pub fn import_plain_text(
    name: &str,
    week_label: &str,
    grade_level: &str,
    content: &str,
    active: bool,
    now: DateTime<Utc>,
) -> Result<WordList, ImportError> {
    let clean_name = name.trim();
    if clean_name.is_empty() {
        return Err(ImportError::EmptyName);
    }

    let list_id = slugify(clean_name, now);
    let mut seen = HashSet::new();
    let mut words = Vec::new();

    for raw_line in content.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }

        // Check for "word | sentence" or "word - sentence" format first.
        if let Some((left, right)) = line
            .split_once('|')
            .or_else(|| line.split_once(" - "))
            .or_else(|| line.split_once('\t'))
        {
            if let Some((norm, display)) = sanitize_word(left) {
                if seen.insert(norm.clone()) {
                    let sentence = right.trim();
                    words.push(WordEntry {
                        id: format!("{list_id}:{}", words.len()),
                        word: norm,
                        display,
                        sentence: if sentence.is_empty() {
                            None
                        } else {
                            Some(sentence.to_string())
                        },
                        audio_path: None,
                        custom_phonemes: None,
                    });
                }
            }
            continue;
        }

        // Otherwise allow comma-separated words on a single line.
        for token in line.split(',') {
            if let Some((norm, display)) = sanitize_word(token) {
                if seen.insert(norm.clone()) {
                    words.push(WordEntry {
                        id: format!("{list_id}:{}", words.len()),
                        word: norm,
                        display,
                        sentence: None,
                        audio_path: None,
                        custom_phonemes: None,
                    });
                }
            }
        }
    }

    if words.is_empty() {
        return Err(ImportError::NoValidWords);
    }
    if words.len() > MAX_LIST_WORDS {
        return Err(ImportError::TooManyWords);
    }

    Ok(WordList {
        id: list_id,
        name: clean_name.to_string(),
        week_label: if week_label.trim().is_empty() {
            clean_name.to_string()
        } else {
            week_label.trim().to_string()
        },
        grade_level: if grade_level.trim().is_empty() {
            "Custom".to_string()
        } else {
            grade_level.trim().to_string()
        },
        active,
        builtin: false,
        words,
        created_at: now,
    })
}

pub fn import_json(
    default_name: &str,
    default_week: &str,
    default_grade: &str,
    content: &str,
    active: bool,
    now: DateTime<Utc>,
) -> Result<WordList, ImportError> {
    let parsed: JsonImportShape =
        serde_json::from_str(content).map_err(|e| ImportError::InvalidJson(e.to_string()))?;

    let (name, week_label, grade_level, items) = match parsed {
        JsonImportShape::Structured {
            name,
            week_label,
            grade_level,
            words,
        } => (
            name.unwrap_or_else(|| default_name.to_string()),
            week_label.unwrap_or_else(|| default_week.to_string()),
            grade_level.unwrap_or_else(|| default_grade.to_string()),
            words,
        ),
        JsonImportShape::Items(items) => (
            default_name.to_string(),
            default_week.to_string(),
            default_grade.to_string(),
            items,
        ),
    };

    let clean_name = name.trim();
    if clean_name.is_empty() {
        return Err(ImportError::EmptyName);
    }

    let list_id = slugify(clean_name, now);
    let mut seen = HashSet::new();
    let mut words = Vec::new();

    for item in items {
        let (raw_word, sentence, audio_path, custom_phonemes) = match item {
            JsonWordItem::Plain(w) => (w, None, None, None),
            JsonWordItem::Detailed {
                word,
                sentence,
                audio_path,
                phonemes,
            } => (word, sentence, audio_path, phonemes),
        };
        if let Some((norm, display)) = sanitize_word(&raw_word) {
            if seen.insert(norm.clone()) {
                words.push(WordEntry {
                    id: format!("{list_id}:{}", words.len()),
                    word: norm,
                    display,
                    sentence: sentence.and_then(|s| {
                        let t = s.trim();
                        if t.is_empty() {
                            None
                        } else {
                            Some(t.to_string())
                        }
                    }),
                    audio_path,
                    custom_phonemes,
                });
            }
        }
    }

    if words.is_empty() {
        return Err(ImportError::NoValidWords);
    }
    if words.len() > MAX_LIST_WORDS {
        return Err(ImportError::TooManyWords);
    }

    Ok(WordList {
        id: list_id,
        name: clean_name.to_string(),
        week_label: if week_label.trim().is_empty() {
            clean_name.to_string()
        } else {
            week_label.trim().to_string()
        },
        grade_level: if grade_level.trim().is_empty() {
            "Custom".to_string()
        } else {
            grade_level.trim().to_string()
        },
        active,
        builtin: false,
        words,
        created_at: now,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn imports_plain_text_with_sentences_numbers_and_dedup() {
        let raw = r#"
# Week 7 school list
1. friend | My best friend loves soccer.
2) apple - She ate a red apple.
school, happy, friend
"#;
        let list = import_plain_text("Week 7", "Week 7", "2", raw, true, Utc::now()).unwrap();
        assert_eq!(list.words.len(), 4);
        assert_eq!(list.words[0].word, "friend");
        assert_eq!(
            list.words[0].sentence.as_deref(),
            Some("My best friend loves soccer.")
        );
        assert_eq!(list.words[1].word, "apple");
        assert_eq!(list.words[2].word, "school");
        assert_eq!(list.words[3].word, "happy");
    }

    #[test]
    fn imports_json_array_and_structured_object() {
        let json_arr = r#"["bright", {"word": "listen", "sentence": "Listen closely."}]"#;
        let list = import_json("Week 8", "Week 8", "2", json_arr, true, Utc::now()).unwrap();
        assert_eq!(list.words.len(), 2);
        assert_eq!(list.words[1].sentence.as_deref(), Some("Listen closely."));

        let json_obj = r#"{"name": "Science Week", "grade_level": "3", "words": ["planet", "gravity"]}"#;
        let list2 = import_json("Fallback", "", "", json_obj, true, Utc::now()).unwrap();
        assert_eq!(list2.name, "Science Week");
        assert_eq!(list2.grade_level, "3");
        assert_eq!(list2.words.len(), 2);
    }

    #[test]
    fn rejects_empty_or_invalid_inputs() {
        assert!(matches!(
            import_plain_text("", "W1", "1", "cat", true, Utc::now()),
            Err(ImportError::EmptyName)
        ));
        assert!(matches!(
            import_plain_text("W1", "W1", "1", "12345\n###", true, Utc::now()),
            Err(ImportError::NoValidWords)
        ));
    }
}
