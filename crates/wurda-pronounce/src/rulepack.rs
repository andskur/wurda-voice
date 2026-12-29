//! Binary rule pack codec (`WURDAVP\0`) and structural integrity checks.
//!
//! # Binary Layout
//!
//! All multi-byte header integers use little-endian byte order:
//!
//! - `0..8`: magic bytes (`b"WURDAVP\0"`)
//! - `8..10`: `format_major` (`u16` LE, currently `1`)
//! - `10..12`: `format_minor` (`u16` LE, currently `2`)
//! - `12..14`: `content_version_len` (`u16` LE, `1..=64`)
//! - `14..(14 + len)`: `content_version` (UTF-8 date-plus-counter, e.g. `2026.12.1`)
//! - next 32 bytes: `payload_sha256` (SHA-256 digest of raw `payload` bytes)
//! - next 4 bytes: `payload_len` (`u32` LE, capped at [`MAX_RULE_PACK_PAYLOAD_BYTES`])
//! - remaining `payload_len` bytes: `postcard`-encoded [`RulePackPayload`]

use std::collections::BTreeSet;

use sha2::{Digest, Sha256};
use unicode_normalization::UnicodeNormalization;
use wurda_alphabet::Alphabet;

use crate::error::PronounceError;
use crate::model::{DATA_FORMAT_VERSION, RulePackPayload, SegmentPattern, SoundRuleAction};

/// Magic bytes identifying a Wurda Pronounce rule pack.
pub const RULE_PACK_MAGIC: &[u8; 8] = b"WURDAVP\0";

/// Current supported binary rule pack major version.
pub const RULE_PACK_FORMAT_MAJOR: u16 = 1;

/// Current supported binary rule pack minor version.
pub const RULE_PACK_FORMAT_MINOR: u16 = 2;

/// Maximum allowed byte length of `content_version`.
pub const MAX_CONTENT_VERSION_LEN: usize = 64;

/// Maximum permitted decoded payload size (1 MiB).
pub const MAX_RULE_PACK_PAYLOAD_BYTES: usize = 1024 * 1024;

/// Decoded pronunciation rule pack header and verified payload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecodedRulePack {
    /// Binary pack format major version.
    pub format_major: u16,
    /// Binary pack format minor version.
    pub format_minor: u16,
    /// Rule pack content version string.
    pub content_version: String,
    /// Verified payload contents.
    pub payload: RulePackPayload,
}

/// Encodes a validated payload into the `WURDAVP\0` binary rule pack format.
#[cfg_attr(not(feature = "authoring"), allow(dead_code))]
pub(crate) fn encode_rule_pack(
    content_version: &str,
    payload: &RulePackPayload,
) -> Result<Vec<u8>, PronounceError> {
    if !is_valid_content_version(content_version) || content_version.len() > MAX_CONTENT_VERSION_LEN
    {
        return Err(PronounceError::RulePack {
            detail: format!(
                "content_version: expected YYYY.MM.COUNTER (1..={MAX_CONTENT_VERSION_LEN} bytes), got '{content_version}'"
            ),
        });
    }
    let version_len =
        u16::try_from(content_version.len()).map_err(|_| PronounceError::RulePack {
            detail: "content_version: length overflow".to_owned(),
        })?;

    validate_payload(payload)?;

    let payload_bytes = postcard::to_stdvec(payload).map_err(|err| PronounceError::RulePack {
        detail: format!("payload: postcard encode failure: {err}"),
    })?;
    if payload_bytes.len() > MAX_RULE_PACK_PAYLOAD_BYTES {
        return Err(PronounceError::RulePack {
            detail: format!(
                "payload_len: payload ({} bytes) exceeds limit {MAX_RULE_PACK_PAYLOAD_BYTES}",
                payload_bytes.len()
            ),
        });
    }
    let payload_len = u32::try_from(payload_bytes.len()).map_err(|_| PronounceError::RulePack {
        detail: "payload_len: payload exceeds u32 maximum".to_owned(),
    })?;
    let hash = Sha256::digest(&payload_bytes);

    let total_len = 8 + 2 + 2 + 2 + content_version.len() + 32 + 4 + payload_bytes.len();
    let mut out = Vec::with_capacity(total_len);
    out.extend_from_slice(RULE_PACK_MAGIC);
    out.extend_from_slice(&RULE_PACK_FORMAT_MAJOR.to_le_bytes());
    out.extend_from_slice(&RULE_PACK_FORMAT_MINOR.to_le_bytes());
    out.extend_from_slice(&version_len.to_le_bytes());
    out.extend_from_slice(content_version.as_bytes());
    out.extend_from_slice(&hash);
    out.extend_from_slice(&payload_len.to_le_bytes());
    out.extend_from_slice(&payload_bytes);
    Ok(out)
}

