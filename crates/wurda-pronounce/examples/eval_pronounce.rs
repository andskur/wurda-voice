//! Deterministic dev and held-out evaluation harness for `wurda-pronounce`.
//!
//! Splits Wiktionary IPA entries into 80% dev and 20% held-out using
//! `SHA-256(entry.id)[0] % 5 == 0`. Reports segment-exact (no stress/dots),
//! broad, and coarse accuracy, sound accuracy, stress agreement (overall and
//! for prefix verbs/nominals, marked `n/a` when Wiktionary lacks syllable dots),
//! spoken-form agreement against Wiktionary's bracketed `[...]` variant, and
//! pinned SHA-256 hashes for every input file.

use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use serde::Deserialize;
use sha2::{Digest, Sha256};
use unicode_normalization::UnicodeNormalization;
use wurda_pronounce::{PronounceOptions, Pronouncer, WordClass, WordPronunciation};

const LANGUAGES: &[&str] = &["gem-pro", "non", "got", "ang", "ofs"];

#[derive(Deserialize)]
struct PronFile {
    entries: Vec<PronEntry>,
}

#[derive(Deserialize)]
struct PronEntry {
    id: String,
    lemma: String,
    ipa: String,
    variants: Vec<PronVariant>,
}

#[derive(Deserialize)]
struct PronVariant {
    ipa: String,
}

#[derive(Deserialize)]
struct HintsFile {
    entries: Vec<HintEntry>,
}

#[derive(Deserialize, Clone)]
struct HintEntry {
    id: String,
    lemma: String,
    pos: String,
    #[serde(default)]
    split: Option<String>,
    #[serde(default)]
    dotted: Option<String>,
    #[serde(default)]
    undotted: bool,
    #[serde(default)]
    twin_macroned: Option<String>,
}

#[derive(Default)]
struct SplitStats {
    total: usize,
    pronounced: usize,
    undecided: usize,
    errors: usize,
    strict_primary: usize,
    strict_any: usize,
    broad_primary: usize,
    broad_any: usize,
    coarse_any: usize,
    stress_total: usize,
    stress_match: usize,
    wikt_has_dot: usize,
    prefix_verb_total: usize,
    prefix_verb_stress_match: usize,
    prefix_nom_total: usize,
    prefix_nom_stress_match: usize,
    bracket_total: usize,
    bracket_broad_match: usize,
    bracket_strict_match: usize,
    allo_bracket_strict_match: usize,
    allo_bracket_broad_match: usize,
    confusions: BTreeMap<(String, String), usize>,
    misses: Vec<(String, String, String)>,
    sound_total: usize,
    sound_match: usize,
}

fn is_held_out(id: &str) -> bool {
    let digest = Sha256::digest(id.as_bytes());
    digest[0] % 5 == 0
}

fn strip_for_strict(s: &str) -> String {
    let s = s.trim();
    let s = s
        .strip_prefix('/')
        .and_then(|x| x.strip_suffix('/'))
        .or_else(|| s.strip_prefix('[').and_then(|x| x.strip_suffix(']')))
        .unwrap_or(s);
    s.nfc()
        .filter(|c| !matches!(c, 'ˈ' | 'ˌ' | '.' | ' '))
        .collect()
}

fn strip_for_broad(s: &str) -> String {
    strip_for_strict(s)
        .chars()
        .filter(|c| !matches!(c, '͡' | '͜' | '(' | ')' | '̯' | 'ˠ' | 'ʲ' | 'ʰ'))
        .map(|c| match c {
            'g' => 'ɡ',
            'ɾ' => 'r',
            ':' => 'ː',
            'ɫ' => 'l',
            other => other,
        })
        .collect()
}

fn strip_for_coarse(s: &str) -> String {
    strip_for_broad(s)
        .nfd()
        .filter(|c| {
            !matches!(
                *c,
                '\u{0303}' | '\u{0329}' | '\u{0325}' | '\u{030a}' | '\u{031d}' | '\u{031e}'
            )
        })
        .map(|c| match c {
            'ɑ' => 'a',
            'ɒ' => 'ɔ',
            'ɛ' => 'e',
            'ɪ' => 'i',
            'ʊ' => 'u',
            'w' => 'v',
            'χ' => 'x',
            other => other,
        })
        .nfc()
        .collect()
}

