use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PhonemeChunk {
    pub letters: String,
    pub clue: String,
    pub kind: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct HintPayload {
    pub level: u8,
    pub max_level: u8,
    pub syllable_count: usize,
    pub syllables: Vec<String>,
    pub masked: String,
    pub phonemes: Vec<PhonemeChunk>,
    pub clue_text: String,
}

fn is_vowel(c: char) -> bool {
    matches!(c.to_ascii_lowercase(), 'a' | 'e' | 'i' | 'o' | 'u' | 'y')
}

fn is_strict_vowel(c: char) -> bool {
    matches!(c.to_ascii_lowercase(), 'a' | 'e' | 'i' | 'o' | 'u')
}

/// Breaks a single English word into approximate orthographic syllables for kid-friendly hints.
pub fn split_syllables(word: &str) -> Vec<String> {
    let lower = word.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return Vec::new();
    }
    if lower.contains(' ') {
        return lower
            .split_whitespace()
            .flat_map(split_syllables)
            .collect();
    }
    if lower.contains('-') {
        return lower
            .split('-')
            .filter(|s| !s.is_empty())
            .flat_map(split_syllables)
            .collect();
    }

    let chars: Vec<char> = lower.chars().collect();
    if chars.len() <= 3 {
        return vec![lower];
    }

    // Find vowel nuclei (contiguous vowel runs).
    let mut nuclei: Vec<(usize, usize)> = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        if is_vowel(chars[i]) {
            let start = i;
            while i < chars.len() && is_vowel(chars[i]) {
                i += 1;
            }
            nuclei.push((start, i));
        } else {
            i += 1;
        }
    }

    // Silent trailing 'e' does not form its own syllable unless preceded by consonant + 'l' (e.g. "apple", "table").
    if nuclei.len() > 1 {
        if let Some(&(start, end)) = nuclei.last() {
            if end == chars.len() && end - start == 1 && chars[start] == 'e' {
                let is_le = start >= 2 && chars[start - 1] == 'l' && !is_vowel(chars[start - 2]);
                if !is_le {
                    nuclei.pop();
                }
            }
        }
    }

    if nuclei.len() <= 1 {
        return vec![lower];
    }

    // Determine split points between consecutive vowel nuclei.
    let inseparable_onsets = [
        "bl", "br", "ch", "cl", "cr", "dr", "fl", "fr", "gh", "gl", "gr", "kn", "ph", "pl", "pr",
        "qu", "sc", "sh", "sk", "sl", "sm", "sn", "sp", "st", "sw", "th", "tr", "tw", "wh", "wr",
        "sch", "scr", "shr", "spl", "spr", "str", "thr",
    ];

    let mut splits: Vec<usize> = Vec::new();
    for pair in nuclei.windows(2) {
        let (_s1, e1) = pair[0];
        let (s2, _e2) = pair[1];
        let cons_len = s2.saturating_sub(e1);
        let split_at = match cons_len {
            0 => s2,
            1 => e1, // V-CV (open syllable bias)
            2 => {
                let cluster: String = chars[e1..s2].iter().collect();
                if inseparable_onsets.contains(&cluster.as_str()) {
                    e1
                } else {
                    e1 + 1 // VC-CV (e.g. ap-ple, hap-py)
                }
            }
            _ => {
                // Keep inseparable 2- or 3-letter onset with next syllable.
                let last3: String = chars[s2.saturating_sub(3)..s2].iter().collect();
                let last2: String = chars[s2.saturating_sub(2)..s2].iter().collect();
                if inseparable_onsets.contains(&last3.as_str()) && s2 - 3 > e1 {
                    s2 - 3
                } else if inseparable_onsets.contains(&last2.as_str()) {
                    s2 - 2
                } else {
                    e1 + 1
                }
            }
        };
        if split_at > 0 && split_at < chars.len() {
            splits.push(split_at);
        }
    }

    let mut result = Vec::new();
    let mut prev = 0;
    for sp in splits {
        if sp > prev {
            result.push(chars[prev..sp].iter().collect());
            prev = sp;
        }
    }
    if prev < chars.len() {
        result.push(chars[prev..].iter().collect());
    }

    if result.is_empty() {
        vec![lower]
    } else {
        result
    }
}

