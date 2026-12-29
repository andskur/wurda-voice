use wurda_alphabet::Alphabet;
use wurda_pronounce::{
    BUILTIN_RULE_PACK, PronounceError, Pronouncer, RULE_PACK_FORMAT_MAJOR, RULE_PACK_FORMAT_MINOR,
    RULE_PACK_MAGIC, decode_rule_pack,
};

#[test]
fn builtin_rule_pack_decodes_with_expected_header() {
    let decoded = decode_rule_pack(BUILTIN_RULE_PACK).expect("builtin pack should decode");
    assert_eq!(&BUILTIN_RULE_PACK[0..8], RULE_PACK_MAGIC);
    assert_eq!(decoded.format_major, RULE_PACK_FORMAT_MAJOR);
    assert_eq!(decoded.format_minor, RULE_PACK_FORMAT_MINOR);
    assert_eq!(decoded.content_version, "2026.12.1");
    assert_eq!(decoded.payload.languages.len(), 5);
}

#[test]
fn tampered_and_truncated_rule_packs_are_rejected() {
    let mut bad_magic = BUILTIN_RULE_PACK.to_vec();
    bad_magic[0] ^= 0xFF;
    assert!(matches!(
        decode_rule_pack(&bad_magic),
        Err(PronounceError::RulePack { .. })
    ));

    let mut bad_major = BUILTIN_RULE_PACK.to_vec();
    bad_major[8] = 99;
    assert!(matches!(
        decode_rule_pack(&bad_major),
        Err(PronounceError::RulePack { .. })
    ));

    let mut bad_minor = BUILTIN_RULE_PACK.to_vec();
    bad_minor[10] = 99;
    assert!(matches!(
        decode_rule_pack(&bad_minor),
        Err(PronounceError::RulePack { .. })
    ));

    let mut bad_payload = BUILTIN_RULE_PACK.to_vec();
    let last = bad_payload.len() - 1;
    bad_payload[last] ^= 0x01;
    assert!(matches!(
        decode_rule_pack(&bad_payload),
        Err(PronounceError::RulePack { .. })
    ));

    let truncated = &BUILTIN_RULE_PACK[..16];
    assert!(matches!(
        Pronouncer::from_rule_pack(truncated, Alphabet::builtin().clone()),
        Err(PronounceError::RulePack { .. })
    ));
}

#[cfg(feature = "authoring")]
#[test]
fn authoring_schemas_reject_unknown_fields_and_missing_sources() {
    use wurda_pronounce::authoring::{parse_language, parse_pack, parse_sources};

    let bad_pack = r#"
format_version = 1
content_version = "2026.12.1"
extra = true
"#;
    assert!(parse_pack("pack.toml", bad_pack).is_err());

    let bad_sources = r#"
format_version = 1
[[source]]
id = "s1"
title = "T"
reference = "R"
unknown_field = "x"
"#;
    assert!(parse_sources("sources.toml", bad_sources).is_err());

    let missing_sources = r#"
format_version = 1
language = "non"
phonology_profile = "non.wiktionary"
version = "1.0.0"
period_note = "note"
[defaults]
[syllables]
sources = ["s1"]
mark_boundaries = false
split_geminates = false
[stress]
sources = ["s1"]
default_note = "initial"
mark_monosyllable = false
mark_secondary_in_compounds = false
compound_note = "compound"
compound_sources = ["s1"]
"#;
    assert!(parse_language("non.toml", missing_sources).is_err());

    let unknown_lang_field = missing_sources.replace(
        "period_note = \"note\"",
        "period_note = \"note\"\nsources = [\"s1\"]\nextra_key = 1",
    );
    assert!(parse_language("non.toml", &unknown_lang_field).is_err());
}
