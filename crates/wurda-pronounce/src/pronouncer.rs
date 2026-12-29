//! Core immutable `Pronouncer` handle and public result types.

use std::sync::OnceLock;

use serde::{Deserialize, Serialize};
use wurda_alphabet::{Alphabet, Span};

use crate::engine::pronounce_single_word;
use crate::error::PronounceError;
use crate::model::{RulePackPayload, SourceDef, WordClass};
use crate::rulepack::{decode_rule_pack, validate_payload_against_alphabet};
use crate::spoken::derive_spoken;

/// Embedded compiled `WURDAVP\0` rule pack bytes included at build time.
pub const BUILTIN_RULE_PACK: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/builtin.wurda-vp"));

/// Maximum raw UTF-8 byte length accepted for a single word.
pub const MAX_WORD_RAW_BYTES: usize = 1024;

/// Maximum raw UTF-8 byte length accepted for a multi-word text.
pub const MAX_TEXT_RAW_BYTES: usize = 8192;

/// Maximum number of words accepted in a single text call.
pub const MAX_TEXT_WORDS: usize = 128;

/// Maximum raw UTF-8 byte length accepted for a Wiktionary IPA input string.
pub const MAX_SPOKEN_IPA_BYTES: usize = 1024;

/// Maximum number of variant IPA strings accepted by `spoken_from_wiktionary`.
pub const MAX_SPOKEN_VARIANTS: usize = 64;

static BUILTIN_PRONOUNCER: OnceLock<Pronouncer> = OnceLock::new();

/// Provenance label attached to every pronunciation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PronunciationLabel {
    /// Reconstructed pronunciation; no recordings of these languages exist.
    Reconstructed,
}

impl PronunciationLabel {
    /// Returns the display string `"reconstructed"`.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Reconstructed => "reconstructed",
        }
    }
}

/// Processing stage recorded in a pronunciation trace step.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PronounceStage {
    /// Segmentation via `wurda-alphabet`.
    Segment,
    /// Contextual sound rule.
    Sound,
    /// Syllabic consonant or syllabification step.
    Syllable,
    /// Stress assignment step.
    Stress,
    /// Refusal rule explaining why no answer was produced.
    Refuse,
}

/// Single step in a deterministic pronunciation trace.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PronounceTraceStep {
    /// Stage in which the step occurred.
    pub stage: PronounceStage,
    /// Identifier of the rule that fired.
    pub rule: String,
    /// Plain short English explanation of the rule.
    pub note: String,
    /// Representation before the rule fired.
    pub before: String,
    /// Representation after the rule fired.
    pub after: String,
    /// Byte span in the caller's original input.
    #[serde(with = "span_serde")]
    pub span: Span,
    /// Registered source IDs cited by this rule.
    pub sources: Vec<String>,
}

/// Stress level assigned to a syllable.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StressLevel {
    /// Unstressed syllable.
    Unstressed,
    /// Secondary stress (`ˌ`).
    Secondary,
    /// Primary stress (`ˈ`).
    Primary,
}

/// Single syllable emitted by Stage 2 and annotated by Stage 3.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Syllable {
    /// IPA text of the syllable without stress markers.
    pub ipa: String,
    /// Assigned stress level.
    pub stress: StressLevel,
    /// Byte span in the caller's original input.
    #[serde(with = "span_serde")]
    pub span: Span,
}

/// Successful pronunciation for a single word.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PronouncedWord {
    /// Original input word.
    pub input: String,
    /// Language code used.
    pub language: String,
    /// Phonetic spelling (IPA) without surrounding slashes.
    pub ipa: String,
    /// Always `PronunciationLabel::Reconstructed`.
    pub label: PronunciationLabel,
    /// Syllables in order with stress levels and spans.
    pub syllables: Vec<Syllable>,
    /// Ordered trace of rules applied.
    pub trace: Vec<PronounceTraceStep>,
}

impl PronouncedWord {
    /// Returns the IPA string wrapped in slashes (for example `"/ˈulvr̩/"`).
    pub fn slashed(&self) -> String {
        format!("/{}/", self.ipa)
    }
}