/// Breaks a word into kid-friendly phonics grapheme chunks with sound clues.
pub fn chunk_phonemes(word: &str, custom_override: Option<&[String]>) -> Vec<PhonemeChunk> {
    if let Some(custom) = custom_override {
        if !custom.is_empty() {
            return custom
                .iter()
                .map(|chunk| {
                    let (clue, kind) = describe_grapheme(&chunk.to_ascii_lowercase());
                    PhonemeChunk {
                        letters: chunk.clone(),
                        clue: clue.to_string(),
                        kind: kind.to_string(),
                    }
                })
                .collect();
        }
    }

    let lower = word.trim().to_ascii_lowercase();
    let bytes = lower.as_bytes();
    let mut chunks = Vec::new();
    let mut i = 0;

    // Ordered longest-first so multi-letter phonics patterns match greedily.
    let multi_patterns: &[(&str, &str, &str)] = &[
        ("ough", "tricky vowel team (as in through/thought)", "vowel_team"),
        ("eigh", "long a sound (as in eight)", "vowel_team"),
        ("tion", "\"shun\" ending (as in station)", "suffix"),
        ("sion", "\"zhun/shun\" ending (as in vision)", "suffix"),
        ("tial", "\"shul\" ending (as in essential)", "suffix"),
        ("cial", "\"shul\" ending (as in special)", "suffix"),
        ("igh", "long i sound (as in light)", "vowel_team"),
        ("tch", "\"ch\" sound after short vowel (as in catch)", "digraph"),
        ("dge", "\"j\" sound after short vowel (as in bridge)", "digraph"),
        ("str", "3-letter blend (as in star/street)", "blend"),
        ("spr", "3-letter blend (as in spring)", "blend"),
        ("scr", "3-letter blend (as in screen)", "blend"),
        ("spl", "3-letter blend (as in splash)", "blend"),
        ("thr", "3-letter blend (as in three)", "blend"),
        ("shr", "3-letter blend (as in shrink)", "blend"),
        ("air", "r-controlled sound (as in chair)", "r_controlled"),
        ("ear", "r-controlled sound (as in hear/bear)", "r_controlled"),
        ("sh", "digraph (as in ship)", "digraph"),
        ("ch", "digraph (as in cheese)", "digraph"),
        ("th", "digraph (as in think/this)", "digraph"),
        ("wh", "digraph (as in whale)", "digraph"),
        ("ph", "\"f\" sound (as in phone)", "digraph"),
        ("ck", "\"k\" sound after short vowel (as in duck)", "digraph"),
        ("ng", "nasal sound (as in ring)", "digraph"),
        ("qu", "\"kw\" sound (as in queen)", "digraph"),
        ("kn", "silent k (as in know)", "silent"),
        ("wr", "silent w (as in write)", "silent"),
        ("gh", "silent or \"f\" (as in night/laugh)", "silent"),
        ("ee", "long e vowel team (as in tree)", "vowel_team"),
        ("ea", "vowel team (as in leaf/bread)", "vowel_team"),
        ("ai", "long a vowel team (as in rain)", "vowel_team"),
        ("ay", "long a at end (as in play)", "vowel_team"),
        ("oa", "long o vowel team (as in boat)", "vowel_team"),
        ("ow", "vowel team (as in snow/cow)", "vowel_team"),
        ("ou", "vowel team (as in cloud)", "vowel_team"),
        ("oo", "vowel team (as in moon/book)", "vowel_team"),
        ("oi", "diphthong (as in coin)", "vowel_team"),
        ("oy", "diphthong (as in toy)", "vowel_team"),
        ("au", "vowel team (as in autumn)", "vowel_team"),
        ("aw", "vowel team (as in draw)", "vowel_team"),
        ("ie", "vowel team (as in friend/pie)", "vowel_team"),
        ("ei", "vowel team (as in receive/eight)", "vowel_team"),
        ("ew", "long u sound (as in new)", "vowel_team"),
        ("ue", "long u sound (as in blue)", "vowel_team"),
        ("ui", "vowel team (as in fruit)", "vowel_team"),
        ("ar", "bossy-r (as in car)", "r_controlled"),
        ("er", "bossy-r (as in her)", "r_controlled"),
        ("ir", "bossy-r (as in bird)", "r_controlled"),
        ("or", "bossy-r (as in fork)", "r_controlled"),
        ("ur", "bossy-r (as in turtle)", "r_controlled"),
    ];

    let doubles = [
        "bb", "dd", "ff", "gg", "ll", "mm", "nn", "pp", "rr", "ss", "tt", "zz",
    ];

    while i < bytes.len() {
        let rest = &lower[i..];

        // Check silent trailing 'e' after a single consonant + preceding vowel.
        if rest == "e" && i >= 2 {
            let prev = lower.as_bytes()[i - 1] as char;
            let prev2 = lower.as_bytes()[i - 2] as char;
            if !is_vowel(prev) && is_strict_vowel(prev2) {
                chunks.push(PhonemeChunk {
                    letters: "e".to_string(),
                    clue: "silent magic e (makes the vowel say its name)".to_string(),
                    kind: "silent".to_string(),
                });
                break;
            }
        }

        if let Some(&(pat, clue, kind)) = multi_patterns.iter().find(|&&(p, _, _)| rest.starts_with(p))
        {
            chunks.push(PhonemeChunk {
                letters: pat.to_string(),
                clue: clue.to_string(),
                kind: kind.to_string(),
            });
            i += pat.len();
            continue;
        }

        if rest.len() >= 2 && doubles.contains(&&rest[..2]) {
            let pat = &rest[..2];
            chunks.push(PhonemeChunk {
                letters: pat.to_string(),
                clue: format!("double letter ({pat})"),
                kind: "double".to_string(),
            });
            i += 2;
            continue;
        }

        let ch = rest.chars().next().unwrap();
        let ch_len = ch.len_utf8();
        let letter_str = ch.to_string();
        let (clue, kind) = describe_grapheme(&letter_str);
        chunks.push(PhonemeChunk {
            letters: letter_str,
            clue: clue.to_string(),
            kind: kind.to_string(),
        });
        i += ch_len;
    }

    chunks
}

