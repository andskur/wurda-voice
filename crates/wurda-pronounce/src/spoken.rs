//! Section A spoken-form derivation from Wiktionary IPA entries.
//!
//! Keeps Wiktionary's original display text unchanged while producing a single
//! consistent spoken form per language for speech synthesis.
//!
//! Why these IPA-to-IPA allophone rules live in Rust instead of the spelling
//! rule TOML files: the language TOML files map orthography (via
//! `wurda-alphabet`) to IPA, whereas `spoken_from_wiktionary` takes an already
//! transcribed Wiktionary broad IPA string and fills in phonetic allophones
//! for speech synthesis. Every transformation cites registered sources from
//! `data/sources.toml`.

use unicode_normalization::UnicodeNormalization;

use crate::error::PronounceError;
use crate::pronouncer::{
    PronounceOptions, PronounceStage, PronounceTraceStep, Pronouncer, PronunciationLabel,
    SpokenOrigin, SpokenPronunciation, WordPronunciation,
};
use wurda_alphabet::Span;

pub(crate) fn derive_spoken(
    pronouncer: &Pronouncer,
    language: &str,
    word: &str,
    primary_ipa: &str,
    variants: &[&str],
    options: &PronounceOptions,
) -> Result<SpokenPronunciation, PronounceError> {
    let full_span = Span::new(0, word.len());

    // Old Norse settled convention: always use the c. 1200 rules (v, no nasal vowels, syllabic r).
    if language == "non" {
        let res = pronouncer.pronounce_word_with_options("non", word, options)?;
        return match res {
            WordPronunciation::Pronounced(pw) => {
                let mut trace = pw.trace;
                trace.push(PronounceTraceStep {
                    stage: PronounceStage::Sound,
                    rule: "non.spoken.settled-convention".to_owned(),
                    note:
                        "spoken form uses Old Norse c. 1200 rules (v, no nasal vowels, syllabic r)"
                            .to_owned(),
                    before: strip_delims(primary_ipa).to_owned(),
                    after: pw.ipa.clone(),
                    span: full_span,
                    sources: vec!["gordon-1957".to_owned(), "noreen-1923".to_owned()],
                });
                Ok(SpokenPronunciation {
                    input: word.to_owned(),
                    language: language.to_owned(),
                    ipa: Some(pw.ipa),
                    label: PronunciationLabel::Reconstructed,
                    origin: SpokenOrigin::RulesSettledConvention,
                    trace,
                })
            }
            WordPronunciation::Undecided(uw) => Ok(SpokenPronunciation {
                input: word.to_owned(),
                language: language.to_owned(),
                ipa: None,
                label: PronunciationLabel::Reconstructed,
                origin: SpokenOrigin::RulesSettledConvention,
                trace: uw.trace,
            }),
        };
    }

    // Prefer Wiktionary's own bracketed phonetic variant `[...]` when present.
    if let Some(bracketed) = variants
        .iter()
        .find(|v| {
            let t = v.trim();
            t.starts_with('[') && t.ends_with(']')
        })
        .copied()
    {
        let mut cleaned = sanitize_spoken_ipa(strip_delims(bracketed));
        let mut sources = vec![format!("wiktionary-{language}")];
        if language == "gem-pro" {
            cleaned = normalize_gem_pro_spoken(&cleaned);
            sources.push("ringe-2017".to_owned());
            sources.push("kroonen-2013".to_owned());
        }
        let trace = vec![PronounceTraceStep {
            stage: PronounceStage::Sound,
            rule: format!("{language}.spoken.wiktionary-phonetic"),
            note: "spoken form taken from Wiktionary bracketed phonetic variant".to_owned(),
            before: primary_ipa.to_owned(),
            after: cleaned.clone(),
            span: full_span,
            sources,
        }];
        return Ok(SpokenPronunciation {
            input: word.to_owned(),
            language: language.to_owned(),
            ipa: Some(cleaned),
            label: PronunciationLabel::Reconstructed,
            origin: SpokenOrigin::WiktionaryPhonetic,
            trace,
        });
    }

    // Otherwise apply the language's allophone pass to Wiktionary's broad IPA, keeping its stress.
    let base = sanitize_spoken_ipa(strip_delims(primary_ipa));
    let converted = sanitize_spoken_ipa(&apply_allophones(language, &base));
    let mut sources = vec![format!("wiktionary-{language}")];
    let note = match language {
        "gem-pro" => {
            sources.push("ringe-2017".to_owned());
            sources.push("kroonen-2013".to_owned());
            "spoken form normalized to settled Proto-Germanic choices (ɸ, x, ɑ) and stripped of non-sound marks"
        }
        "ang" => {
            sources.push("campbell-1959".to_owned());
            sources.push("hogg-1992".to_owned());
            "spoken form derived by applying Old English allophone rules to Wiktionary broad IPA"
        }
        "got" => {
            sources.push("braune-heidermanns-2004".to_owned());
            sources.push("wright-1910".to_owned());
            "spoken form derived by applying Gothic allophone rules to Wiktionary broad IPA"
        }
        "ofs" => {
            sources.push("bremmer-2009".to_owned());
            "spoken form derived by applying Old Frisian allophone rules to Wiktionary broad IPA"
        }
        _ => "spoken form derived by applying allophone rules to Wiktionary broad IPA",
    };
    let trace = vec![PronounceTraceStep {
        stage: PronounceStage::Sound,
        rule: format!("{language}.spoken.wiktionary-allophones"),
        note: note.to_owned(),
        before: primary_ipa.to_owned(),
        after: converted.clone(),
        span: full_span,
        sources,
    }];
    Ok(SpokenPronunciation {
        input: word.to_owned(),
        language: language.to_owned(),
        ipa: Some(converted),
        label: PronunciationLabel::Reconstructed,
        origin: SpokenOrigin::WiktionaryAllophones,
        trace,
    })
}