/// Refusal result when the spelling does not decide a word's pronunciation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UndecidedWord {
    /// Original input word.
    pub input: String,
    /// Language code used.
    pub language: String,
    /// Identifier of the refusal rule that fired.
    pub rule: String,
    /// Plain-English reason why no pronunciation was returned.
    pub reason: String,
    /// Byte span in the input word where the ambiguity was detected.
    #[serde(with = "opt_span_serde")]
    pub span: Option<Span>,
    /// Registered source IDs cited by the refusal rule.
    pub sources: Vec<String>,
    /// Trace steps leading up to refusal.
    pub trace: Vec<PronounceTraceStep>,
}

/// Optional metadata passed by callers to disambiguate spelling-only rules.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PronounceOptions {
    /// Broad word class (used by verbal prefix stress rules).
    #[serde(default)]
    pub word_class: Option<WordClass>,
    /// True when the input comes from an undotted Old English source such as Clark Hall.
    #[serde(default)]
    pub undotted_orthography: bool,
}

/// Origin of a spoken-form IPA string produced for speech synthesis.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SpokenOrigin {
    /// Generated directly from the language's pronunciation rules.
    Rules,
    /// Generated from the language's settled convention rules (for example Old Norse c. 1200).
    RulesSettledConvention,
    /// Taken from Wiktionary's bracketed phonetic variant `[...]`.
    WiktionaryPhonetic,
    /// Derived by applying the language's allophone rules to Wiktionary's broad IPA.
    WiktionaryAllophones,
}

/// Single spoken-form IPA result intended for speech synthesis.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpokenPronunciation {
    /// Original input word.
    pub input: String,
    /// Language code used.
    pub language: String,
    /// Spoken phonetic spelling without surrounding slashes or brackets, or `None` if undecided.
    pub ipa: Option<String>,
    /// Always `PronunciationLabel::Reconstructed`.
    pub label: PronunciationLabel,
    /// How the spoken form was obtained.
    pub origin: SpokenOrigin,
    /// Trace steps recording how the spoken form was produced.
    pub trace: Vec<PronounceTraceStep>,
}

/// Result of pronouncing a single word.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WordPronunciation {
    /// Word was pronounced by rule.
    Pronounced(PronouncedWord),
    /// Spelling did not decide the pronunciation; no guess was made.
    Undecided(UndecidedWord),
}

/// Result of pronouncing a word or multi-word line.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TextPronunciation {
    /// Original input text.
    pub input: String,
    /// Language code used.
    pub language: String,
    /// Always `PronunciationLabel::Reconstructed`.
    pub label: PronunciationLabel,
    /// Full IPA string without slashes when every word succeeded; `None` if any word was undecided.
    pub ipa: Option<String>,
    /// Per-word results in input order.
    pub words: Vec<WordPronunciation>,
    /// Words that received no answer.
    pub undecided: Vec<UndecidedWord>,
}

/// Immutable, thread-safe pronunciation engine loaded from a verified `WURDAVP\0` rule pack.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pronouncer {
    format_major: u16,
    format_minor: u16,
    content_version: String,
    payload: RulePackPayload,
    alphabet: Alphabet,
}

