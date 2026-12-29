use wurda_pronounce::{
    PronounceOptions, Pronouncer, PronunciationLabel, SpokenOrigin, WordClass, WordPronunciation,
};

fn assert_ipa(lang: &str, word: &str, expected: &str) {
    assert_ipa_opts(lang, word, &PronounceOptions::default(), expected);
}

fn assert_ipa_opts(lang: &str, word: &str, opts: &PronounceOptions, expected: &str) {
    let p = Pronouncer::builtin();
    let res = p
        .pronounce_word_with_options(lang, word, opts)
        .expect("pronounce ok");
    let WordPronunciation::Pronounced(pw) = res else {
        panic!("{lang} {word}: expected /{expected}/, got {res:?}");
    };
    assert_eq!(pw.label, PronunciationLabel::Reconstructed);
    assert_eq!(pw.ipa, expected, "{lang} {word}");
}

fn assert_undecided(lang: &str, word: &str, expected_rule: &str) {
    assert_undecided_opts(lang, word, &PronounceOptions::default(), expected_rule);
}

fn assert_undecided_opts(lang: &str, word: &str, opts: &PronounceOptions, expected_rule: &str) {
    let p = Pronouncer::builtin();
    let res = p
        .pronounce_word_with_options(lang, word, opts)
        .expect("pronounce ok");
    let WordPronunciation::Undecided(uw) = res else {
        panic!("{lang} {word}: expected undecided ({expected_rule}), got {res:?}");
    };
    assert_eq!(uw.rule, expected_rule, "{lang} {word}");
    assert!(!uw.reason.is_empty());
    assert!(!uw.sources.is_empty());
}

#[test]
fn proto_germanic_settled_choices_and_rules() {
    assert_ipa("gem-pro", "*wulfaz", "ˈwul.ɸɑz");
    assert_ipa("gem-pro", "*gastiz", "ˈɣɑs.tiz");
    assert_ipa("gem-pro", "*mannaz", "ˈmɑn.nɑz");
    assert_ipa("gem-pro", "*bankiz", "ˈbɑŋ.kiz");
    assert_ipa("gem-pro", "*stainaz", "ˈstɑi̯.nɑz");
    assert_ipa("gem-pro", "*ahtōu", "ˈɑx.tɔːu̯");
    assert_ipa("gem-pro", "*abjǭ", "ˈɑβ.jɔ̃ː");
    assert_ipa("gem-pro", "*dagaz", "ˈdɑ.ɣɑz");
    assert_ipa("gem-pro", "*beudaną", "ˈbeu̯.ðɑ.nɑ̃");
    assert_ipa_opts(
        "gem-pro",
        "*bi+getaną",
        &PronounceOptions {
            word_class: Some(WordClass::Verb),
            undotted_orthography: false,
        },
        "biˈɣe.tɑ.nɑ̃",
    );
}

#[test]
fn old_norse_settled_choices_and_rules() {
    assert_ipa("non", "ulfr", "ˈulvr̩");
    assert_ipa("non", "álfr", "ˈaːlvr̩");
    assert_ipa("non", "frændr", "ˈfrɛːndr̩");
    assert_ipa("non", "sær", "sɛːr");
    assert_ipa("non", "afl", "ˈavl̩");
    assert_ipa("non", "varg", "varɣ");
    assert_ipa("non", "vargr", "ˈvarɣr̩");
    assert_ipa("non", "borð+fastr", "ˈborðˌfastr̩");
    assert_ipa("non", "saga", "ˈsaɣa");
    assert_ipa("non", "anza", "ˈantsa");
    assert_ipa("non", "dýr", "dyːr");
    assert_ipa("non", "deyr", "deyr");
    assert_ipa("non", "deyja", "ˈdeyja");
    assert_ipa("non", "úfenginn", "ˈuːfeŋɡinː");
    assert_ipa("non", "úfr", "ˈuːvr̩");
}