/// Returns the 0-based index of the primary-stressed syllable in an IPA string.
/// Syllables are separated by `.`, `ˈ`, or `ˌ`; words without `ˈ` default to 0.
fn primary_stress_syllable(ipa: &str) -> usize {
    let s = ipa
        .trim()
        .strip_prefix('/')
        .and_then(|x| x.strip_suffix('/'))
        .or_else(|| {
            ipa.trim()
                .strip_prefix('[')
                .and_then(|x| x.strip_suffix(']'))
        })
        .unwrap_or(ipa.trim());
    let mut syll_idx = 0usize;
    let chars: Vec<char> = s.chars().collect();
    let mut seen_vowel = false;
    for (i, &c) in chars.iter().enumerate() {
        if c == 'ˈ' {
            if seen_vowel {
                return syll_idx + 1;
            }
            return syll_idx;
        }
        if c == '.' {
            if seen_vowel {
                syll_idx += 1;
                seen_vowel = false;
            }
        } else if is_ipa_vowel(c) && (i == 0 || !is_diphthong_pair(chars[i - 1], c)) {
            seen_vowel = true;
        }
    }
    0
}

fn is_ipa_vowel(c: char) -> bool {
    matches!(
        c,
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

fn is_diphthong_pair(prev: char, cur: char) -> bool {
    matches!(prev, '͜' | '͡' | '̯') || (is_ipa_vowel(prev) && matches!(cur, 'i' | 'u' | 'y'))
}

fn ipa_tokens(s: &str) -> Vec<String> {
    let b = strip_for_broad(s);
    let chars: Vec<char> = b.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let mut tok = chars[i].to_string();
        i += 1;
        while i < chars.len()
            && matches!(
                chars[i],
                'ː' | '̃' | '̩' | 'ʷ' | 'ʲ' | 'ʰ' | '\u{0300}'..='\u{036F}'
            )
        {
            tok.push(chars[i]);
            i += 1;
        }
        out.push(tok);
    }
    out
}

fn align_tokens(a: &[String], b: &[String]) -> Vec<(String, String)> {
    let n = a.len();
    let m = b.len();
    let mut dp = vec![vec![0usize; m + 1]; n + 1];
    for (i, row) in dp.iter_mut().enumerate().take(n + 1).skip(1) {
        row[0] = i;
    }
    for (j, cell) in dp[0].iter_mut().enumerate().take(m + 1).skip(1) {
        *cell = j;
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
        if i > 0 && j > 0 && dp[i][j] == dp[i - 1][j - 1] + usize::from(a[i - 1] != b[j - 1]) {
            out.push((a[i - 1].clone(), b[j - 1].clone()));
            i -= 1;
            j -= 1;
        } else if i > 0 && dp[i][j] == dp[i - 1][j] + 1 {
            out.push((a[i - 1].clone(), "∅".to_owned()));
            i -= 1;
        } else {
            out.push(("∅".to_owned(), b[j - 1].clone()));
            j -= 1;
        }
    }
    out.reverse();
    out
}

fn parse_word_class(pos: &str) -> Option<WordClass> {
    match pos {
        "verb" => Some(WordClass::Verb),
        "noun" => Some(WordClass::Noun),
        "adj" => Some(WordClass::Adjective),
        "adv" => Some(WordClass::Adverb),
        _ => None,
    }
}

fn apply_hint(
    lang: &str,
    lemma: &str,
    hint: Option<&HintEntry>,
) -> (String, PronounceOptions, bool) {
    let Some(h) = hint else {
        return (lemma.to_owned(), PronounceOptions::default(), false);
    };
    let opts = PronounceOptions {
        word_class: parse_word_class(&h.pos),
        undotted_orthography: h.undotted,
    };
    let input = if lang == "ang" {
        if let Some(d) = &h.dotted {
            d.clone()
        } else if let Some(sp) = &h.split {
            sp.clone()
        } else {
            lemma.to_owned()
        }
    } else if lang == "ofs" {
        if let Some(tw) = &h.twin_macroned {
            tw.clone()
        } else if let Some(sp) = &h.split {
            sp.clone()
        } else {
            lemma.to_owned()
        }
    } else if let Some(sp) = &h.split {
        sp.clone()
    } else {
        lemma.to_owned()
    };
    let is_prefix_verb = h.pos == "verb" && h.split.is_some();
    (input, opts, is_prefix_verb)
}

fn is_prefix_nominal_hint(lang: &str, lemma: &str, hint: Option<&HintEntry>) -> bool {
    let Some(h) = hint else {
        return false;
    };
    if !matches!(h.pos.as_str(), "noun" | "adj") {
        return false;
    }
    let clean = lemma.trim_start_matches('*').to_lowercase();
    let has_split_prefix = h.split.as_deref().is_some_and(|sp| {
        if let Some((first, _)) = sp.split_once('+') {
            matches!(
                (lang, first),
                (
                    "ang",
                    "un" | "ā" | "be" | "for" | "fore" | "ġe" | "ge" | "on" | "tō"
                ) | (
                    "got",
                    "ga" | "bi"
                        | "fra"
                        | "af"
                        | "us"
                        | "and"
                        | "in"
                        | "ana"
                        | "at"
                        | "dis"
                        | "faur"
                        | "faura"
                        | "uf"
                        | "ufar"
                ) | (
                    "gem-pro",
                    "ga" | "bi" | "fra" | "af" | "uz" | "and" | "in" | "ana" | "furi" | "umbi"
                ) | ("non", "ú" | "ó")
            )
        } else {
            false
        }
    });
    has_split_prefix
        || matches!(lang, "ang") && clean.starts_with("un")
        || matches!(lang, "got") && clean.starts_with("ga")
}

/// Checks whether every IPA symbol maps cleanly to the Kokoro token list
/// passed via `--check-kokoro`. Returns `Err(chars)` for any unmapped symbol.
fn check_kokoro_mappable(ipa: &str, kokoro_tokens: &BTreeSet<String>) -> Result<(), Vec<char>> {
    let s: String = ipa
        .nfc()
        .collect::<String>()
        .replace("t͡ʃ", "ʧ")
        .replace("t͜ʃ", "ʧ")
        .replace("tʃ", "ʧ")
        .replace("d͡ʒ", "ʤ")
        .replace("d͜ʒ", "ʤ")
        .replace("dʒ", "ʤ")
        .replace("t͡s", "ʦ")
        .replace("t͜s", "ʦ")
        .replace("ts", "ʦ")
        .replace("d͡z", "ʣ")
        .replace("d͜z", "ʣ")
        .replace("r̩", "ər")
        .replace("l̩", "əl")
        .replace("n̩", "ən")
        .replace("m̩", "əm")
        .replace("r̥", "hr")
        .replace("l̥", "hl")
        .replace("n̥", "hn")
        .replace("ʍ", "hw")
        .replace("ɫ", "l")
        .replace('g', "ɡ")
        .replace('χ', "x")
        .replace(':', "ː")
        .replace('ˑ', "")
        .replace('ʷ', "w");
    let mut bad = Vec::new();
    let chars: Vec<char> = s.nfd().collect();
    let mut i = 0usize;
    while i < chars.len() {
        let ch = chars[i];
        // Keep precomposed `ç` (Kokoro token 78) instead of splitting c + combining cedilla.
        if ch == 'c' && chars.get(i + 1) == Some(&'\u{327}') {
            i += 2;
            continue;
        }
        if matches!(
            ch,
            '.' | '͡'
                | '͜'
                | '̯'
                | 'ˠ'
                | '\u{0329}'
                | '\u{0325}'
                | '\u{030a}'
                | '\u{031d}'
                | '\u{031e}'
                | '\u{0320}'
                | '\u{0304}'
        ) {
            i += 1;
            continue;
        }
        let tok = ch.to_string();
        if !kokoro_tokens.contains(&tok) {
            bad.push(ch);
        }
        i += 1;
    }
    if bad.is_empty() { Ok(()) } else { Err(bad) }
}

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    for b in digest {
        out.push_str(&format!("{b:02x}"));
    }
    out
}

