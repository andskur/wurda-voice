#![forbid(unsafe_code)]
#![warn(missing_docs)]

//! Offline speech synthesis from phonetic spelling (IPA) for Wurda.
//!
//! This crate is currently a scaffold. The synthesis runtime, voice pack loader,
//! and WAV encoder will be implemented in a separate change. It knows nothing
//! about languages or spelling.

use std::fmt;

/// Error returned by the offline speech synthesis engine.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum SpeakError {
    /// Speech synthesis is not yet implemented in this scaffold version.
    NotImplemented,
}

impl fmt::Display for SpeakError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotImplemented => {
                write!(
                    f,
                    "not_implemented: offline speech synthesis is not yet available"
                )
            }
        }
    }
}

impl std::error::Error for SpeakError {}

/// Mono floating-point audio samples paired with their sample rate in Hertz.
#[derive(Debug, Clone, PartialEq)]
pub struct AudioBuffer {
    /// Sample rate in Hertz (for example `16000`).
    pub sample_rate_hz: u32,
    /// Mono PCM samples normalised to `-1.0..=1.0`.
    pub samples: Vec<f32>,
}

/// Returns the crate version string.
pub const fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

#[cfg(test)]
mod tests {
    use super::version;

    #[test]
    fn version_is_non_empty() {
        assert!(!version().is_empty());
    }
}