/// Remove non-sound marks (brackets, slashes, hyphens, digits) from a spoken IPA string.
fn sanitize_spoken_ipa(s: &str) -> String {
    let stripped: String = s
        .nfc()
        .filter(|c| !matches!(c, '(' | ')' | '[' | ']' | '/' | '-') && !c.is_ascii_digit())
        .collect();
    let mut out = String::with_capacity(stripped.len());
    let mut prev_dot = false;
    for ch in stripped.trim().chars() {
        if ch == '.' {
            if !prev_dot && !out.is_empty() {
                out.push('.');
            }
            prev_dot = true;
        } else {
            out.push(ch);
            prev_dot = false;
        }
    }
    while out.ends_with('.') {
        out.pop();
    }
    out.trim().to_owned()
}

/// Normalize mixed Wiktionary Proto-Germanic symbols to settled choices (ɑ, ɸ, x).
fn normalize_gem_pro_spoken(s: &str) -> String {
    s.nfc()
        .map(|c| match c {
            'a' => 'ɑ',
            'f' => 'ɸ',
            'h' => 'x',
            other => other,
        })
        .collect()
}

fn strip_delims(s: &str) -> &str {
    let t = s.trim();
    t.strip_prefix('/')
        .and_then(|x| x.strip_suffix('/'))
        .or_else(|| t.strip_prefix('[').and_then(|x| x.strip_suffix(']')))
        .unwrap_or(t)
}

fn is_vowel_base(ch: char) -> bool {
    matches!(
        ch,
        'a' | 'ɑ'
            | 'æ'
            | 'e'
            | 'ɛ'
            | 'ə'
            | 'i'
            | 'ɪ'
            | 'o'
            | 'ɔ'
            | 'ɒ'
            | 'u'
            | 'ʊ'
            | 'y'
            | 'ø'
            | 'œ'
    )
}

fn is_front_vowel_base(ch: char) -> bool {
    matches!(ch, 'e' | 'ɛ' | 'i' | 'ɪ' | 'æ' | 'y' | 'ø' | 'œ')
}

fn is_voiced_consonant(ch: char) -> bool {
    matches!(
        ch,
        'b' | 'β'
            | 'd'
            | 'ð'
            | 'ɡ'
            | 'g'
            | 'ɣ'
            | 'l'
            | 'ɫ'
            | 'm'
            | 'n'
            | 'ŋ'
            | 'r'
            | 'ɾ'
            | 'v'
            | 'w'
            | 'j'
            | 'z'
    )
}

fn is_voiced_ipa(ch: char) -> bool {
    is_vowel_base(ch) || is_voiced_consonant(ch)
}

fn is_stress_or_boundary(ch: char) -> bool {
    matches!(ch, 'ˈ' | 'ˌ' | '.' | ' ')
}

fn is_length_or_combining(ch: char) -> bool {
    matches!(ch, 'ː' | '̯' | '͜' | '͡' | '̃' | '̩' | 'ʲ' | 'ʷ' | 'ʰ')
        || matches!(ch as u32, 0x0300..=0x036F)
}

fn prev_base(chars: &[char], idx: usize, stop_at_stress: bool) -> Option<char> {
    let mut i = idx;
    while i > 0 {
        i -= 1;
        let c = chars[i];
        if is_length_or_combining(c) || c == '.' {
            continue;
        }
        if stop_at_stress && matches!(c, 'ˈ' | 'ˌ' | ' ') {
            return None;
        }
        if !matches!(c, 'ˈ' | 'ˌ') {
            return Some(c);
        }
    }
    None
}

fn next_base(chars: &[char], idx: usize) -> Option<char> {
    let mut i = idx + 1;
    while i < chars.len() {
        let c = chars[i];
        if is_length_or_combining(c) || c == '.' {
            i += 1;
            continue;
        }
        if matches!(c, 'ˈ' | 'ˌ' | ' ') {
            return None;
        }
        return Some(c);
    }
    None
}

