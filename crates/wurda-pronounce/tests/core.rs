use wurda_pronounce::{
    PronounceError, PronounceStage, Pronouncer, PronunciationLabel, StressLevel, WordPronunciation,
};

#[test]
fn old_norse_ulfr_and_line() {
    let p = Pronouncer::builtin();
    let res = p.pronounce_word("non", "ulfr").unwrap();
    let WordPronunciation::Pronounced(pw) = res else {
        panic!("expected pronounced ulfr, got {res:?}");
    };
    assert_eq!(pw.ipa, "ˈulvr̩");
    assert_eq!(pw.slashed(), "/ˈulvr̩/");
    assert_eq!(pw.label, PronunciationLabel::Reconstructed);
    assert_eq!(pw.syllables.len(), 2);
    assert_eq!(pw.syllables[0].stress, StressLevel::Primary);
    assert_eq!(pw.syllables[1].stress, StressLevel::Unstressed);

    let f_step = pw
        .trace
        .iter()
        .find(|s| s.rule == "non.f-voiced")
        .expect("f-voiced rule in trace");
    assert_eq!(f_step.note, "f between voiced sounds is v");
    assert!(!f_step.sources.is_empty());

    let r_step = pw
        .trace
        .iter()
        .find(|s| s.rule == "non.syllabic-r")
        .expect("syllabic-r rule in trace");
    assert_eq!(r_step.note, "r after a consonant is a syllable");
    assert!(!r_step.sources.is_empty());

    let line = p.pronounce_text("non", "Deyr fé, deyja frændr").unwrap();
    assert_eq!(line.label, PronunciationLabel::Reconstructed);
    assert!(line.undecided.is_empty());
    let ipa = line.ipa.expect("full line ipa");
    assert!(ipa.contains(','), "expected comma pause in {ipa}");
    assert!(ipa.contains("ˈfrɛndr̩"), "expected ˈfrɛndr̩ in {ipa}");
}

#[test]
fn proto_germanic_wulfaz_gastiz_and_geminate() {
    let p = Pronouncer::builtin();

    let wulfaz = match p.pronounce_word("gem-pro", "*wulfaz").unwrap() {
        WordPronunciation::Pronounced(pw) => pw,
        other => panic!("expected pronounced, got {other:?}"),
    };
    assert_eq!(wulfaz.ipa, "ˈwul.ɸɑz");
    assert_eq!(wulfaz.slashed(), "/ˈwul.ɸɑz/");
    assert_eq!(wulfaz.label, PronunciationLabel::Reconstructed);

    let gastiz = match p.pronounce_word("gem-pro", "*gastiz").unwrap() {
        WordPronunciation::Pronounced(pw) => pw,
        other => panic!("expected pronounced, got {other:?}"),
    };
    assert_eq!(gastiz.ipa, "ˈɣɑs.tiz");
    assert!(gastiz.trace.iter().any(|s| s.rule == "gem.g-initial"));

    let mannaz = match p.pronounce_word("gem-pro", "*mannaz").unwrap() {
        WordPronunciation::Pronounced(pw) => pw,
        other => panic!("expected pronounced, got {other:?}"),
    };
    assert_eq!(mannaz.ipa, "ˈmɑn.nɑz");
}

#[test]
fn gothic_haurn_and_monophthongs() {
    let p = Pronouncer::builtin();

    let haurn = match p.pronounce_word("got", "haurn").unwrap() {
        WordPronunciation::Pronounced(pw) => pw,
        other => panic!("expected pronounced, got {other:?}"),
    };
    assert_eq!(haurn.ipa, "hɔrn");
    assert_eq!(haurn.slashed(), "/hɔrn/");
    assert_eq!(haurn.syllables.len(), 1);
    assert_eq!(haurn.syllables[0].stress, StressLevel::Primary);

    let paida = match p.pronounce_word("got", "paida").unwrap() {
        WordPronunciation::Pronounced(pw) => pw,
        other => panic!("expected pronounced, got {other:?}"),
    };
    assert!(paida.ipa.contains('ɛ'), "expected ɛ in {}", paida.ipa);
}