fn load_kokoro_tokens(path: &Path) -> (BTreeSet<String>, String) {
    let raw = fs::read_to_string(path).expect("failed to read kokoro_tokens.txt");
    let hash = sha256_hex(raw.as_bytes());
    let mut out = BTreeSet::new();
    for line in raw.lines() {
        if let Some((sym, _)) = line.rsplit_once(' ') {
            out.insert(if sym.is_empty() {
                " ".to_owned()
            } else {
                sym.to_owned()
            });
        }
    }
    (out, hash)
}

fn load_hints(
    hints_dir: &Path,
    lang: &str,
) -> (
    BTreeMap<String, HintEntry>,
    BTreeMap<String, HintEntry>,
    String,
) {
    let path = hints_dir
        .join("data")
        .join(format!("pronunciation-hints-{lang}.json"));
    let raw = fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("failed to read {}: {e}", path.display()));
    let hash = sha256_hex(raw.as_bytes());
    let file: HintsFile = serde_json::from_str(&raw)
        .unwrap_or_else(|e| panic!("failed to parse {}: {e}", path.display()));
    let mut by_id = BTreeMap::new();
    let mut by_lemma = BTreeMap::new();
    for entry in file.entries {
        by_lemma
            .entry(entry.lemma.trim_start_matches('*').to_lowercase())
            .or_insert_with(|| entry.clone());
        by_id.insert(entry.id.clone(), entry);
    }
    (by_id, by_lemma, hash)
}