fn apply_allophones(language: &str, ipa: &str) -> String {
    let norm: String = ipa.nfc().collect();
    if language == "gem-pro" {
        return normalize_gem_pro_spoken(&norm);
    }

    let chars: Vec<char> = norm.chars().collect();
    let mut out = String::with_capacity(norm.len() + 4);
    let mut i = 0usize;

    while i < chars.len() {
        let c = chars[i];

        match language {
            "ang" => {
                // Medial j.j -> d.d͡ʒ, final jj -> d͡ʒ
                if c == 'j' && i + 2 < chars.len() && chars[i + 1] == '.' && chars[i + 2] == 'j' {
                    out.push_str("d.d͡ʒ");
                    i += 3;
                    continue;
                }
                if c == 'j' && i + 1 < chars.len() && chars[i + 1] == 'j' {
                    out.push_str("d͡ʒ");
                    i += 2;
                    continue;
                }
                let prev_stress = prev_base(&chars, i, true);
                let prev_any = prev_base(&chars, i, false);
                let next = next_base(&chars, i);
                let is_long = i + 1 < chars.len() && chars[i + 1] == 'ː';

                if c == 'x' {
                    if (prev_stress.is_none() || (i > 0 && is_stress_or_boundary(chars[i - 1])))
                        && next.is_some_and(is_vowel_base)
                    {
                        out.push('h');
                        i += 1;
                        continue;
                    }
                    if !is_long && prev_stress.is_some_and(is_front_vowel_base) {
                        out.push('ç');
                        i += 1;
                        continue;
                    }
                } else if !is_long && c == 'f' {
                    if prev_stress.is_some_and(is_voiced_ipa) && next.is_some_and(is_voiced_ipa) {
                        out.push('v');
                        i += 1;
                        continue;
                    }
                } else if !is_long && c == 's' {
                    if prev_stress.is_some_and(is_voiced_ipa) && next.is_some_and(is_voiced_ipa) {
                        out.push('z');
                        i += 1;
                        continue;
                    }
                } else if !is_long && c == 'θ' {
                    if prev_stress.is_some_and(is_voiced_ipa) && next.is_some_and(is_voiced_ipa) {
                        out.push('ð');
                        i += 1;
                        continue;
                    }
                } else if !is_long && (c == 'ɡ' || c == 'g') {
                    // Keep geminate ɡ.ɡ / ɡɡ as a stop (e.g. docga /ˈdoɡ.ɡɑ/).
                    // Stop at stress marks so prefix-boundary g (e.g. āgān /ɑːˈɡɑːn/) stays a stop.
                    let is_geminate =
                        matches!(prev_any, Some('ɡ' | 'g')) || matches!(next, Some('ɡ' | 'g'));
                    if !is_geminate
                        && prev_stress.is_some_and(is_vowel_base)
                        && next.is_some_and(is_voiced_ipa)
                    {
                        out.push('ɣ');
                        i += 1;
                        continue;
                    }
                } else if c == 'n' && matches!(next, Some('k' | 'ɡ' | 'g')) {
                    out.push('ŋ');
                    i += 1;
                    continue;
                }
            }
            "got" => {
                let prev = prev_base(&chars, i, true);
                let next = next_base(&chars, i);
                let is_long = i + 1 < chars.len() && chars[i + 1] == 'ː';
                if !is_long && prev.is_some_and(is_vowel_base) && next.is_some_and(is_vowel_base) {
                    if c == 'b' {
                        out.push('β');
                        i += 1;
                        continue;
                    }
                    if c == 'd' {
                        out.push('ð');
                        i += 1;
                        continue;
                    }
                    if c == 'ɡ' || c == 'g' {
                        out.push('ɣ');
                        i += 1;
                        continue;
                    }
                }
                if c == 'n' && matches!(next, Some('k')) {
                    out.push('ŋ');
                    i += 1;
                    continue;
                }
            }
            "ofs" => {
                let prev = prev_base(&chars, i, true);
                let next = next_base(&chars, i);
                let is_long = i + 1 < chars.len() && chars[i + 1] == 'ː';
                if !is_long
                    && c == 'f'
                    && prev.is_some_and(is_voiced_ipa)
                    && next.is_some_and(is_voiced_ipa)
                {
                    out.push('v');
                    i += 1;
                    continue;
                }
                if !is_long && prev.is_some_and(is_vowel_base) && next.is_some_and(is_vowel_base) {
                    if c == 'θ' {
                        out.push('ð');
                        i += 1;
                        continue;
                    }
                    if c == 'ɡ' || c == 'g' {
                        out.push('ɣ');
                        i += 1;
                        continue;
                    }
                }
                if c == 'n' && matches!(next, Some('k' | 'ɡ' | 'g')) {
                    out.push('ŋ');
                    i += 1;
                    continue;
                }
            }
            _ => {}
        }

        out.push(c);
        i += 1;
    }

    out
}