#[test]
fn compound_secondary_stress_and_unstressed_prefix() {
    let p = Pronouncer::builtin();

    let compound = match p.pronounce_word("gem-pro", "harja+sunuz").unwrap() {
        WordPronunciation::Pronounced(pw) => pw,
        other => panic!("expected pronounced, got {other:?}"),
    };
    assert!(
        compound.ipa.contains('ˈ') && compound.ipa.contains('ˌ'),
        "expected primary and secondary stress in {}",
        compound.ipa
    );
    assert!(
        compound
            .trace
            .iter()
            .any(|s| s.stage == PronounceStage::Stress && s.rule == "gem-pro.stress.compound")
    );

    let prefixed = match p.pronounce_word("gem-pro", "ga+bairaną").unwrap() {
        WordPronunciation::Pronounced(pw) => pw,
        other => panic!("expected pronounced, got {other:?}"),
    };
    assert_eq!(prefixed.syllables[0].stress, StressLevel::Unstressed);
    assert_eq!(prefixed.syllables[1].stress, StressLevel::Primary);
    assert!(prefixed.trace.iter().any(|s| s.rule == "gem.prefix-ga"));
}

#[test]
fn undecided_word_returns_reason_and_blocks_line_ipa() {
    let p = Pronouncer::builtin();

    let res = p.pronounce_word("ofs", "fara").unwrap();
    let WordPronunciation::Undecided(uw) = res else {
        panic!("expected undecided for unmacroned fara, got {res:?}");
    };
    assert_eq!(uw.rule, "ofs.unmarked-vowel-length");
    assert!(!uw.reason.is_empty());
    assert!(!uw.sources.is_empty());

    let line = p.pronounce_text("ofs", "thū fara").unwrap();
    assert!(line.ipa.is_none());
    assert_eq!(line.undecided.len(), 1);
    assert_eq!(line.undecided[0].input, "fara");

    let thu = p.pronounce_word("ofs", "thū").unwrap();
    assert!(matches!(thu, WordPronunciation::Pronounced(_)));
}

#[test]
fn errors_and_determinism() {
    let p = Pronouncer::builtin();

    assert!(matches!(
        p.pronounce_word("xyz", "ulfr"),
        Err(PronounceError::UnknownLanguage { .. })
    ));
    assert!(matches!(
        p.pronounce_word("non", "   "),
        Err(PronounceError::EmptyInput)
    ));
    assert!(matches!(
        p.pronounce_word("non", "ulfr!"),
        Err(PronounceError::UnmappedInput { character: '!', .. })
    ));
    assert!(matches!(
        p.pronounce_word("non", &"a".repeat(1025)),
        Err(PronounceError::InputTooLong { .. })
    ));

    let first = p.pronounce_word("non", "ulfr").unwrap();
    let second = p.pronounce_word("non", "ulfr").unwrap();
    assert_eq!(first, second);
    assert_eq!(p.languages(), vec!["ang", "gem-pro", "got", "non", "ofs"]);
}

#[cfg(feature = "authoring")]
#[test]
fn authoring_rejects_empty_or_unknown_sources() {
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};
    use wurda_pronounce::authoring::compile_rule_pack_from_dir;

    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let tmp = std::env::temp_dir().join(format!("wurda-pronounce-test-{nanos}"));
    let langs = tmp.join("languages");
    fs::create_dir_all(&langs).unwrap();

    fs::write(
        tmp.join("sources.toml"),
        r#"
format_version = 1
[[source]]
id = "known"
title = "Known"
reference = "Known source"
"#,
    )
    .unwrap();

    let empty_src_lang = r#"
format_version = 1
language = "non"
phonology_profile = "non.wiktionary"
version = "1.0.0"
period_note = "test"
sources = []
[defaults]
[syllables]
sources = ["known"]
mark_boundaries = false
split_geminates = false
[stress]
sources = ["known"]
default_note = "initial"
mark_monosyllable = false
mark_secondary_in_compounds = false
compound_note = "compound"
compound_sources = ["known"]
"#;
    fs::write(langs.join("non.toml"), empty_src_lang).unwrap();
    assert!(compile_rule_pack_from_dir(&tmp, "2026.12.1").is_err());

    let unknown_src_lang = empty_src_lang.replace("sources = []", "sources = [\"missing\"]");
    fs::write(langs.join("non.toml"), unknown_src_lang).unwrap();
    assert!(compile_rule_pack_from_dir(&tmp, "2026.12.1").is_err());

    let _ = fs::remove_dir_all(&tmp);
}