#[test]
fn gothic_settled_choices_and_rules() {
    assert_ipa("got", "haurn", "hɔrn");
    assert_ipa("got", "wulfs", "wulfs");
    assert_ipa("got", "aggilus", "ˈaŋɡilus");
    assert_ipa("got", "ahtau", "ˈahtɔː");
    assert_ipa("got", "af", "af");
    assert_ipa("got", "paida", "ˈpɛːða");
    assert_ipa("got", "guma", "ˈɡuma");
    assert_ipa("got", "þiuda", "ˈθiu̯ða");
    assert_ipa_opts(
        "got",
        "ga+liuhtjan",
        &PronounceOptions {
            word_class: Some(WordClass::Verb),
            undotted_orthography: false,
        },
        "ɡaˈliu̯htjan",
    );
    assert_ipa_opts(
        "got",
        "gawaurki",
        &PronounceOptions {
            word_class: Some(WordClass::Noun),
            undotted_orthography: false,
        },
        "ɡaˈwɔrki",
    );
    assert_ipa_opts(
        "got",
        "miþ+ga+swiltan",
        &PronounceOptions {
            word_class: Some(WordClass::Verb),
            undotted_orthography: false,
        },
        "miθɡaˈswiltan",
    );
    assert_undecided("got", "untriggws", "got.ggw-ambiguous");
}

#[test]
fn old_english_palatal_voicing_and_diphthongs() {
    assert_ipa("ang", "wulf", "wulf");
    assert_ipa("ang", "ċiriċe", "ˈtʃi.ri.tʃe");
    assert_ipa("ang", "æsċ", "æʃ");
    assert_ipa("ang", "ǣsċ", "æːʃ");
    assert_ipa("ang", "ġēar", "jæɑːr");
    assert_ipa("ang", "bēatan", "ˈbæɑː.tɑn");
    assert_ipa("ang", "ġebēatan", "jeˈbæɑː.tɑn");
    assert_ipa("ang", "beorht", "beorxt");
    assert_ipa("ang", "niht", "niçt");
    // STOP 1 review examples:
    assert_ipa("ang", "dæġ+sang", "ˈdæjˌsɑŋɡ");
    assert_ipa("ang", "twi+sprǣċ", "ˈtwiˌspræːtʃ");
    assert_ipa("ang", "swīþ+hyċġende", "ˈswiːθˌhyd.dʒen.de");
    assert_ipa("ang", "docga", "ˈdoɡ.ɡɑ");
    assert_ipa("ang", "byċġan", "ˈbyd.dʒɑn");
    assert_ipa("ang", "wæter+ġe+lād", "ˈwæ.ter.jeˌlɑːd");
    assert_ipa("ang", "norþ+ġemǣre", "ˈnorθ.jeˌmæː.re");
    assert_ipa_opts(
        "ang",
        "unfæst",
        &PronounceOptions {
            word_class: Some(WordClass::Adjective),
            undotted_orthography: false,
        },
        "ˈun.fæst",
    );
    assert_ipa_opts(
        "ang",
        "fore+lǣdan",
        &PronounceOptions {
            word_class: Some(WordClass::Verb),
            undotted_orthography: false,
        },
        "fo.reˈlæː.dɑn",
    );
    assert_ipa_opts(
        "ang",
        "tō+dōn",
        &PronounceOptions {
            word_class: Some(WordClass::Verb),
            undotted_orthography: false,
        },
        "toːˈdoːn",
    );
    assert_ipa_opts(
        "ang",
        "on+gān",
        &PronounceOptions {
            word_class: Some(WordClass::Verb),
            undotted_orthography: false,
        },
        "onˈɡɑːn",
    );
    assert_ipa_opts(
        "ang",
        "on+hōn",
        &PronounceOptions {
            word_class: Some(WordClass::Verb),
            undotted_orthography: false,
        },
        "onˈhoːn",
    );
    assert_ipa_opts(
        "ang",
        "tō+fōn",
        &PronounceOptions {
            word_class: Some(WordClass::Verb),
            undotted_orthography: false,
        },
        "toːˈfoːn",
    );
    assert_ipa_opts(
        "ang",
        "ā+fundennes",
        &PronounceOptions {
            word_class: Some(WordClass::Noun),
            undotted_orthography: false,
        },
        "ˈɑːˌfun.den.nes",
    );
    assert_ipa_opts(
        "ang",
        "ā+bēatan",
        &PronounceOptions {
            word_class: Some(WordClass::Verb),
            undotted_orthography: false,
        },
        "ɑːˈbæɑː.tɑn",
    );
    assert_ipa("ang", "riht+sċrīfend", "ˈriçtˌʃriː.vend");
    assert_ipa("ang", "buccinga+hām", "ˈbuk.kiŋ.ɡɑˌhɑːm");
    assert_undecided_opts(
        "ang",
        "twisprǣc",
        &PronounceOptions {
            word_class: None,
            undotted_orthography: true,
        },
        "ang.undotted-palatal-after-front",
    );
    assert_undecided_opts(
        "ang",
        "swīþhycgende",
        &PronounceOptions {
            word_class: None,
            undotted_orthography: true,
        },
        "ang.undotted-cg-ambiguous",
    );
}

