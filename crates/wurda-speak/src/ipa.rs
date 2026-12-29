//! Explicit IPA-to-Kokoro token mapping.
//!
//! Never drops an unknown symbol silently: every character in the input must
//! either be mapped explicitly or return `SpeakError::UnsupportedSymbol`.

use std::collections::BTreeMap;

use unicode_normalization::UnicodeNormalization;

use crate::error::SpeakError;

/// Token vocabulary loaded from `kokoro_tokens.txt`.
#[derive(Debug, Clone)]
pub struct TokenInventory {
    map: BTreeMap<char, i64>,
}

impl TokenInventory {
    /// Parse `kokoro_tokens.txt` (each line is `<symbol> <integer_id>`).
    pub fn from_text(text: &str) -> Result<Self, SpeakError> {
        let mut map = BTreeMap::new();
        for (line_no, line) in text.lines().enumerate() {
            if line.is_empty() {
                continue;
            }
            let (sym_str, id_str) = line.rsplit_once(' ').ok_or_else(|| {
                SpeakError::InvalidPack(format!(
                    "malformed token line {} in kokoro_tokens.txt",
                    line_no + 1
                ))
            })?;
            let id = id_str.parse::<i64>().map_err(|e| {
                SpeakError::InvalidPack(format!(
                    "invalid token id on line {} in kokoro_tokens.txt: {e}",
                    line_no + 1
                ))
            })?;
            let ch = if sym_str.is_empty() {
                ' '
            } else {
                let mut chars = sym_str.chars();
                let first = chars.next().ok_or_else(|| {
                    SpeakError::InvalidPack(format!("empty symbol on line {}", line_no + 1))
                })?;
                if chars.next().is_some() {
                    return Err(SpeakError::InvalidPack(format!(
                        "multi-char token symbol {:?} on line {}",
                        sym_str,
                        line_no + 1
                    )));
                }
                first
            };
            map.insert(ch, id);
        }
        if map.is_empty() {
            return Err(SpeakError::InvalidPack(
                "kokoro_tokens.txt contains no tokens".to_owned(),
            ));
        }
        Ok(Self { map })
    }

    /// Look up the Kokoro integer ID for a single mapped character.
    pub fn id(&self, ch: char) -> Option<i64> {
        self.map.get(&ch).copied()
    }

    /// Number of loaded token entries.
    pub fn len(&self) -> usize {
        self.map.len()
    }

    /// Returns `true` if no tokens are loaded.
    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }

    /// Map an IPA string to Kokoro token IDs using `r_symbol` (`'r'` or `'ɾ'`) for `'r'`.
    ///
    /// If `strip_word_dots` is `true`, syllable-boundary `.` between letters is removed
    /// while sentence-ending `.` (before whitespace or end-of-string) is preserved.
    pub fn encode(
        &self,
        ipa: &str,
        r_symbol: char,
        strip_word_dots: bool,
    ) -> Result<(Vec<i64>, String), SpeakError> {
        let normalized = normalize_ipa_for_kokoro(ipa, r_symbol, strip_word_dots);
        let mut ids = Vec::with_capacity(normalized.len());
        for (byte_idx, ch) in normalized.char_indices() {
            let Some(id) = self.id(ch) else {
                return Err(SpeakError::UnsupportedSymbol {
                    symbol: ch.to_string(),
                    index: byte_idx,
                });
            };
            ids.push(id);
        }
        if ids.is_empty() {
            return Err(SpeakError::EmptyInput);
        }
        Ok((ids, normalized))
    }
}

fn is_ipa_vowel(ch: char) -> bool {
    let base = ch.nfd().next().unwrap_or(ch);
    matches!(
        base,
        'a' | 'ɑ'
            | 'æ'
            | 'ɐ'
            | 'e'
            | 'ɛ'
            | 'ɜ'
            | 'ə'
            | 'i'
            | 'ɪ'
            | 'ɨ'
            | 'o'
            | 'ɔ'
            | 'ɒ'
            | 'u'
            | 'ʊ'
            | 'ʌ'
            | 'y'
            | 'ʏ'
            | 'ø'
            | 'œ'
    )
}