/// Decodes and verifies a `WURDAVP\0` binary rule pack from an in-memory byte slice.
pub fn decode_rule_pack(bytes: &[u8]) -> Result<DecodedRulePack, PronounceError> {
    let mut cursor = 0usize;

    let magic = read_exact(bytes, &mut cursor, 8, "magic")?;
    if magic != RULE_PACK_MAGIC {
        return Err(PronounceError::RulePack {
            detail: "magic: bad header, expected WURDAVP\\0".to_owned(),
        });
    }

    let format_major = read_u16(bytes, &mut cursor, "format_major")?;
    let format_minor = read_u16(bytes, &mut cursor, "format_minor")?;
    if format_major != RULE_PACK_FORMAT_MAJOR {
        return Err(PronounceError::RulePack {
            detail: format!(
                "format_major: unsupported version {format_major} (supported: {RULE_PACK_FORMAT_MAJOR})"
            ),
        });
    }
    if format_minor != RULE_PACK_FORMAT_MINOR {
        return Err(PronounceError::RulePack {
            detail: format!(
                "format_minor: unsupported version {format_minor} (supported: {RULE_PACK_FORMAT_MINOR})"
            ),
        });
    }

    let version_len = usize::from(read_u16(bytes, &mut cursor, "content_version_len")?);
    if version_len == 0 || version_len > MAX_CONTENT_VERSION_LEN {
        return Err(PronounceError::RulePack {
            detail: format!(
                "content_version_len: expected 1..={MAX_CONTENT_VERSION_LEN}, got {version_len}"
            ),
        });
    }

    let version_bytes = read_exact(bytes, &mut cursor, version_len, "content_version")?;
    let content_version = std::str::from_utf8(version_bytes)
        .map_err(|_| PronounceError::RulePack {
            detail: "content_version: invalid UTF-8".to_owned(),
        })?
        .to_owned();
    if !is_valid_content_version(&content_version) {
        return Err(PronounceError::RulePack {
            detail: format!("content_version: expected YYYY.MM.COUNTER, got '{content_version}'"),
        });
    }

    let expected_hash = read_exact(bytes, &mut cursor, 32, "payload_sha256")?;
    let payload_len =
        usize::try_from(read_u32(bytes, &mut cursor, "payload_len")?).map_err(|_| {
            PronounceError::RulePack {
                detail: "payload_len: overflows usize".to_owned(),
            }
        })?;
    if payload_len > MAX_RULE_PACK_PAYLOAD_BYTES {
        return Err(PronounceError::RulePack {
            detail: format!(
                "payload_len: {payload_len} exceeds limit {MAX_RULE_PACK_PAYLOAD_BYTES}"
            ),
        });
    }

    let payload_bytes = read_exact(bytes, &mut cursor, payload_len, "payload")?;
    if cursor != bytes.len() {
        return Err(PronounceError::RulePack {
            detail: format!(
                "trailing bytes: unexpected {} bytes after payload",
                bytes.len() - cursor
            ),
        });
    }

    let actual_hash = Sha256::digest(payload_bytes);
    if actual_hash.as_slice() != expected_hash {
        return Err(PronounceError::RulePack {
            detail: "payload_sha256: checksum mismatch".to_owned(),
        });
    }

    let payload: RulePackPayload =
        postcard::from_bytes(payload_bytes).map_err(|err| PronounceError::RulePack {
            detail: format!("payload: postcard decode failure: {err}"),
        })?;
    validate_payload(&payload)?;

    Ok(DecodedRulePack {
        format_major,
        format_minor,
        content_version,
        payload,
    })
}