fn describe_grapheme(g: &str) -> (&'static str, &'static str) {
    if g.len() == 1 {
        let ch = g.chars().next().unwrap_or(' ');
        if is_strict_vowel(ch) {
            return ("vowel sound", "vowel");
        }
        if ch == 'y' {
            return ("consonant or vowel y", "vowel");
        }
        if ch.is_ascii_alphabetic() {
            return ("consonant sound", "consonant");
        }
        return ("separator", "other");
    }
    ("phonics chunk", "chunk")
}

/// Generates a progressive hint (level 1 to 4) for a target word.
pub fn build_hint(word: &str, level: u8, custom_phonemes: Option<&[String]>) -> HintPayload {
    let clamped_level = level.clamp(1, 4);
    let syllables = split_syllables(word);
    let syllable_count = syllables.len().max(1);
    let all_phonemes = chunk_phonemes(word, custom_phonemes);
    let chars: Vec<char> = word.chars().collect();

    let masked = match clamped_level {
        1 => {
            // Syllable-grouped blanks: e.g. "_ _ _ · _ _ _"
            syllables
                .iter()
                .map(|syl| {
                    syl.chars()
                        .map(|c| if c.is_alphabetic() { "_" } else { " " })
                        .collect::<Vec<_>>()
                        .join(" ")
                })
                .collect::<Vec<_>>()
                .join("  ·  ")
        }
        2 => {
            // Reveal first and last letter.
            chars
                .iter()
                .enumerate()
                .map(|(idx, &c)| {
                    if !c.is_alphabetic() || idx == 0 || idx + 1 == chars.len() {
                        c.to_string()
                    } else {
                        "_".to_string()
                    }
                })
                .collect::<Vec<_>>()
                .join(" ")
        }
        3 => {
            // Reveal first, last, and vowels (keeps tricky consonants masked or vice-versa).
            chars
                .iter()
                .enumerate()
                .map(|(idx, &c)| {
                    if !c.is_alphabetic()
                        || idx == 0
                        || idx + 1 == chars.len()
                        || is_strict_vowel(c)
                    {
                        c.to_string()
                    } else {
                        "_".to_string()
                    }
                })
                .collect::<Vec<_>>()
                .join(" ")
        }
        _ => {
            // Level 4: full study flash spaced out by syllable.
            syllables
                .iter()
                .map(|syl| {
                    syl.chars()
                        .map(|c| c.to_string())
                        .collect::<Vec<_>>()
                        .join(" ")
                })
                .collect::<Vec<_>>()
                .join("  ·  ")
        }
    };

    let visible_phonemes = match clamped_level {
        1 => Vec::new(),
        2 => all_phonemes
            .iter()
            .filter(|p| p.kind != "consonant" && p.kind != "vowel")
            .take(2)
            .cloned()
            .collect(),
        _ => all_phonemes.clone(),
    };

    let clue_text = match clamped_level {
        1 => format!(
            "{} letters · {} {}",
            chars.iter().filter(|c| c.is_alphabetic()).count(),
            syllable_count,
            if syllable_count == 1 {
                "syllable"
            } else {
                "syllables"
            }
        ),
        2 => {
            let first = chars.first().copied().unwrap_or('?');
            let last = chars.last().copied().unwrap_or('?');
            format!("Starts with '{first}' and ends with '{last}'")
        }
        3 => {
            let special: Vec<String> = all_phonemes
                .iter()
                .filter(|p| !matches!(p.kind.as_str(), "consonant" | "vowel" | "other"))
                .map(|p| format!("'{}' ({})", p.letters, p.clue))
                .collect();
            if special.is_empty() {
                format!("Sound out the syllables: {}", syllables.join(" · "))
            } else {
                format!("Watch for: {}", special.join(", "))
            }
        }
        _ => format!("Study the spelling: {}", syllables.join(" · ")),
    };

    HintPayload {
        level: clamped_level,
        max_level: 4,
        syllable_count,
        syllables: if clamped_level >= 3 {
            syllables
        } else {
            Vec::new()
        },
        masked,
        phonemes: visible_phonemes,
        clue_text,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_common_english_syllables() {
        assert_eq!(split_syllables("cat"), vec!["cat"]);
        assert_eq!(split_syllables("cake"), vec!["cake"]);
        assert_eq!(split_syllables("apple"), vec!["ap", "ple"]);
        assert_eq!(split_syllables("happy"), vec!["hap", "py"]);
        assert!(split_syllables("together").len() >= 3);
    }

    #[test]
    fn detects_phonics_chunks() {
        let chunks = chunk_phonemes("light", None);
        assert!(chunks.iter().any(|c| c.letters == "igh" && c.kind == "vowel_team"));

        let chunks2 = chunk_phonemes("station", None);
        assert!(chunks2.iter().any(|c| c.letters == "tion" && c.kind == "suffix"));

        let chunks3 = chunk_phonemes("cake", None);
        assert!(chunks3.iter().any(|c| c.letters == "e" && c.kind == "silent"));

        let chunks4 = chunk_phonemes("apple", None);
        assert!(chunks4.iter().any(|c| c.letters == "pp" && c.kind == "double"));
    }

    #[test]
    fn progressive_hints_reveal_gradually() {
        let h1 = build_hint("friend", 1, None);
        assert!(!h1.masked.contains('f'));
        assert!(h1.phonemes.is_empty());

        let h2 = build_hint("friend", 2, None);
        assert!(h2.masked.starts_with('f'));
        assert!(h2.masked.ends_with('d'));

        let h3 = build_hint("friend", 3, None);
        assert!(h3.phonemes.iter().any(|p| p.letters == "ie"));

        let h4 = build_hint("friend", 4, None);
        assert_eq!(h4.masked.replace(' ', ""), "friend");
    }
}
