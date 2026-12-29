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
    assert!(f_step.note.contains("f between voiced sounds is v"));
    assert!(!f_step.sources.is_empty());

    let r_step = pw
        .trace
        .iter()
        .find(|s| s.rule == "non.syllabic-r")
        .expect("syllabic-r rule in trace");
    assert!(r_step.note.contains("syllabic r̩"));
    assert!(!r_step.sources.is_empty());

    let line = p.pronounce_text("non", "Deyr fé, deyja frændr").unwrap();
    assert_eq!(line.label, PronunciationLabel::Reconstructed);
    assert!(line.undecided.is_empty());
    let ipa = line.ipa.expect("full line ipa");
    assert!(ipa.contains(','), "expected comma pause in {ipa}");
    assert!(ipa.contains("ˈfrɛːndr̩"), "expected ˈfrɛːndr̩ in {ipa}");
    let last_word = match line.words.last().unwrap() {
        WordPronunciation::Pronounced(pw) => pw,
        other => panic!("expected pronounced last word, got {other:?}"),
    };
    let last_r = last_word
        .trace
        .iter()
        .find(|s| s.rule == "non.syllabic-r")
        .expect("syllabic-r on frændr");
    assert_eq!(&line.input[last_r.span.start..last_r.span.end], "r");

    let dagr = match p.pronounce_word("non", "dagr").unwrap() {
        WordPronunciation::Pronounced(pw) => pw,
        other => panic!("expected pronounced, got {other:?}"),
    };
    assert_eq!(dagr.ipa, "ˈdaɣr̩");

    let konungr = match p.pronounce_word("non", "konungr").unwrap() {
        WordPronunciation::Pronounced(pw) => pw,
        other => panic!("expected pronounced, got {other:?}"),
    };
    assert!(konungr.ipa.contains('ŋ'), "expected ŋ in {}", konungr.ipa);

    let thing = match p.pronounce_word("non", "þing").unwrap() {
        WordPronunciation::Pronounced(pw) => pw,
        other => panic!("expected pronounced, got {other:?}"),
    };
    assert!(thing.ipa.contains('ŋ'), "expected ŋ in {}", thing.ipa);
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

    let hlaibaz = match p.pronounce_word("gem-pro", "*hlaibaz").unwrap() {
        WordPronunciation::Pronounced(pw) => pw,
        other => panic!("expected pronounced, got {other:?}"),
    };
    assert_eq!(hlaibaz.ipa, "ˈxlɑi̯.βɑz");

    let ingwaz = match p.pronounce_word("gem-pro", "*ingwaz").unwrap() {
        WordPronunciation::Pronounced(pw) => pw,
        other => panic!("expected pronounced, got {other:?}"),
    };
    assert!(ingwaz.ipa.contains('ŋ'), "expected ŋ in {}", ingwaz.ipa);
    assert!(
        ingwaz.ipa.contains("ɡʷ"),
        "expected IPA script ɡʷ in {}",
        ingwaz.ipa
    );
    assert!(
        !ingwaz.ipa.contains('g'),
        "unexpected ASCII g in {}",
        ingwaz.ipa
    );
}

#[test]
fn gothic_haurn_monophthongs_and_no_double_merge() {
    let p = Pronouncer::builtin();

    for (input, expected, sylls) in [
        ("haurn", "hɔrn", 1),
        ("haúrn", "hɔrn", 1),
        ("aíhts", "ɛhts", 1),
        ("gibai", "ˈɡiβɛː", 2),
        ("hlaifs", "hlɛːfs", 1),
        ("paida", "ˈpɛːða", 2),
        ("sauil", "ˈsɔːil", 2),
        ("bauis", "ˈbɔːis", 2),
        ("gudis", "ˈɡuðis", 2),
        ("þiuda", "ˈθiu̯ða", 2),
    ] {
        let pw = match p.pronounce_word("got", input).unwrap() {
            WordPronunciation::Pronounced(pw) => pw,
            other => panic!("expected pronounced {input}, got {other:?}"),
        };
        assert_eq!(pw.ipa, expected, "unexpected IPA for {input}");
        assert_eq!(
            pw.syllables.len(),
            sylls,
            "unexpected syllable count for {input}"
        );
    }

    assert!(matches!(
        p.pronounce_word("got", "íhts"),
        Err(PronounceError::UnmappedInput {
            character: 'í', ..
        })
    ));
}