/// Validates cross-file references, unique identifiers, and required source citations.
pub(crate) fn validate_payload(payload: &RulePackPayload) -> Result<(), PronounceError> {
    let mut source_ids = BTreeSet::new();
    for src in &payload.sources {
        if src.id.is_empty() {
            return Err(PronounceError::RulePack {
                detail: "sources: empty source id".to_owned(),
            });
        }
        if !source_ids.insert(src.id.as_str()) {
            return Err(PronounceError::RulePack {
                detail: format!("sources: duplicate source id '{}'", src.id),
            });
        }
    }

    let mut language_ids = BTreeSet::new();
    for lang in &payload.languages {
        if lang.format_version != DATA_FORMAT_VERSION {
            return Err(PronounceError::RulePack {
                detail: format!(
                    "language '{}': expected format_version {DATA_FORMAT_VERSION}, got {}",
                    lang.language, lang.format_version
                ),
            });
        }
        if !language_ids.insert(lang.language.as_str()) {
            return Err(PronounceError::RulePack {
                detail: format!(
                    "language '{}': duplicate language definition",
                    lang.language
                ),
            });
        }
        check_sources(&source_ids, &lang.sources, &lang.language, "language")?;

        for entry in &lang.defaults.default_ipa {
            check_sources(
                &source_ids,
                &entry.sources,
                &lang.language,
                &format!("default_ipa '{}'", entry.sound),
            )?;
        }

        for sub in &lang.defaults.input_substitutions {
            check_sources(
                &source_ids,
                &sub.sources,
                &lang.language,
                &format!("input_substitutions '{}'", sub.from),
            )?;
            let from_len = split_clusters(&sub.from, 0).len();
            let to_len = split_clusters(&sub.to, 0).len();
            if from_len == 0 || to_len == 0 {
                return Err(PronounceError::RulePack {
                    detail: format!(
                        "language '{}' input_substitutions: from and to must be non-empty",
                        lang.language
                    ),
                });
            }
            if from_len != to_len {
                return Err(PronounceError::RulePack {
                    detail: format!(
                        "language '{}' input_substitutions '{}': from ({from_len}) and to ({to_len}) must have the same cluster count",
                        lang.language, sub.from
                    ),
                });
            }
        }

        let mut rule_ids = BTreeSet::new();
        for rule in &lang.sound_rule {
            if !rule_ids.insert(rule.id.as_str()) {
                return Err(PronounceError::RulePack {
                    detail: format!(
                        "language '{}': duplicate rule id '{}'",
                        lang.language, rule.id
                    ),
                });
            }
            check_sources(&source_ids, &rule.sources, &lang.language, &rule.id)?;
            if rule.r#match.is_empty() || rule.r#match.len() > 3 {
                return Err(PronounceError::RulePack {
                    detail: format!(
                        "language '{}' rule '{}': match length must be 1..=3",
                        lang.language, rule.id
                    ),
                });
            }
            for (idx, pat) in rule.r#match.iter().enumerate() {
                if let Some(ref_idx) = pat.same_as
                    && usize::from(ref_idx) >= idx
                {
                    return Err(PronounceError::RulePack {
                        detail: format!(
                            "language '{}' rule '{}': same_as index {ref_idx} must precede match position {idx}",
                            lang.language, rule.id
                        ),
                    });
                }
            }
            match &rule.action {
                SoundRuleAction::SetIpa { .. } if rule.r#match.len() != 1 => {
                    return Err(PronounceError::RulePack {
                        detail: format!(
                            "language '{}' rule '{}': set_ipa requires exactly 1 match segment",
                            lang.language, rule.id
                        ),
                    });
                }
                SoundRuleAction::Merge { .. } if rule.r#match.len() < 2 => {
                    return Err(PronounceError::RulePack {
                        detail: format!(
                            "language '{}' rule '{}': merge requires at least 2 match segments",
                            lang.language, rule.id
                        ),
                    });
                }
                SoundRuleAction::Replace { segments } if segments.is_empty() => {
                    return Err(PronounceError::RulePack {
                        detail: format!(
                            "language '{}' rule '{}': replace segments must be non-empty",
                            lang.language, rule.id
                        ),
                    });
                }
                SoundRuleAction::Delete(flag) if !flag => {
                    return Err(PronounceError::RulePack {
                        detail: format!(
                            "language '{}' rule '{}': delete action must be true",
                            lang.language, rule.id
                        ),
                    });
                }
                SoundRuleAction::Refuse { reason } if reason.trim().is_empty() => {
                    return Err(PronounceError::RulePack {
                        detail: format!(
                            "language '{}' rule '{}': refuse reason must be non-empty",
                            lang.language, rule.id
                        ),
                    });
                }
                _ => {}
            }
        }

        check_sources(
            &source_ids,
            &lang.syllables.sources,
            &lang.language,
            "syllables",
        )?;
        for srule in &lang.syllables.syllabic_consonants {
            if !rule_ids.insert(srule.id.as_str()) {
                return Err(PronounceError::RulePack {
                    detail: format!(
                        "language '{}': duplicate rule id '{}'",
                        lang.language, srule.id
                    ),
                });
            }
            check_sources(&source_ids, &srule.sources, &lang.language, &srule.id)?;
        }

        check_sources(&source_ids, &lang.stress.sources, &lang.language, "stress")?;
        check_sources(
            &source_ids,
            &lang.stress.compound_sources,
            &lang.language,
            "stress.compound",
        )?;
        for prule in &lang.stress.unstressed_prefixes {
            if !rule_ids.insert(prule.id.as_str()) {
                return Err(PronounceError::RulePack {
                    detail: format!(
                        "language '{}': duplicate rule id '{}'",
                        lang.language, prule.id
                    ),
                });
            }
            check_sources(&source_ids, &prule.sources, &lang.language, &prule.id)?;
        }
    }

    Ok(())
}