#[test]
fn old_frisian_macroned_and_refused_unmacroned() {
    assert_ipa("ofs", "thū", "θuː");
    assert_ipa("ofs", "āga", "ˈaː.ɣa");
    assert_ipa("ofs", "āthem", "ˈaː.ðem");
    assert_ipa("ofs", "skelda", "ˈskel.da");
    assert_ipa("ofs", "friond", "fri̯ond");
    assert_ipa("ofs", "āin", "aːi̯n");
    assert_ipa("ofs", "āskia", "ˈaː.ski.a");
    assert_undecided("ofs", "fara", "ofs.unmarked-vowel-length");
    assert_undecided("ofs", "nama", "ofs.unmarked-vowel-length");
    assert_undecided("ofs", "fot", "ofs.unmarked-monosyllable-single-coda");
    assert_undecided("ofs", "en", "ofs.unmarked-monosyllable-single-coda");
    assert_undecided("ofs", "fot+sperne", "ofs.unmarked-element-single-coda");
    assert_undecided("ofs", "sten+hus", "ofs.unmarked-monosyllable-single-coda");
    assert_undecided("ofs", "breid+hus", "ofs.unmarked-monosyllable-single-coda");
}

#[test]
fn spoken_form_uses_bracketed_or_settled_convention() {
    let p = Pronouncer::builtin();
    let opts = PronounceOptions::default();

    // Old English hēafod prefers Wiktionary's bracketed phonetic variant.
    let heafod = p
        .spoken_from_wiktionary(
            "ang",
            "hēafod",
            "/ˈxæ͜ɑː.fod/",
            &["/ˈxæ͜ɑː.fod/", "[ˈhæ͜ɑː.vod]"],
            &opts,
        )
        .unwrap();
    assert_eq!(heafod.origin, SpokenOrigin::WiktionaryPhonetic);
    assert_eq!(heafod.ipa.as_deref(), Some("ˈhæ͜ɑː.vod"));

    // Old Norse settled convention overrides Wiktionary's /w/ and nasal vowels.
    let vatn = p
        .spoken_from_wiktionary("non", "vatn", "/ˈwatn/", &["/ˈwatn/"], &opts)
        .unwrap();
    assert_eq!(vatn.origin, SpokenOrigin::RulesSettledConvention);
    assert_eq!(vatn.ipa.as_deref(), Some("vatn"));

    let steinn = p
        .spoken_from_wiktionary("non", "steinn", "/ˈstɛ̃ĩnː/", &["/ˈstɛ̃ĩnː/"], &opts)
        .unwrap();
    assert_eq!(steinn.origin, SpokenOrigin::RulesSettledConvention);
    assert_eq!(steinn.ipa.as_deref(), Some("steinː"));

    // Old English geminate /ɡɡ/ (docga) must not lenite to ɣ.ɡ in spoken form.
    let docga = p
        .spoken_from_wiktionary("ang", "docga", "/ˈdoɡ.ɡɑ/", &["/ˈdoɡ.ɡɑ/"], &opts)
        .unwrap();
    assert_eq!(docga.ipa.as_deref(), Some("ˈdoɡ.ɡɑ"));

    // Old English stress mark blocks prefix-boundary g -> ɣ spirantization (āgān).
    let agan = p
        .spoken_from_wiktionary("ang", "āgān", "/ɑːˈɡɑːn/", &["/ɑːˈɡɑːn/"], &opts)
        .unwrap();
    assert_eq!(agan.ipa.as_deref(), Some("ɑːˈɡɑːn"));

    // Old English initial h before l, r, n, w stays /x/ (Campbell 1959, Hogg 1992).
    assert_ipa("ang", "hlāf", "xlɑːf");
    assert_ipa("ang", "hring", "xriŋɡ");
    assert_ipa("ang", "hnitu", "ˈxni.tu");
    assert_ipa("ang", "hwæt", "xwæt");

    // Verify every source ID emitted by spoken_from_wiktionary is registered in sources.toml.
    let registered: std::collections::BTreeSet<&str> =
        p.sources().iter().map(|s| s.id.as_str()).collect();
    for (lang, word, ipa) in [
        ("gem-pro", "*haguz", "/ˈhɑ.ɣuz/"),
        ("non", "vatn", "/ˈwatn/"),
        ("got", "bairan", "/ˈbɛran/"),
        ("ang", "āgān", "/ɑːˈɡɑːn/"),
        ("ofs", "āga", "/ˈaː.ɣa/"),
    ] {
        let sp = p
            .spoken_from_wiktionary(lang, word, ipa, &[ipa], &opts)
            .unwrap();
        for step in &sp.trace {
            for src in &step.sources {
                assert!(
                    registered.contains(src.as_str()),
                    "unregistered spoken source '{src}' for {lang} {word}"
                );
            }
        }
    }

    // Proto-Germanic spoken form normalizes mixed a, f, h to settled ɑ, ɸ, x.
    let fahan = p
        .spoken_from_wiktionary("gem-pro", "*fahaną", "/ˈfɑ.xɑ.nɑ̃/", &["/ˈfɑ.xɑ.nɑ̃/"], &opts)
        .unwrap();
    assert_eq!(fahan.ipa.as_deref(), Some("ˈɸɑ.xɑ.nɑ̃"));

    let haguz = p
        .spoken_from_wiktionary("gem-pro", "*haguz", "/ˈhɑ.ɣuz/", &["/ˈhɑ.ɣuz/"], &opts)
        .unwrap();
    assert_eq!(haguz.ipa.as_deref(), Some("ˈxɑ.ɣuz"));

    let kram = p
        .spoken_from_wiktionary(
            "gem-pro",
            "*kramjaną",
            "/ˈkram.jɑ.nɑ̃/",
            &["/ˈkram.jɑ.nɑ̃/"],
            &opts,
        )
        .unwrap();
    assert_eq!(kram.ipa.as_deref(), Some("ˈkrɑm.jɑ.nɑ̃"));

    // Non-sound marks (brackets, hyphens, digits) are stripped from spoken forms.
    let jan = p
        .spoken_from_wiktionary("gem-pro", "-janą", "/(i).jɑ.nɑ̃/", &["/(i).jɑ.nɑ̃/"], &opts)
        .unwrap();
    assert_eq!(jan.ipa.as_deref(), Some("i.jɑ.nɑ̃"));

    let lauh = p
        .spoken_from_wiktionary(
            "got",
            "lauhmuni",
            "/ˈlɔ(ː)h.mu.ni/",
            &["/ˈlɔ(ː)h.mu.ni/"],
            &opts,
        )
        .unwrap();
    assert_eq!(lauh.ipa.as_deref(), Some("ˈlɔːh.mu.ni"));
}