#[test]
fn old_english_prefixes_diphthongs_and_boundaries() {
    let p = Pronouncer::builtin();

    for (input, expected) in [
        ("ġeoguþ", "ˈjeo.ɣuθ"),
        ("ġeolu", "ˈjeo.lu"),
        ("ġeard", "jæɑrd"),
        ("ġefēra", "jeˈfeː.rɑ"),
        ("ġe+fēra", "jeˈfeː.rɑ"),
        ("dæġ", "dæj"),
        ("ċēosan", "ˈtʃeoː.zɑn"),
        ("heofon", "ˈheo.von"),
        ("cyning", "ˈky.niŋɡ"),
        ("ġeendian", "jeˈen.di.ɑn"),
        ("ġeunnan", "jeˈun.nɑn"),
        ("ġeiċan", "jeˈi.tʃɑn"),
    ] {
        let pw = match p.pronounce_word("ang", input).unwrap() {
            WordPronunciation::Pronounced(pw) => pw,
            other => panic!("expected pronounced {input}, got {other:?}"),
        };
        assert_eq!(pw.ipa, expected, "unexpected IPA for {input}");
    }

    for initial_stressed in ["ġeldan", "beran", "forma"] {
        let pw = match p.pronounce_word("ang", initial_stressed).unwrap() {
            WordPronunciation::Pronounced(pw) => pw,
            other => panic!("expected pronounced {initial_stressed}, got {other:?}"),
        };
        assert_eq!(
            pw.syllables[0].stress,
            StressLevel::Primary,
            "expected initial stress for {initial_stressed}, got /{}",
            pw.ipa
        );
    }

    for unstressed_prefix in ["be+ginnan", "for+ġiefan"] {
        let pw = match p.pronounce_word("ang", unstressed_prefix).unwrap() {
            WordPronunciation::Pronounced(pw) => pw,
            other => panic!("expected pronounced {unstressed_prefix}, got {other:?}"),
        };
        assert_eq!(
            pw.syllables[0].stress,
            StressLevel::Unstressed,
            "expected unstressed prefix for {unstressed_prefix}, got /{}",
            pw.ipa
        );
        assert_eq!(
            pw.syllables[1].stress,
            StressLevel::Primary,
            "expected root stress for {unstressed_prefix}, got /{}",
            pw.ipa
        );
    }
}