/// Validates that all phonology profiles, sound IDs, `original` characters, and onset tokens
/// in `payload` match the inventory provided by `alphabet`.
pub(crate) fn validate_payload_against_alphabet(
    payload: &RulePackPayload,
    alphabet: &Alphabet,
) -> Result<(), PronounceError> {
    let alphabet_sounds: BTreeSet<&str> = alphabet.sounds().iter().map(|s| s.id.as_str()).collect();

    for lang in &payload.languages {
        if !alphabet
            .phonology_profiles()
            .iter()
            .any(|p| p.id == lang.phonology_profile)
        {
            return Err(PronounceError::RulePack {
                detail: format!(
                    "language '{}': unknown phonology_profile '{}'",
                    lang.language, lang.phonology_profile
                ),
            });
        }

        let mut sub_from_chars = BTreeSet::new();
        for sub in &lang.defaults.input_substitutions {
            if let Err(err) = alphabet.segment(&lang.phonology_profile, &sub.to, false) {
                return Err(PronounceError::RulePack {
                    detail: format!(
                        "language '{}' input_substitutions '{}': replacement '{}' is not segmentable: {err}",
                        lang.language, sub.from, sub.to
                    ),
                });
            }
            for ch in sub.from.nfc().collect::<String>().to_lowercase().chars() {
                sub_from_chars.insert(ch);
            }
        }

        for entry in &lang.defaults.default_ipa {
            if !alphabet_sounds.contains(entry.sound.as_str()) {
                return Err(PronounceError::RulePack {
                    detail: format!(
                        "language '{}' default_ipa: unknown sound id '{}'",
                        lang.language, entry.sound
                    ),
                });
            }
        }

        let mut known_sounds: BTreeSet<String> =
            alphabet_sounds.iter().map(|s| (*s).to_owned()).collect();
        let mut known_ipa: BTreeSet<String> =
            alphabet.sounds().iter().map(|s| s.ipa.clone()).collect();
        for entry in &lang.defaults.default_ipa {
            known_ipa.insert(entry.ipa.trim_end_matches('ː').to_owned());
            known_ipa.insert(entry.ipa.clone());
        }
        for rule in &lang.sound_rule {
            match &rule.action {
                SoundRuleAction::Merge { sound, ipa, .. } => {
                    if let Some(s) = sound {
                        known_sounds.insert(s.clone());
                    }
                    known_ipa.insert(ipa.trim_end_matches('ː').to_owned());
                    known_ipa.insert(ipa.clone());
                }
                SoundRuleAction::Replace { segments } => {
                    for seg in segments {
                        known_sounds.insert(seg.sound.clone());
                        known_ipa.insert(seg.ipa.trim_end_matches('ː').to_owned());
                        known_ipa.insert(seg.ipa.clone());
                    }
                }
                SoundRuleAction::SetIpa { ipa, .. } => {
                    known_ipa.insert(ipa.trim_end_matches('ː').to_owned());
                    known_ipa.insert(ipa.clone());
                }
                SoundRuleAction::Delete(_) | SoundRuleAction::Refuse { .. } => {}
            }
        }

        for rule in &lang.sound_rule {
            for pat in &rule.r#match {
                check_segment_pattern(
                    pat,
                    alphabet,
                    &lang.language,
                    &lang.phonology_profile,
                    &rule.id,
                    &known_sounds,
                    &sub_from_chars,
                )?;
            }
            for ctx in rule.left.iter().chain(rule.right.iter()) {
                check_segment_pattern(
                    &ctx.segment,
                    alphabet,
                    &lang.language,
                    &lang.phonology_profile,
                    &rule.id,
                    &known_sounds,
                    &sub_from_chars,
                )?;
            }
        }

        for srule in &lang.syllables.syllabic_consonants {
            check_segment_pattern(
                &srule.r#match,
                alphabet,
                &lang.language,
                &lang.phonology_profile,
                &srule.id,
                &known_sounds,
                &sub_from_chars,
            )?;
            for ctx in srule.left.iter().chain(srule.right.iter()) {
                check_segment_pattern(
                    &ctx.segment,
                    alphabet,
                    &lang.language,
                    &lang.phonology_profile,
                    &srule.id,
                    &known_sounds,
                    &sub_from_chars,
                )?;
            }
        }

        for onset in &lang.syllables.allowed_onsets {
            for tok in onset {
                if !known_sounds.contains(tok) && !known_ipa.contains(tok) {
                    return Err(PronounceError::RulePack {
                        detail: format!(
                            "language '{}' allowed_onsets: unknown sound or IPA token '{tok}'",
                            lang.language
                        ),
                    });
                }
            }
        }
    }

    Ok(())
}

