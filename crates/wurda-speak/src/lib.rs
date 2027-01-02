//! Offline speech synthesis from IPA for Wurda.
//!
//! Takes IPA strings only and knows nothing about historical languages or spellings.
//! Synthesizes mono 16 kHz audio via Kokoro 82M 1.0 + kNN-VC (`thor5`).

#![forbid(unsafe_code)]
#![warn(missing_docs)]

mod engine;
mod error;
mod ipa;
mod pack;
mod resample;
mod wav;

pub use engine::{
    DEFAULT_CARRIER_PREFIX, DEFAULT_CARRIER_SUFFIX, DebugTrace, SpeakSettings, SpeechEngine,
    StageTimings, SynthesizedAudio,
};
pub use error::SpeakError;
pub use ipa::{
    TokenInventory, ensure_primary_stress, normalize_ipa_for_kokoro, relocate_stress_before_vowel,
};
pub use pack::{
    FEATURE_DIM, FileOverride, FileStamp, KOKORO_SAMPLE_RATE, LoadedPackMeta, ManifestFile,
    OUTPUT_SAMPLE_RATE, PackOverrides, PackVerification, PackVerificationRecord, PoolMeta,
    STYLE_DIM, STYLE_ROWS, SpeakerInfo, VoicePackManifest, manifest_sha256, verify_pack_files_full,
};
pub use resample::resample_24k_to_16k;
pub use wav::{encode_wav_i16, write_wav_i16};

/// Crate version.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_is_non_empty() {
        assert!(!VERSION.is_empty());
    }
}