fn main() {
    let mut args = env::args().skip(1);
    let mut lexicon_data: Option<PathBuf> = None;
    let mut hints_dir: Option<PathBuf> = None;
    let mut mode = "dev".to_owned();
    let mut only_lang: Option<String> = None;
    let mut show_misses = 20usize;
    let mut pronounce_tsv: Option<PathBuf> = None;
    let mut check_kokoro: Option<PathBuf> = None;

    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--lexicon-data" => lexicon_data = args.next().map(PathBuf::from),
            "--hints-dir" => hints_dir = args.next().map(PathBuf::from),
            "--mode" => mode = args.next().unwrap_or_else(|| "dev".to_owned()),
            "--lang" => only_lang = args.next(),
            "--misses" => {
                if let Some(v) = args.next() {
                    show_misses = v.parse().unwrap_or(20);
                }
            }
            "--pronounce-tsv" => pronounce_tsv = args.next().map(PathBuf::from),
            "--check-kokoro" => check_kokoro = args.next().map(PathBuf::from),
            other => {
                eprintln!("unknown argument: {other}");
                std::process::exit(2);
            }
        }
    }

    let kokoro_loaded = check_kokoro.as_deref().map(load_kokoro_tokens);
    let kokoro_tokens = kokoro_loaded.as_ref().map(|(t, _)| t);
    let kokoro_hash = kokoro_loaded.as_ref().map(|(_, h)| h.as_str());

    let pronouncer = Pronouncer::builtin();

    if let Some(tsv_path) = pronounce_tsv {
        let effective_hints = hints_dir.as_deref().or(lexicon_data.as_deref());
        let mut hints_cache: BTreeMap<String, BTreeMap<String, HintEntry>> = BTreeMap::new();
        if let Some(hd) = effective_hints {
            for lang in LANGUAGES {
                let p = hd
                    .join("data")
                    .join(format!("pronunciation-hints-{lang}.json"));
                if p.is_file() {
                    let (_, by_lemma, _) = load_hints(hd, lang);
                    hints_cache.insert((*lang).to_owned(), by_lemma);
                }
            }
        }

        let raw = fs::read_to_string(&tsv_path).expect("failed to read tsv");
        for line in raw.lines() {
            let mut cols = line.split('\t');
            let (Some(lang), Some(word)) = (cols.next(), cols.next()) else {
                continue;
            };
            let key = word.trim_start_matches('*').to_lowercase();
            let hint = hints_cache.get(lang).and_then(|m| m.get(&key));
            let (input, opts, _) = apply_hint(lang, word, hint);
            let val = match pronouncer.pronounce_word_with_options(lang, &input, &opts) {
                Ok(WordPronunciation::Pronounced(pw)) => {
                    let notes: Vec<&str> = pw
                        .trace
                        .iter()
                        .filter(|s| s.stage != wurda_pronounce::PronounceStage::Segment)
                        .map(|s| s.note.as_str())
                        .collect();
                    let mut srcs: Vec<String> = pw
                        .trace
                        .iter()
                        .flat_map(|s| s.sources.iter().cloned())
                        .collect();
                    srcs.sort();
                    srcs.dedup();
                    serde_json::json!({
                        "lang": lang,
                        "word": word,
                        "hint_input": input,
                        "status": "pronounced",
                        "ipa": pw.slashed(),
                        "label": pw.label.as_str(),
                        "notes": notes,
                        "sources": srcs,
                    })
                }
                Ok(WordPronunciation::Undecided(uw)) => serde_json::json!({
                    "lang": lang,
                    "word": word,
                    "hint_input": input,
                    "status": "undecided",
                    "rule": uw.rule,
                    "reason": uw.reason,
                    "sources": uw.sources,
                }),
                Err(e) => serde_json::json!({
                    "lang": lang,
                    "word": word,
                    "hint_input": input,
                    "status": "error",
                    "reason": e.to_string(),
                }),
            };
            println!("{val}");
        }
        return;
    }

    let data_dir = lexicon_data.expect("--lexicon-data <path> is required");
    let effective_hints = hints_dir.as_deref().or(Some(data_dir.as_path()));
    let full = mode == "full";

    let langs: Vec<&str> = match only_lang.as_deref() {
        Some(l) => vec![l],
        None => LANGUAGES.to_vec(),
    };

    let mut file_hashes: Vec<(String, String)> = Vec::new();
    let mut cov_rows: Vec<String> = Vec::new();
    let mut agr_rows: Vec<String> = Vec::new();
    let mut kok_rows: Vec<String> = Vec::new();
    let mut kok_total_checked = 0usize;
    let mut kok_total_failed = 0usize;
    let mut kok_total_bad = 0usize;
    if let Some(kh) = kokoro_hash {
        file_hashes.push(("kokoro_tokens.txt".to_owned(), kh.to_owned()));
    }

    for lang in langs {
        let pron_path = data_dir
            .join("data")
            .join(format!("pronunciation-{lang}.json"));
        let pron_raw = fs::read_to_string(&pron_path)
            .unwrap_or_else(|e| panic!("failed to read {}: {e}", pron_path.display()));
        file_hashes.push((
            format!("data/pronunciation-{lang}.json"),
            sha256_hex(pron_raw.as_bytes()),
        ));
        let pron: PronFile = serde_json::from_str(&pron_raw)
            .unwrap_or_else(|e| panic!("failed to parse {}: {e}", pron_path.display()));

        let hints_by_id = if let Some(hd) = effective_hints {
            let p = hd
                .join("data")
                .join(format!("pronunciation-hints-{lang}.json"));
            if p.is_file() {
                let (by_id, _, h) = load_hints(hd, lang);
                file_hashes.push((format!("data/pronunciation-hints-{lang}.json"), h));
                by_id
            } else {
                BTreeMap::new()
            }
        } else {
            BTreeMap::new()
        };

        let ids_path = data_dir.join("ids").join(format!("{lang}.tsv"));
        let ids_raw = fs::read_to_string(&ids_path)
            .unwrap_or_else(|e| panic!("failed to read {}: {e}", ids_path.display()));
        file_hashes.push((format!("ids/{lang}.tsv"), sha256_hex(ids_raw.as_bytes())));

        let mut wikt_ids = BTreeSet::new();
        let mut wikt_by_id: BTreeMap<&str, &PronEntry> = BTreeMap::new();
        for e in &pron.entries {
            wikt_ids.insert(e.id.as_str());
            wikt_by_id.insert(e.id.as_str(), e);
        }

        let mut bad_mark_entries: Vec<(String, String)> = Vec::new();
        let mut unmapped_kokoro_chars: BTreeMap<char, usize> = BTreeMap::new();
        let mut kokoro_checked = 0usize;
        let mut kokoro_failed = 0usize;

        let mut total_active = 0usize;
        let mut wikt_with_ipa = 0usize;
        let mut rule_pronounced = 0usize;
        let mut rule_undecided = 0usize;
        let mut rule_errors = 0usize;
        let mut refusal_reasons: BTreeMap<String, usize> = BTreeMap::new();

        for (line_idx, line) in ids_raw.lines().enumerate() {
            if line_idx == 0 {
                continue;
            }
            let cols: Vec<&str> = line.split('\t').collect();
            if cols.len() < 7 || cols[5] != "active" {
                continue;
            }
            total_active += 1;
            let id = cols[0];
            let lemma = cols[1];
            let hint_opt = hints_by_id.get(id);
            let (input, opts, _) = apply_hint(lang, lemma, hint_opt);

            let spoken_ipa_opt = if let Some(we) = wikt_by_id.get(id) {
                wikt_with_ipa += 1;
                let var_strs: Vec<&str> = we.variants.iter().map(|v| v.ipa.as_str()).collect();
                pronouncer
                    .spoken_from_wiktionary(lang, &input, &we.ipa, &var_strs, &opts)
                    .ok()
                    .and_then(|sp| sp.ipa)
            } else {
                match pronouncer.pronounce_word_with_options(lang, &input, &opts) {
                    Ok(WordPronunciation::Pronounced(pw)) => {
                        rule_pronounced += 1;
                        Some(pw.ipa)
                    }
                    Ok(WordPronunciation::Undecided(uw)) => {
                        rule_undecided += 1;
                        *refusal_reasons.entry(uw.reason).or_default() += 1;
                        None
                    }
                    Err(_) => {
                        rule_errors += 1;
                        None
                    }
                }
            };

            if let Some(sp_ipa) = spoken_ipa_opt {
                if sp_ipa
                    .chars()
                    .any(|c| matches!(c, '(' | ')' | '[' | ']' | '-') || c.is_ascii_digit())
                {
                    bad_mark_entries.push((lemma.to_owned(), sp_ipa.clone()));
                }
                if let Some(kt) = &kokoro_tokens {
                    kokoro_checked += 1;
                    if let Err(bad) = check_kokoro_mappable(&sp_ipa, kt) {
                        kokoro_failed += 1;
                        for c in bad {
                            *unmapped_kokoro_chars.entry(c).or_default() += 1;
                        }
                    }
                }
            }
        }

        let mut dev = SplitStats::default();
        let mut held = SplitStats::default();

        for entry in &pron.entries {
            let held_flag = is_held_out(&entry.id);
            if held_flag && !full {
                continue;
            }
            let stats = if held_flag { &mut held } else { &mut dev };
            stats.total += 1;

            let hint_opt = hints_by_id.get(&entry.id);
            let (input, opts, is_prefix_verb) = apply_hint(lang, entry.lemma.trim(), hint_opt);
            let is_prefix_nom = is_prefix_nominal_hint(lang, entry.lemma.trim(), hint_opt);
            let var_strs: Vec<&str> = entry.variants.iter().map(|v| v.ipa.as_str()).collect();
            let bracketed = var_strs.iter().copied().find(|v| {
                let t = v.trim();
                t.starts_with('[') && t.ends_with(']')
            });

            match pronouncer.pronounce_word_with_options(lang, &input, &opts) {
                Ok(WordPronunciation::Pronounced(pw)) => {
                    stats.pronounced += 1;
                    let r_strict = strip_for_strict(&pw.ipa);
                    let r_broad = strip_for_broad(&pw.ipa);
                    let r_coarse = strip_for_coarse(&pw.ipa);
                    let g_strict = strip_for_strict(&entry.ipa);
                    let g_broad = strip_for_broad(&entry.ipa);

                    if r_strict == g_strict {
                        stats.strict_primary += 1;
                    }
                    if r_broad == g_broad {
                        stats.broad_primary += 1;
                    }
                    let any_strict = entry
                        .variants
                        .iter()
                        .any(|v| strip_for_strict(&v.ipa) == r_strict);
                    let any_broad = entry
                        .variants
                        .iter()
                        .any(|v| strip_for_broad(&v.ipa) == r_broad);
                    let any_coarse = entry
                        .variants
                        .iter()
                        .any(|v| strip_for_coarse(&v.ipa) == r_coarse);
                    if any_strict {
                        stats.strict_any += 1;
                    }
                    if any_broad {
                        stats.broad_any += 1;
                    }
                    if any_coarse {
                        stats.coarse_any += 1;
                    }

                    // Section D.1: stress agreement (overall and prefix verbs).
                    if entry.ipa.contains('.') {
                        stats.wikt_has_dot += 1;
                    }
                    if pw.syllables.len() > 1 || entry.ipa.contains('ˈ') {
                        let rule_stress = pw
                            .syllables
                            .iter()
                            .position(|s| s.stress == wurda_pronounce::StressLevel::Primary)
                            .unwrap_or(0);
                        let wikt_stress = primary_stress_syllable(&entry.ipa);
                        stats.stress_total += 1;
                        let ok = rule_stress == wikt_stress;
                        if ok {
                            stats.stress_match += 1;
                        }
                        if is_prefix_verb {
                            stats.prefix_verb_total += 1;
                            if ok {
                                stats.prefix_verb_stress_match += 1;
                            }
                        }
                        if is_prefix_nom {
                            stats.prefix_nom_total += 1;
                            if ok {
                                stats.prefix_nom_stress_match += 1;
                            }
                        }
                    }

                    // Section D.2: compare rule output and Wiktionary-allophones spoken form against `[...]` bracketed line only.
                    if let Some(br) = bracketed {
                        stats.bracket_total += 1;
                        if strip_for_strict(br) == r_strict {
                            stats.bracket_strict_match += 1;
                        }
                        if strip_for_broad(br) == r_broad {
                            stats.bracket_broad_match += 1;
                        }
                        if let Ok(sp) = pronouncer.spoken_from_wiktionary(
                            lang,
                            &input,
                            &entry.ipa,
                            &[entry.ipa.as_str()],
                            &opts,
                        ) && let Some(s_ipa) = sp.ipa
                        {
                            if strip_for_strict(br) == strip_for_strict(&s_ipa) {
                                stats.allo_bracket_strict_match += 1;
                            }
                            if strip_for_broad(br) == strip_for_broad(&s_ipa) {
                                stats.allo_bracket_broad_match += 1;
                            }
                        }
                    }

                    let rt = ipa_tokens(&pw.ipa);
                    let gt = ipa_tokens(&entry.ipa);
                    for (a, b) in align_tokens(&rt, &gt) {
                        stats.sound_total += 1;
                        if a == b {
                            stats.sound_match += 1;
                        } else {
                            *stats.confusions.entry((a, b)).or_default() += 1;
                        }
                    }

                    if !any_strict && stats.misses.len() < 400 {
                        stats
                            .misses
                            .push((entry.lemma.clone(), pw.ipa, entry.ipa.clone()));
                    }
                }
                Ok(WordPronunciation::Undecided(_)) => {
                    stats.undecided += 1;
                }
                Err(_) => {
                    stats.errors += 1;
                }
            }
        }

        println!("=== {lang} ===");
        println!(
            "  active={total_active}, wikt_ipa={wikt_with_ipa} ({:.1}%), non_wikt_by_rule={rule_pronounced}, non_wikt_undecided={rule_undecided}, non_wikt_unmapped={rule_errors}",
            pct(wikt_with_ipa, total_active)
        );
        cov_rows.push(format!(
            "| `{lang}` | {total_active} | {wikt_with_ipa} ({:.1}%) | {rule_pronounced} | {rule_undecided} | {rule_errors} | {} |",
            pct(wikt_with_ipa, total_active),
            bad_mark_entries.len()
        ));
        if !refusal_reasons.is_empty() {
            let mut rvec: Vec<_> = refusal_reasons.into_iter().collect();
            rvec.sort_by_key(|a| std::cmp::Reverse(a.1));
            println!("  top refusal reasons: {:?}", &rvec[..rvec.len().min(5)]);
        }
        if !bad_mark_entries.is_empty() {
            println!(
                "  BAD SPOKEN MARKS (brackets/hyphens/digits): {} {:?}",
                bad_mark_entries.len(),
                &bad_mark_entries[..bad_mark_entries.len().min(5)]
            );
        } else {
            println!("  spoken non-sound marks check: 0 bad entries");
        }
        if kokoro_tokens.is_some() {
            println!(
                "  kokoro token mapping check: {kokoro_checked} checked, {kokoro_failed} failed, unmapped={unmapped_kokoro_chars:?}"
            );
            kok_rows.push(format!(
                "| `{lang}` | {kokoro_checked} | {kokoro_failed} | {} |",
                bad_mark_entries.len()
            ));
            kok_total_checked += kokoro_checked;
            kok_total_failed += kokoro_failed;
            kok_total_bad += bad_mark_entries.len();
        }
        print_split("dev", &dev, if full { 0 } else { show_misses });
        agr_rows.push(format_agr_row(lang, "dev", &dev));
        if full {
            print_split("held-out", &held, 0);
            agr_rows.push(format_agr_row(lang, "held-out", &held));
        }
    }

    println!("\n=== PINNED INPUT SHA-256 ===");
    for (name, h) in &file_hashes {
        println!("  {name}: {h}");
    }
    println!("\n=== MARKDOWN COVERAGE ===");
    println!(
        "| Language | Active IDs | Wiktionary IPA | By rule (non-Wiktionary) | Undecided (non-Wiktionary) | Unmapped (non-Wiktionary) | Bad spoken marks |"
    );
    println!("| --- | ---: | ---: | ---: | ---: | ---: | ---: |");
    for r in &cov_rows {
        println!("{r}");
    }
    println!("\n=== MARKDOWN AGREEMENT ===");
    println!(
        "| Language | Split | n (pronounced) | Segment-exact primary / any (of pronounced; of total) | Broad (primary / any) | Coarse (any) | Sound | Stress (overall / prefix verbs / prefix nom+adj) | Rules vs `[br]` (seg-exact / broad) | Allo vs `[br]` (seg-exact / broad) |"
    );
    println!("| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |");
    for r in &agr_rows {
        println!("{r}");
    }
    if kokoro_tokens.is_some() {
        println!("\n=== MARKDOWN KOKORO CHECK ===");
        println!("| Language | Spoken checked | Failed | Bad marks |");
        println!("| --- | ---: | ---: | ---: |");
        for r in &kok_rows {
            println!("{r}");
        }
        println!(
            "| **Total** | **{kok_total_checked}** | **{kok_total_failed}** | **{kok_total_bad}** |"
        );
    }
}