fn check_segment_pattern(
    pat: &SegmentPattern,
    alphabet: &Alphabet,
    language: &str,
    profile: &str,
    rule_id: &str,
    known_sounds: &BTreeSet<String>,
    sub_from_chars: &BTreeSet<char>,
) -> Result<(), PronounceError> {
    for sound in pat.sound.iter().chain(pat.not_sound.iter()) {
        if !known_sounds.contains(sound) {
            return Err(PronounceError::RulePack {
                detail: format!(
                    "language '{language}' rule '{rule_id}': unknown sound id '{sound}'"
                ),
            });
        }
    }
    for orig in pat.original.iter().chain(pat.not_original.iter()) {
        if alphabet.segment(profile, orig, false).is_ok() {
            continue;
        }
        let lowered: String = orig.nfc().collect::<String>().to_lowercase();
        let all_known = !lowered.is_empty()
            && lowered.chars().all(|ch| {
                sub_from_chars.contains(&ch)
                    || alphabet.segment(profile, &ch.to_string(), false).is_ok()
            });
        if !all_known {
            return Err(PronounceError::RulePack {
                detail: format!(
                    "language '{language}' rule '{rule_id}': unmapped original value '{orig}' for profile '{profile}'"
                ),
            });
        }
    }
    Ok(())
}

