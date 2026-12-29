//! Error types for the Wurda Pronounce engine.

use std::fmt;

use wurda_alphabet::{AlphabetError, Span};

/// Runtime error returned by the Pronounce engine.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum PronounceError {
    /// Requested language code does not exist in the loaded rule pack.
    UnknownLanguage {
        /// Unknown language identifier.
        id: String,
    },
    /// Nothing remains to pronounce after stripping whitespace.
    EmptyInput,
    /// Input exceeds a configured safety limit.
    InputTooLong {
        /// Name of the bounded input field.
        field: String,
        /// Maximum permitted length.
        limit: usize,
    },
    /// Character cannot be segmented by the underlying phonology profile.
    UnmappedInput {
        /// Offending input character.
        character: char,
        /// Byte span of the character in the input.
        span: Span,
    },
    /// Rule pack binary failed magic, version, hash, decode, or integrity checks.
    RulePack {
        /// Human-readable description naming the offending field.
        detail: String,
    },
    /// Underlying Alphabet engine error.
    Alphabet(String),
}

impl PronounceError {
    /// Returns the stable machine-readable error code.
    pub const fn code(&self) -> &'static str {
        match self {
            Self::UnknownLanguage { .. } => "unknown_language",
            Self::EmptyInput => "empty_input",
            Self::InputTooLong { .. } => "input_too_long",
            Self::UnmappedInput { .. } => "unmapped_input",
            Self::RulePack { .. } => "rule_pack",
            Self::Alphabet(_) => "alphabet",
        }
    }
}

impl From<AlphabetError> for PronounceError {
    fn from(err: AlphabetError) -> Self {
        match err {
            AlphabetError::EmptyInput => Self::EmptyInput,
            AlphabetError::InputTooLong { field, limit } => Self::InputTooLong { field, limit },
            AlphabetError::UnmappedInput { character, span } => {
                Self::UnmappedInput { character, span }
            }
            other => Self::Alphabet(other.to_string()),
        }
    }
}

impl fmt::Display for PronounceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownLanguage { id } => {
                write!(f, "unknown_language: language '{id}' not found")
            }
            Self::EmptyInput => write!(f, "empty_input: nothing to pronounce"),
            Self::InputTooLong { field, limit } => {
                write!(f, "input_too_long: field '{field}' exceeds limit {limit}")
            }
            Self::UnmappedInput { character, span } => write!(
                f,
                "unmapped_input: character '{character}' at {}..{}",
                span.start, span.end
            ),
            Self::RulePack { detail } => write!(f, "rule_pack: {detail}"),
            Self::Alphabet(detail) => write!(f, "alphabet: {detail}"),
        }
    }
}

impl std::error::Error for PronounceError {}
