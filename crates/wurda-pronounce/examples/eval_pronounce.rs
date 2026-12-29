//! Deterministic dev and held-out evaluation harness for `wurda-pronounce`.
//!
//! Splits Wiktionary IPA entries into 80% dev and 20% held-out using
//! `SHA-256(entry.id)[0] % 5 == 0`. Use `--mode dev` while authoring rules so
//! held-out entries are never inspected; run `--mode full` once rules are frozen.

use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::path::PathBuf;

use serde::Deserialize;
use sha2::{Digest, Sha256};
use unicode_normalization::UnicodeNormalization;
use wurda_pronounce::{Pronouncer, WordPronunciation};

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
    confusions: BTreeMap<(String, String), usize>,
    misses: Vec<(String, String, String)>, // (lemma, rule_ipa, wikt_ipa)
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

/// Folds fine transcription details that vary across Wiktionary editors
/// (for example nasal tilde, syllabic tick, a/ɑ, ɔ/ɒ, e/ɛ, v/w, i/ɪ, x/χ/h).
fn strip_for_coarse(s: &str) -> String {
    strip_for_broad(s)
        .nfd()
        .filter(|c| {
            !matches!(
                c,
                '\u{0303}' | '\u{0329}' | '\u{032f}' | '\u{030a}' | '\u{0325}'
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

fn ipa_tokens(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    for ch in strip_for_broad(s).chars() {
        let is_mod = matches!(
            ch,
            'ː' | '\u{0303}'
                | '\u{0329}'
                | '\u{032f}'
                | '\u{030a}'
                | '\u{0325}'
                | '\u{031f}'
                | '\u{0320}'
        );
        if is_mod && let Some(last) = out.last_mut() {
            let last_s: &mut String = last;
            last_s.push(ch);
        } else {
            out.push(ch.to_string());
        }
    }
    out
}

fn align_tokens(rule: &[String], gold: &[String]) -> Vec<(String, String)> {
    let n = rule.len();
    let m = gold.len();
    let mut dp = vec![vec![0usize; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            if rule[i] == gold[j] {
                dp[i][j] = dp[i + 1][j + 1];
            } else {
                dp[i][j] = 1 + dp[i + 1][j + 1].min(dp[i + 1][j]).min(dp[i][j + 1]);
            }
        }
    }
    let mut pairs = Vec::new();
    let (mut i, mut j) = (0, 0);
    while i < n || j < m {
        if i < n && j < m && (rule[i] == gold[j] || dp[i][j] == 1 + dp[i + 1][j + 1]) {
            pairs.push((rule[i].clone(), gold[j].clone()));
            i += 1;
            j += 1;
        } else if i < n && (j == m || dp[i][j] == 1 + dp[i + 1][j]) {
            pairs.push((rule[i].clone(), "∅".to_owned()));
            i += 1;
        } else {
            pairs.push(("∅".to_owned(), gold[j].clone()));
            j += 1;
        }
    }
    pairs
}

fn main() {
    let mut args = env::args().skip(1);
    let mut lexicon_data: Option<PathBuf> = None;
    let mut mode = "dev".to_owned();
    let mut only_lang: Option<String> = None;
    let mut show_misses = 20usize;
    let mut pronounce_tsv: Option<PathBuf> = None;

    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--lexicon-data" => lexicon_data = args.next().map(PathBuf::from),
            "--mode" => mode = args.next().unwrap_or_else(|| "dev".to_owned()),
            "--lang" => only_lang = args.next(),
            "--misses" => {
                if let Some(v) = args.next() {
                    show_misses = v.parse().unwrap_or(20);
                }
            }
            "--pronounce-tsv" => pronounce_tsv = args.next().map(PathBuf::from),
            other => {
                eprintln!("unknown argument: {other}");
                std::process::exit(2);
            }
        }
    }

    let pronouncer = Pronouncer::builtin();
    if let Some(tsv_path) = pronounce_tsv {
        let raw = fs::read_to_string(&tsv_path).expect("failed to read tsv");
        for line in raw.lines() {
            let mut cols = line.split('\t');
            let (Some(lang), Some(word)) = (cols.next(), cols.next()) else {
                continue;
            };
            let val = match pronouncer.pronounce_word(lang, word) {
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
                    "status": "undecided",
                    "rule": uw.rule,
                    "reason": uw.reason,
                    "sources": uw.sources,
                }),
                Err(e) => serde_json::json!({
                    "lang": lang,
                    "word": word,
                    "status": "error",
                    "reason": e.to_string(),
                }),
            };
            println!("{val}");
        }
        return;
    }

    let data_dir = lexicon_data.expect("--lexicon-data <path> is required");
    let full = mode == "full";

    let langs: Vec<&str> = match only_lang.as_deref() {
        Some(l) => vec![l],
        None => LANGUAGES.to_vec(),
    };

    for lang in langs {
        let pron_path = data_dir
            .join("data")
            .join(format!("pronunciation-{lang}.json"));
        let pron_raw = fs::read_to_string(&pron_path)
            .unwrap_or_else(|e| panic!("failed to read {}: {e}", pron_path.display()));
        let pron: PronFile = serde_json::from_str(&pron_raw)
            .unwrap_or_else(|e| panic!("failed to parse {}: {e}", pron_path.display()));

        let ids_path = data_dir.join("ids").join(format!("{lang}.tsv"));
        let ids_raw = fs::read_to_string(&ids_path)
            .unwrap_or_else(|e| panic!("failed to read {}: {e}", ids_path.display()));

        let mut wikt_ids = std::collections::BTreeSet::new();
        for e in &pron.entries {
            wikt_ids.insert(e.id.as_str());
        }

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
            if wikt_ids.contains(id) {
                wikt_with_ipa += 1;
                continue;
            }
            match pronouncer.pronounce_word(lang, lemma) {
                Ok(WordPronunciation::Pronounced(_)) => rule_pronounced += 1,
                Ok(WordPronunciation::Undecided(uw)) => {
                    rule_undecided += 1;
                    *refusal_reasons.entry(uw.reason).or_default() += 1;
                }
                Err(_) => rule_errors += 1,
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

            let word = entry.lemma.trim();
            match pronouncer.pronounce_word(lang, word) {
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

                    let rt = ipa_tokens(&pw.ipa);
                    let gt = ipa_tokens(&entry.ipa);
                    let pairs = align_tokens(&rt, &gt);
                    for (a, b) in pairs {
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
            "  active={total_active}, wikt_ipa={wikt_with_ipa}, non_wikt_by_rule={rule_pronounced}, non_wikt_undecided={rule_undecided}, non_wikt_unmapped={rule_errors}"
        );
        if !refusal_reasons.is_empty() {
            let mut rvec: Vec<_> = refusal_reasons.into_iter().collect();
            rvec.sort_by_key(|a| std::cmp::Reverse(a.1));
            println!("  top refusal reasons: {:?}", &rvec[..rvec.len().min(5)]);
        }
        print_split("dev", &dev, if full { 0 } else { show_misses });
        if full {
            print_split("held-out", &held, 0);
        }
    }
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
        "    strict(primary): {}/{} ({:.1}% of pronounced, {:.1}% of total)",
        s.strict_primary,
        s.pronounced,
        pct(s.strict_primary, s.pronounced),
        pct(s.strict_primary, s.total)
    );
    println!(
        "    strict(any):     {}/{} ({:.1}%)",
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