#[test]
fn old_frisian_diphthong_and_element_scoped_guard() {
    let p = Pronouncer::builtin();

    let dei = match p.pronounce_word("ofs", "dei").unwrap() {
        WordPronunciation::Pronounced(pw) => pw,
        other => panic!("expected pronounced dei, got {other:?}"),
    };
    assert_eq!(dei.ipa, "dei");
    assert_eq!(dei.syllables.len(), 1);

    let evele = match p.pronounce_word("ofs", "ēvele").unwrap() {
        WordPronunciation::Pronounced(pw) => pw,
        other => panic!("expected pronounced ēvele, got {other:?}"),
    };
    assert_eq!(evele.ipa, "ˈeː.ve.le");

    let compound = p.pronounce_word("ofs", "kening+hūs").unwrap();
    let WordPronunciation::Undecided(uw) = compound else {
        panic!("expected Undecided for kening+hūs, got {compound:?}");
    };
    assert_eq!(uw.rule, "ofs.unmarked-vowel-length");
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
        p.pronounce_word("non", "+"),
        Err(PronounceError::EmptyInput)
    ));
    assert!(matches!(
        p.pronounce_word("non", "++"),
        Err(PronounceError::EmptyInput)
    ));
    assert!(matches!(
        p.pronounce_word("non", "*"),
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

    let spaced = match p.pronounce_word("non", "  ulfr  ").unwrap() {
        WordPronunciation::Pronounced(pw) => pw,
        other => panic!("expected pronounced, got {other:?}"),
    };
    assert_eq!(spaced.input, "  ulfr  ");
    let f_step = spaced
        .trace
        .iter()
        .find(|s| s.rule == "non.f-voiced")
        .expect("f-voiced step");
    assert_eq!(&spaced.input[f_step.span.start..f_step.span.end], "f");
    let r_step = spaced
        .trace
        .iter()
        .find(|s| s.rule == "non.syllabic-r")
        .expect("syllabic-r step");
    assert_eq!(&spaced.input[r_step.span.start..r_step.span.end], "r");
    assert!(
        spaced
            .trace
            .iter()
            .any(|s| s.rule == "non.syllables.split" && s.stage == PronounceStage::Syllable),
        "expected syllable split trace step"
    );
    assert!(
        spaced
            .trace
            .iter()
            .any(|s| s.rule.starts_with("non.default.") && s.stage == PronounceStage::Segment),
        "expected default_ipa trace step"
    );

    let first = p.pronounce_word("non", "ulfr").unwrap();
    let second = p.pronounce_word("non", "ulfr").unwrap();
    assert_eq!(first, second);
    assert_eq!(p.languages(), vec!["ang", "gem-pro", "got", "non", "ofs"]);
}

#[test]
fn all_registered_sources_are_cited() {
    use std::collections::BTreeSet;
    let p = Pronouncer::builtin();
    let decoded = wurda_pronounce::decode_rule_pack(wurda_pronounce::BUILTIN_RULE_PACK).unwrap();
    let mut cited = BTreeSet::new();
    for lang in &decoded.payload.languages {
        cited.extend(lang.sources.iter().map(String::as_str));
        for d in &lang.defaults.default_ipa {
            cited.extend(d.sources.iter().map(String::as_str));
        }
        for s in &lang.defaults.input_substitutions {
            cited.extend(s.sources.iter().map(String::as_str));
        }
        for r in &lang.sound_rule {
            cited.extend(r.sources.iter().map(String::as_str));
        }
        cited.extend(lang.syllables.sources.iter().map(String::as_str));
        for s in &lang.syllables.syllabic_consonants {
            cited.extend(s.sources.iter().map(String::as_str));
        }
        cited.extend(lang.stress.sources.iter().map(String::as_str));
        cited.extend(lang.stress.compound_sources.iter().map(String::as_str));
        for pr in &lang.stress.unstressed_prefixes {
            cited.extend(pr.sources.iter().map(String::as_str));
        }
    }
    for src in p.sources() {
        assert!(
            cited.contains(src.id.as_str()),
            "registered source '{}' is never cited",
            src.id
        );
    }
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

    let bogus_sound = empty_src_lang.replace("sources = []", "sources = [\"known\"]").replace(
        "[syllables]",
        "[[sound_rule]]\nid = \"bad.sound\"\nnote = \"bad\"\nsources = [\"known\"]\nmatch = [{ sound = \"bogus\" }]\naction = { set_ipa = { ipa = \"x\" } }\n\n[syllables]",
    );
    fs::write(langs.join("non.toml"), bogus_sound).unwrap();
    assert!(compile_rule_pack_from_dir(&tmp, "2026.12.1").is_err());

    let bad_orig = empty_src_lang.replace("sources = []", "sources = [\"known\"]").replace(
        "[syllables]",
        "[[sound_rule]]\nid = \"bad.orig\"\nnote = \"bad\"\nsources = [\"known\"]\nmatch = [{ original = \"!\" }]\naction = { set_ipa = { ipa = \"x\" } }\n\n[syllables]",
    );
    fs::write(langs.join("non.toml"), bad_orig).unwrap();
    assert!(compile_rule_pack_from_dir(&tmp, "2026.12.1").is_err());

    let bad_cluster_sub = empty_src_lang
        .replace("sources = []", "sources = [\"known\"]")
        .replace(
            "[defaults]",
            "[defaults]\n[[defaults.input_substitutions]]\nfrom = \"q\u{0323}\"\nto = \"qa\"\nnote = \"mismatched cluster count\"\nsources = [\"known\"]",
        );
    fs::write(langs.join("non.toml"), bad_cluster_sub).unwrap();
    assert!(compile_rule_pack_from_dir(&tmp, "2026.12.1").is_err());

    let _ = fs::remove_dir_all(&tmp);
}