fn format_agr_row(lang: &str, label: &str, s: &SplitStats) -> String {
    let stress_col = if s.pronounced > 0 && s.wikt_has_dot * 4 < s.pronounced {
        "n/a (no syllable dots)".to_owned()
    } else {
        format!(
            "{:.1}% ({}/{}) / {:.1}% ({}/{}) / {}/{}",
            pct(s.stress_match, s.stress_total),
            s.stress_match,
            s.stress_total,
            pct(s.prefix_verb_stress_match, s.prefix_verb_total),
            s.prefix_verb_stress_match,
            s.prefix_verb_total,
            s.prefix_nom_stress_match,
            s.prefix_nom_total
        )
    };
    let br_r = if s.bracket_total > 0 {
        format!(
            "{}/{} ({:.1}%) / {}/{} ({:.1}%)",
            s.bracket_strict_match,
            s.bracket_total,
            pct(s.bracket_strict_match, s.bracket_total),
            s.bracket_broad_match,
            s.bracket_total,
            pct(s.bracket_broad_match, s.bracket_total)
        )
    } else {
        "0/0".to_owned()
    };
    let br_a = if s.bracket_total > 0 {
        format!(
            "{}/{} ({:.1}%) / {}/{} ({:.1}%)",
            s.allo_bracket_strict_match,
            s.bracket_total,
            pct(s.allo_bracket_strict_match, s.bracket_total),
            s.allo_bracket_broad_match,
            s.bracket_total,
            pct(s.allo_bracket_broad_match, s.bracket_total)
        )
    } else {
        "0/0".to_owned()
    };
    format!(
        "| `{lang}` | {label} | {} ({}) | {:.1}% / {:.1}% ({:.1}% of total) | {:.1}% / {:.1}% | {:.1}% | {:.1}% | {stress_col} | {br_r} | {br_a} |",
        s.total,
        s.pronounced,
        pct(s.strict_primary, s.pronounced),
        pct(s.strict_any, s.pronounced),
        pct(s.strict_primary, s.total),
        pct(s.broad_primary, s.pronounced),
        pct(s.broad_any, s.pronounced),
        pct(s.coarse_any, s.pronounced),
        pct(s.sound_match, s.sound_total),
    )
}