/// Move each stress mark (`ˈ`, `ˌ`) from syllable start to immediately before
/// the first vowel of its syllable, matching the approved Kokoro recipe
/// (e.g. `ˈwul.ɸɑz` -> `wˈul.ɸɑz`, `ɡaˈwɔrki` -> `ɡawˈɔrki`).
/// Stress marks that are already before a vowel are left untouched.
pub fn relocate_stress_before_vowel(ipa: &str) -> String {
    let chars: Vec<char> = ipa.nfc().collect();
    let mut out = String::with_capacity(ipa.len());
    let mut i = 0usize;
    while i < chars.len() {
        let c = chars[i];
        if c == 'ˈ' || c == 'ˌ' {
            let mut j = i + 1;
            while j < chars.len()
                && !is_ipa_vowel(chars[j])
                && !matches!(
                    chars[j],
                    ' ' | '.' | ',' | '!' | '?' | ';' | ':' | 'ˈ' | 'ˌ'
                )
            {
                j += 1;
            }
            if j < chars.len() && is_ipa_vowel(chars[j]) {
                for &onset in &chars[(i + 1)..j] {
                    out.push(onset);
                }
                out.push(c);
                out.push(chars[j]);
                i = j + 1;
                continue;
            }
        }
        out.push(c);
        i += 1;
    }
    out
}

/// Ensure a standalone word has a primary stress mark `ˈ` before its first vowel.
/// Only intended for isolated single words (not multi-word lines).
pub fn ensure_primary_stress(ipa: &str) -> String {
    if ipa.contains('ˈ') {
        return ipa.to_owned();
    }
    let chars: Vec<char> = ipa.nfc().collect();
    let mut out = String::with_capacity(ipa.len() + 2);
    let mut inserted = false;
    for ch in chars {
        if !inserted && is_ipa_vowel(ch) {
            out.push('ˈ');
            inserted = true;
        }
        out.push(ch);
    }
    out
}

