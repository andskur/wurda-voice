//! Error types for `wurda-speak`.

use thiserror::Error;

/// Errors returned while loading a voice pack or synthesizing audio from IPA.
#[derive(Debug, Error)]
pub enum SpeakError {
    /// The input IPA string contains a symbol outside the voice model's known inventory.
    #[error("unsupported IPA symbol '{symbol}' at byte {index} (not in voice token inventory)")]
    UnsupportedSymbol {
        /// The unmapped symbol or character.
        symbol: String,
        /// Byte offset inside the input IPA string.
        index: usize,
    },

    /// The input IPA string was empty or contained no speakable tokens.
    #[error("empty IPA input")]
    EmptyInput,

    /// An I/O error occurred while reading a voice pack or writing audio.
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    /// Voice pack manifest or metadata is invalid.
    #[error("invalid voice pack: {0}")]
    InvalidPack(String),

    /// The underlying ONNX runtime returned an error.
    #[error("inference error: {0}")]
    Inference(String),

    /// The generated waveform was empty or contained non-finite samples.
    #[error("synthesis produced invalid audio: {0}")]
    InvalidAudio(String),
}