fn pct(num: usize, den: usize) -> f64 {
    if den == 0 {
        0.0
    } else {
        100.0 * (num as f64) / (den as f64)
    }
}

fn print_split(label: &str, s: &SplitStats, show_misses: usize) {
    println!(
        "  [{label}] n={} pronounced={} undecided={} unmapped={}",
        s.total, s.pronounced, s.undecided, s.errors
    );
    println!(
        "    segment-exact(primary): {}/{} ({:.1}% of pronounced, {:.1}% of total)",
        s.strict_primary,
        s.pronounced,
        pct(s.strict_primary, s.pronounced),
        pct(s.strict_primary, s.total)
    );
    println!(
        "    segment-exact(any):     {}/{} ({:.1}%)",
        s.strict_any,
        s.pronounced,
        pct(s.strict_any, s.pronounced)
    );
    println!(
        "    broad(primary):  {}/{} ({:.1}%)",
        s.broad_primary,
        s.pronounced,
        pct(s.broad_primary, s.pronounced)
    );
    println!(
        "    broad(any):      {}/{} ({:.1}%)",
        s.broad_any,
        s.pronounced,
        pct(s.broad_any, s.pronounced)
    );
    println!(
        "    coarse(any):     {}/{} ({:.1}%)",
        s.coarse_any,
        s.pronounced,
        pct(s.coarse_any, s.pronounced)
    );
    println!(
        "    sound accuracy:  {}/{} ({:.1}%)",
        s.sound_match,
        s.sound_total,
        pct(s.sound_match, s.sound_total)
    );
    if s.pronounced > 0 && s.wikt_has_dot * 4 < s.pronounced {
        println!(
            "    stress agree:    n/a (only {}/{} Wiktionary entries carry syllable dots)",
            s.wikt_has_dot, s.pronounced
        );
    } else {
        println!(
            "    stress agree:    {}/{} ({:.1}%) | prefix verbs: {}/{} ({:.1}%) | prefix nom/adj: {}/{} ({:.1}%)",
            s.stress_match,
            s.stress_total,
            pct(s.stress_match, s.stress_total),
            s.prefix_verb_stress_match,
            s.prefix_verb_total,
            pct(s.prefix_verb_stress_match, s.prefix_verb_total),
            s.prefix_nom_stress_match,
            s.prefix_nom_total,
            pct(s.prefix_nom_stress_match, s.prefix_nom_total)
        );
    }
    if s.bracket_total > 0 {
        println!(
            "    rules vs [br]:   segment-exact {}/{} ({:.1}%), broad {}/{} ({:.1}%)",
            s.bracket_strict_match,
            s.bracket_total,
            pct(s.bracket_strict_match, s.bracket_total),
            s.bracket_broad_match,
            s.bracket_total,
            pct(s.bracket_broad_match, s.bracket_total)
        );
        println!(
            "    allo vs [br]:    segment-exact {}/{} ({:.1}%), broad {}/{} ({:.1}%)",
            s.allo_bracket_strict_match,
            s.bracket_total,
            pct(s.allo_bracket_strict_match, s.bracket_total),
            s.allo_bracket_broad_match,
            s.bracket_total,
            pct(s.allo_bracket_broad_match, s.bracket_total)
        );
    }
    let mut conf: Vec<_> = s.confusions.iter().collect();
    conf.sort_by_key(|a| std::cmp::Reverse(*a.1));
    let top_conf: Vec<String> = conf
        .iter()
        .take(12)
        .map(|((r, g), c)| format!("{r}->{g}:{c}"))
        .collect();
    println!("    top confusions (rule->wikt): {}", top_conf.join(", "));
    if show_misses > 0 {
        println!("    sample misses (lemma: rule vs wikt):");
        for (l, r, g) in s.misses.iter().take(show_misses) {
            println!("      {l}: /{r}/ vs {g}");
        }
    }
}