impl Pronouncer {
    /// Returns the compiled-in pronunciation rule pack decoded once for the process.
    ///
    /// # Panics
    ///
    /// Panics only if the embedded rule pack fails integrity checks. `build.rs`
    /// verifies the embedded pack at compile time.
    pub fn builtin() -> &'static Self {
        BUILTIN_PRONOUNCER.get_or_init(|| {
            match Self::from_rule_pack(BUILTIN_RULE_PACK, Alphabet::builtin().clone()) {
                Ok(p) => p,
                Err(err) => panic!("built-in pronunciation rule pack failed to decode: {err}"),
            }
        })
    }

    /// Loads and verifies a `WURDAVP\0` rule pack paired with an `Alphabet` handle.
    pub fn from_rule_pack(bytes: &[u8], alphabet: Alphabet) -> Result<Self, PronounceError> {
        let decoded = decode_rule_pack(bytes)?;
        validate_payload_against_alphabet(&decoded.payload, &alphabet)?;
        Ok(Self {
            format_major: decoded.format_major,
            format_minor: decoded.format_minor,
            content_version: decoded.content_version,
            payload: decoded.payload,
            alphabet,
        })
    }

    /// Returns the content version string of the loaded rule pack.
    pub fn rule_pack_version(&self) -> &str {
        &self.content_version
    }

    /// Returns the binary rule pack `(major, minor)` format version.
    pub const fn format_version(&self) -> (u16, u16) {
        (self.format_major, self.format_minor)
    }

    /// Lists all supported language codes in sorted deterministic order.
    pub fn languages(&self) -> Vec<&str> {
        self.payload
            .languages
            .iter()
            .map(|l| l.language.as_str())
            .collect()
    }

    /// Lists all registered bibliographic sources.
    pub fn sources(&self) -> &[SourceDef] {
        &self.payload.sources
    }

    /// Pronounces a single word in `language` with default (empty) options.
    pub fn pronounce_word(
        &self,
        language: &str,
        word: &str,
    ) -> Result<WordPronunciation, PronounceError> {
        self.pronounce_word_with_options(language, word, &PronounceOptions::default())
    }

    /// Pronounces a single word in `language` using optional word-class and orthography hints.
    pub fn pronounce_word_with_options(
        &self,
        language: &str,
        word: &str,
        options: &PronounceOptions,
    ) -> Result<WordPronunciation, PronounceError> {
        if word.len() > MAX_WORD_RAW_BYTES {
            return Err(PronounceError::InputTooLong {
                field: "word".to_owned(),
                limit: MAX_WORD_RAW_BYTES,
            });
        }
        let lead = word.len() - word.trim_start().len();
        let trimmed = word.trim();
        if trimmed.is_empty() {
            return Err(PronounceError::EmptyInput);
        }
        let lang = self
            .payload
            .languages
            .iter()
            .find(|l| l.language == language)
            .ok_or_else(|| PronounceError::UnknownLanguage {
                id: language.to_owned(),
            })?;
        pronounce_single_word(&self.alphabet, lang, word, trimmed, lead, options)
    }

    /// Derives the single spoken form for a word that also has a Wiktionary IPA entry.
    pub fn spoken_from_wiktionary(
        &self,
        language: &str,
        word: &str,
        primary_ipa: &str,
        variants: &[&str],
        options: &PronounceOptions,
    ) -> Result<SpokenPronunciation, PronounceError> {
        if word.len() > MAX_WORD_RAW_BYTES {
            return Err(PronounceError::InputTooLong {
                field: "word".to_owned(),
                limit: MAX_WORD_RAW_BYTES,
            });
        }
        if primary_ipa.len() > MAX_SPOKEN_IPA_BYTES {
            return Err(PronounceError::InputTooLong {
                field: "primary_ipa".to_owned(),
                limit: MAX_SPOKEN_IPA_BYTES,
            });
        }
        if variants.len() > MAX_SPOKEN_VARIANTS {
            return Err(PronounceError::InputTooLong {
                field: "variants".to_owned(),
                limit: MAX_SPOKEN_VARIANTS,
            });
        }
        for v in variants {
            if v.len() > MAX_SPOKEN_IPA_BYTES {
                return Err(PronounceError::InputTooLong {
                    field: "variant_ipa".to_owned(),
                    limit: MAX_SPOKEN_IPA_BYTES,
                });
            }
        }
        if !self
            .payload
            .languages
            .iter()
            .any(|l| l.language == language)
        {
            return Err(PronounceError::UnknownLanguage {
                id: language.to_owned(),
            });
        }
        derive_spoken(self, language, word, primary_ipa, variants, options)
    }

    /// Pronounces a word or multi-word line in `language`, keeping punctuation pauses.
    pub fn pronounce_text(
        &self,
        language: &str,
        text: &str,
    ) -> Result<TextPronunciation, PronounceError> {
        if text.len() > MAX_TEXT_RAW_BYTES {
            return Err(PronounceError::InputTooLong {
                field: "text".to_owned(),
                limit: MAX_TEXT_RAW_BYTES,
            });
        }
        let lang = self
            .payload
            .languages
            .iter()
            .find(|l| l.language == language)
            .ok_or_else(|| PronounceError::UnknownLanguage {
                id: language.to_owned(),
            })?;

        let tokens = tokenize_text(text);
        let word_count = tokens
            .iter()
            .filter(|t| matches!(t, Token::Word(..)))
            .count();
        if word_count == 0 {
            return Err(PronounceError::EmptyInput);
        }
        if word_count > MAX_TEXT_WORDS {
            return Err(PronounceError::InputTooLong {
                field: "words".to_owned(),
                limit: MAX_TEXT_WORDS,
            });
        }

        let mut words = Vec::with_capacity(word_count);
        let mut undecided = Vec::new();
        let mut joined = String::new();
        let mut all_pronounced = true;
        let mut need_space = false;

        for tok in tokens {
            match tok {
                Token::Punct(p) => {
                    joined.push_str(p);
                }
                Token::Word(offset, w) => {
                    if need_space {
                        joined.push(' ');
                    }
                    let mut res = pronounce_single_word(
                        &self.alphabet,
                        lang,
                        text,
                        w,
                        offset,
                        &PronounceOptions::default(),
                    )?;
                    match &mut res {
                        WordPronunciation::Pronounced(pw) => {
                            pw.input = w.to_owned();
                            joined.push_str(&pw.ipa);
                        }
                        WordPronunciation::Undecided(uw) => {
                            uw.input = w.to_owned();
                            all_pronounced = false;
                            undecided.push(uw.clone());
                        }
                    }
                    words.push(res);
                    need_space = true;
                }
            }
        }

        Ok(TextPronunciation {
            input: text.to_owned(),
            language: lang.language.clone(),
            label: PronunciationLabel::Reconstructed,
            ipa: all_pronounced.then_some(joined),
            words,
            undecided,
        })
    }
}