fn check_sources(
    registry: &BTreeSet<&str>,
    cited: &[String],
    language: &str,
    scope: &str,
) -> Result<(), PronounceError> {
    if cited.is_empty() {
        return Err(PronounceError::RulePack {
            detail: format!("language '{language}' {scope}: at least one source is required"),
        });
    }
    for src in cited {
        if !registry.contains(src.as_str()) {
            return Err(PronounceError::RulePack {
                detail: format!("language '{language}' {scope}: unknown source id '{src}'"),
            });
        }
    }
    Ok(())
}

fn is_valid_content_version(s: &str) -> bool {
    let mut parts = s.split('.');
    let Some(year) = parts.next() else {
        return false;
    };
    let Some(month) = parts.next() else {
        return false;
    };
    let Some(counter) = parts.next() else {
        return false;
    };
    if parts.next().is_some() {
        return false;
    }
    year.len() == 4
        && year.bytes().all(|b| b.is_ascii_digit())
        && month.len() == 2
        && month.bytes().all(|b| b.is_ascii_digit())
        && !counter.is_empty()
        && counter.bytes().all(|b| b.is_ascii_digit())
}

fn read_exact<'a>(
    bytes: &'a [u8],
    cursor: &mut usize,
    len: usize,
    field: &str,
) -> Result<&'a [u8], PronounceError> {
    let end = cursor
        .checked_add(len)
        .ok_or_else(|| PronounceError::RulePack {
            detail: format!("{field}: offset overflow"),
        })?;
    if end > bytes.len() {
        return Err(PronounceError::RulePack {
            detail: format!("{field}: unexpected end of rule pack"),
        });
    }
    let slice = &bytes[*cursor..end];
    *cursor = end;
    Ok(slice)
}

fn read_u16(bytes: &[u8], cursor: &mut usize, field: &str) -> Result<u16, PronounceError> {
    let slice = read_exact(bytes, cursor, 2, field)?;
    Ok(u16::from_le_bytes([slice[0], slice[1]]))
}

fn read_u32(bytes: &[u8], cursor: &mut usize, field: &str) -> Result<u32, PronounceError> {
    let slice = read_exact(bytes, cursor, 4, field)?;
    Ok(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

/// Splits `text` into base-character-plus-combining-mark clusters with byte offsets shifted by `base_offset`.
pub(crate) fn split_clusters(text: &str, base_offset: usize) -> Vec<(String, usize, usize)> {
    let mut out: Vec<(usize, usize)> = Vec::new();
    for (byte_idx, ch) in text.char_indices() {
        let end = byte_idx + ch.len_utf8();
        if is_combining_mark(ch)
            && let Some(last) = out.last_mut()
        {
            last.1 = end;
        } else {
            out.push((byte_idx, end));
        }
    }
    out.into_iter()
        .map(|(s, e)| {
            let nfc_lower = text[s..e].nfc().collect::<String>().to_lowercase();
            (nfc_lower, base_offset + s, base_offset + e)
        })
        .collect()
}

pub(crate) fn is_combining_mark(ch: char) -> bool {
    matches!(
        ch as u32,
        0x0300..=0x036F | 0x1AB0..=0x1AFF | 0x1DC0..=0x1DFF | 0x20D0..=0x20FF | 0xFE20..=0xFE2F
    )
}
