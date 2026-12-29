use wurda_pronounce::{Pronouncer, PronunciationLabel, WordPronunciation};

fn assert_ipa(lang: &str, word: &str, expected: &str) {
    let p = Pronouncer::builtin();
    let res = p.pronounce_word(lang, word).expect("pronounce ok");
    let WordPronunciation::Pronounced(pw) = res else {
        panic!("{lang} {word}: expected /{expected}/, got {res:?}");
    };
    assert_eq!(pw.label, PronunciationLabel::Reconstructed);
    assert_eq!(pw.ipa, expected, "{lang} {word}");
}

fn assert_undecided(lang: &str, word: &str, expected_rule: &str) {
    let p = Pronouncer::builtin();
    let res = p.pronounce_word(lang, word).expect("pronounce ok");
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
}

#[test]
fn old_norse_settled_choices_and_rules() {
    assert_ipa("non", "ulfr", "ˈulvr̩");
    assert_ipa("non", "álfr", "ˈaːlvr̩");
    assert_ipa("non", "frændr", "ˈfrɛndr̩");
    assert_ipa("non", "afl", "ˈavl̩");
    assert_ipa("non", "varg", "varɡ");
    assert_ipa("non", "saga", "ˈsaɣa");
    assert_ipa("non", "anza", "ˈantsa");
    assert_ipa("non", "dýr", "dyːr");
    assert_ipa("non", "deyr", "deyr");
    assert_ipa("non", "deyja", "ˈdeyja");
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
}

#[test]
fn old_frisian_macroned_and_refused_unmacroned() {
    assert_ipa("ofs", "thū", "θuː");
    assert_ipa("ofs", "āga", "ˈaː.ɣa");
    assert_ipa("ofs", "āthem", "ˈaː.ðem");
    assert_ipa("ofs", "skelda", "ˈskel.da");
    assert_undecided("ofs", "fara", "ofs.unmarked-vowel-length");
    assert_undecided("ofs", "nama", "ofs.unmarked-vowel-length");
}