enum Token<'a> {
    Word(usize, &'a str),
    Punct(&'a str),
}

fn is_pause_punct(ch: char) -> bool {
    matches!(ch, ',' | ';' | ':' | '.' | '!' | '?')
}

fn tokenize_text(text: &str) -> Vec<Token<'_>> {
    let mut tokens = Vec::new();
    let mut idx = 0usize;
    let bytes = text.as_bytes();
    while idx < bytes.len() {
        let ch = text[idx..].chars().next().expect("valid utf8");
        if ch.is_whitespace() {
            idx += ch.len_utf8();
            continue;
        }
        let raw_start = idx;
        while idx < bytes.len() {
            let c = text[idx..].chars().next().expect("valid utf8");
            if c.is_whitespace() {
                break;
            }
            idx += c.len_utf8();
        }
        let raw = &text[raw_start..idx];
        let mut start = 0usize;
        for (rel, c) in raw.char_indices() {
            if is_pause_punct(c) {
                if rel > start {
                    tokens.push(Token::Word(raw_start + start, &raw[start..rel]));
                }
                let end = rel + c.len_utf8();
                tokens.push(Token::Punct(&raw[rel..end]));
                start = end;
            }
        }
        if start < raw.len() {
            tokens.push(Token::Word(raw_start + start, &raw[start..]));
        }
    }
    tokens
}

mod span_serde {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};
    use wurda_alphabet::Span;

    #[derive(Serialize, Deserialize)]
    struct SpanRepr {
        start: usize,
        end: usize,
    }

    pub fn serialize<S: Serializer>(span: &Span, serializer: S) -> Result<S::Ok, S::Error> {
        SpanRepr {
            start: span.start,
            end: span.end,
        }
        .serialize(serializer)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Span, D::Error> {
        let repr = SpanRepr::deserialize(deserializer)?;
        Ok(Span::new(repr.start, repr.end))
    }
}

mod opt_span_serde {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};
    use wurda_alphabet::Span;

    #[derive(Serialize, Deserialize)]
    struct SpanRepr {
        start: usize,
        end: usize,
    }

    pub fn serialize<S: Serializer>(span: &Option<Span>, serializer: S) -> Result<S::Ok, S::Error> {
        span.map(|s| SpanRepr {
            start: s.start,
            end: s.end,
        })
        .serialize(serializer)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Option<Span>, D::Error> {
        let repr = Option::<SpanRepr>::deserialize(deserializer)?;
        Ok(repr.map(|s| Span::new(s.start, s.end)))
    }
}