/// Normalize IPA into Kokoro's token alphabet using an explicit, audited table.
///
/// Moves stress marks before the vowel of their syllable (matching Kokoro's
/// training and trial convention). Unknown characters are preserved untouched
/// so `TokenInventory::encode` returns `SpeakError::UnsupportedSymbol` instead
/// of dropping them silently.
pub fn normalize_ipa_for_kokoro(ipa: &str, r_symbol: char, strip_word_dots: bool) -> String {
    let stress_placed = relocate_stress_before_vowel(ipa);
    let nfc: String = stress_placed.nfc().collect();
    let mut pre = String::with_capacity(nfc.len());
    let chars: Vec<char> = nfc.chars().collect();
    let mut i = 0usize;

    while i < chars.len() {
        let c = chars[i];
        let next = chars.get(i + 1).copied();
        let next2 = chars.get(i + 2).copied();

        // Explicit multi-char affricates and syllabic/voiceless sonorants.
        if c == 't' && matches!(next, Some('͡' | '͜')) && next2 == Some('ʃ') {
            pre.push('ʧ');
            i += 3;
            continue;
        }
        if c == 't' && next == Some('ʃ') {
            pre.push('ʧ');
            i += 2;
            continue;
        }
        if c == 'd' && matches!(next, Some('͡' | '͜')) && next2 == Some('ʒ') {
            pre.push('ʤ');
            i += 3;
            continue;
        }
        if c == 'd' && next == Some('ʒ') {
            pre.push('ʤ');
            i += 2;
            continue;
        }
        if c == 't' && matches!(next, Some('͡' | '͜')) && next2 == Some('s') {
            pre.push('ʦ');
            i += 3;
            continue;
        }
        if c == 't' && next == Some('s') {
            pre.push('ʦ');
            i += 2;
            continue;
        }
        if c == 'd' && matches!(next, Some('͡' | '͜')) && next2 == Some('z') {
            pre.push('ʣ');
            i += 3;
            continue;
        }
        if c == 'd' && next == Some('z') {
            pre.push('ʣ');
            i += 2;
            continue;
        }
        if c == 'r' && next == Some('\u{0329}') {
            pre.push('ə');
            pre.push(r_symbol);
            i += 2;
            continue;
        }
        if c == 'l' && next == Some('\u{0329}') {
            pre.push('ə');
            pre.push('l');
            i += 2;
            continue;
        }
        if c == 'n' && next == Some('\u{0329}') {
            pre.push('ə');
            pre.push('n');
            i += 2;
            continue;
        }
        if c == 'm' && next == Some('\u{0329}') {
            pre.push('ə');
            pre.push('m');
            i += 2;
            continue;
        }
        if c == 'r' && next == Some('\u{0325}') {
            pre.push('h');
            pre.push(r_symbol);
            i += 2;
            continue;
        }
        if c == 'l' && next == Some('\u{0325}') {
            pre.push('h');
            pre.push('l');
            i += 2;
            continue;
        }
        if c == 'n' && next == Some('\u{0325}') {
            pre.push('h');
            pre.push('n');
            i += 2;
            continue;
        }
        // Syllable dot between letters vs sentence period.
        if c == '.' && strip_word_dots {
            let prev_is_space = pre.chars().next_back().is_none_or(char::is_whitespace);
            let next_is_boundary = next.is_none_or(|nc| nc.is_whitespace());
            if !prev_is_space && !next_is_boundary {
                i += 1;
                continue;
            }
        }
        // Known diacritic modifiers without standalone Kokoro tokens.
        if matches!(
            c,
            '͡' | '͜'
                | '̯'
                | 'ˠ'
                | 'ˑ'
                | '\u{0320}'
                | '\u{0304}'
                | '\u{030a}'
                | '\u{031d}'
                | '\u{031e}'
        ) {
            i += 1;
            continue;
        }
        // Explicit single-character substitutions.
        match c {
            'ʍ' => {
                pre.push('h');
                pre.push('w');
            }
            'ɫ' => pre.push('l'),
            'ʷ' => pre.push('w'),
            'g' => pre.push('ɡ'),
            'χ' => pre.push('x'),
            ':' => pre.push('ː'),
            'r' => pre.push(r_symbol),
            'ç' => pre.push('ç'),
            other => {
                // Decompose precomposed nasal vowels (e.g. ɑ̃) while keeping ç intact.
                for d in other.to_string().nfd() {
                    pre.push(d);
                }
            }
        }
        i += 1;
    }

    // Re-compose c + combining cedilla back to Kokoro token 'ç' (id 78).
    let raw: Vec<char> = pre.chars().collect();
    let mut out = String::with_capacity(pre.len());
    let mut j = 0usize;
    while j < raw.len() {
        if raw[j] == 'c' && raw.get(j + 1) == Some(&'\u{0327}') {
            out.push('ç');
            j += 2;
        } else if matches!(
            raw[j],
            '\u{0320}' | '\u{0304}' | '\u{030a}' | '\u{031d}' | '\u{031e}'
        ) {
            j += 1;
        } else {
            out.push(raw[j]);
            j += 1;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIN_TOKENS: &str = "\
. 4
  16
̃ 17
ʣ 18
ʦ 20
a 43
e 47
h 50
i 51
l 54
m 55
n 56
r 60
s 61
u 63
w 65
x 66
y 67
æ 72
ç 78
ð 81
ʤ 82
ə 83
ɛ 86
ɡ 92
ŋ 112
ɔ 76
ø 116
ɾ 125
ʧ 133
ɑ 69
β 75
ɣ 139
ɸ 118
ˈ 156
ː 158
";

    #[test]
    fn maps_affricates_syllabic_voiceless_and_keeps_cedilla() {
        let inv = TokenInventory::from_text(MIN_TOKENS).expect("parse tokens");
        let (ids, norm) = inv.encode("t͡ʃɑ̃.r̩.r̥.ç.ʍ", 'r', true).unwrap();
        assert!(!ids.is_empty());
        assert_eq!(norm, "ʧɑ\u{0303}ərhrçhw");
        let (_, norm_tap) = inv.encode("r̩.r", 'ɾ', true).unwrap();
        assert_eq!(norm_tap, "əɾɾ");
    }

    #[test]
    fn rejects_unknown_symbol_instead_of_dropping() {
        let inv = TokenInventory::from_text(MIN_TOKENS).expect("parse tokens");
        let err = inv.encode("w★a", 'r', true).unwrap_err();
        match err {
            SpeakError::UnsupportedSymbol { symbol, index } => {
                assert_eq!(symbol, "★");
                assert_eq!(index, 1);
            }
            other => panic!("expected UnsupportedSymbol, got {other:?}"),
        }
    }

    #[test]
    fn strips_word_dots_but_keeps_sentence_period() {
        let inv = TokenInventory::from_text(MIN_TOKENS).expect("parse tokens");
        let (_, norm) = inv.encode("wˈa.lɑ. wˈa.", 'r', true).unwrap();
        assert_eq!(norm, "wˈalɑ. wˈa.");
    }

    #[test]
    fn relocates_stress_marks_before_vowel() {
        assert_eq!(relocate_stress_before_vowel("ˈwul.ɸɑz"), "wˈul.ɸɑz");
        assert_eq!(relocate_stress_before_vowel("ˈstɑi̯.nɑz"), "stˈɑi̯.nɑz");
        assert_eq!(relocate_stress_before_vowel("ˈfrɛːndr̩"), "frˈɛːndr̩");
        assert_eq!(
            relocate_stress_before_vowel("ˈnorθ.jeˌmæː.re"),
            "nˈorθ.jemˌæː.re"
        );
        assert_eq!(relocate_stress_before_vowel("ɡaˈwɔrki"), "ɡawˈɔrki");
        assert_eq!(relocate_stress_before_vowel("wˈulɸɑz"), "wˈulɸɑz");
        assert_eq!(relocate_stress_before_vowel("ˈulvr̩"), "ˈulvr̩");
        assert_eq!(ensure_primary_stress("wulfs"), "wˈulfs");
        assert_eq!(ensure_primary_stress("dyːr"), "dˈyːr");
        assert_eq!(ensure_primary_stress("θuː"), "θˈuː");
        assert_eq!(ensure_primary_stress("ˈulvr̩"), "ˈulvr̩");
        // Precomposed nasal vowels and additional IPA vowel nuclei.
        assert_eq!(relocate_stress_before_vowel("ˈstɛ̃ĩnː"), "stˈɛ̃ĩnː");
        assert_eq!(ensure_primary_stress("sĩn"), "sˈĩn");
        assert_eq!(ensure_primary_stress("hẽ"), "hˈẽ");
        assert_eq!(ensure_primary_stress("rũ"), "rˈũ");
        assert_eq!(ensure_primary_stress("kɐ"), "kˈɐ");
        assert_eq!(ensure_primary_stress("kʌ"), "kˈʌ");
        assert_eq!(ensure_primary_stress("kʏ"), "kˈʏ");
        assert_eq!(ensure_primary_stress("kɨ"), "kˈɨ");
        assert_eq!(ensure_primary_stress("kɜ"), "kˈɜ");
    }

    #[test]
    fn maps_all_five_language_consonants_and_dz() {
        let inv = TokenInventory::from_text(MIN_TOKENS).expect("parse tokens");
        let (ids, norm) = inv.encode("ɸβðɣyøæɛɔŋdzts", 'r', true).unwrap();
        assert!(!ids.is_empty());
        assert_eq!(norm, "ɸβðɣyøæɛɔŋʣʦ");
    }
}
