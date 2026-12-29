#![forbid(unsafe_code)]
#![warn(missing_docs)]

//! Wurda Pronounce engine crate.

mod engine;
pub mod error;
pub mod model;
mod pronouncer;
pub mod rulepack;
mod spoken;

#[cfg(feature = "authoring")]
pub mod authoring;

pub use error::PronounceError;
pub use model::{
    ContextBoundary, ContextPattern, DATA_FORMAT_VERSION, DefaultIpaEntry, DefaultsConfig,
    InputSubstitution, LanguagePronounceFile, PackMetadataFile, ReplacementSegment,
    RulePackPayload, SegmentPattern, SoundRule, SoundRuleAction, SourceDef, SourcesFile,
    StressConfig, SyllabicConsonantRule, SyllablesConfig, UnstressedPrefixRule, WordClass,
    WordGuard,
};
pub use pronouncer::{
    BUILTIN_RULE_PACK, MAX_TEXT_RAW_BYTES, MAX_TEXT_WORDS, MAX_WORD_RAW_BYTES, PronounceOptions,
    PronounceStage, PronounceTraceStep, PronouncedWord, Pronouncer, PronunciationLabel,
    SpokenOrigin, SpokenPronunciation, StressLevel, Syllable, TextPronunciation, UndecidedWord,
    WordPronunciation,
};
pub use rulepack::{
    DecodedRulePack, MAX_CONTENT_VERSION_LEN, MAX_RULE_PACK_PAYLOAD_BYTES, RULE_PACK_FORMAT_MAJOR,
    RULE_PACK_FORMAT_MINOR, RULE_PACK_MAGIC, decode_rule_pack,
};

/// Returns the crate version string.
pub const fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

#[cfg(test)]
mod tests {
    use super::{Pronouncer, version};

    #[test]
    fn version_is_non_empty() {
        assert!(!version().is_empty());
    }

    #[test]
    fn pronouncer_is_send_and_sync() {
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<Pronouncer>();
    }
}
