//! Minimal deterministic mono 16-bit PCM WAV writer (no external deps).

use std::fs;
use std::path::Path;

use crate::error::SpeakError;

/// Encode mono floating-point samples (`-1.0..=1.0`) as a 16-bit PCM WAV byte buffer.
pub fn encode_wav_i16(samples: &[f32], sample_rate: u32) -> Result<Vec<u8>, SpeakError> {
    if samples.is_empty() {
        return Err(SpeakError::InvalidAudio(
            "cannot encode empty waveform".to_owned(),
        ));
    }
    let len_u32 = u32::try_from(samples.len())
        .map_err(|_| SpeakError::InvalidAudio("waveform exceeds WAV size limit".to_owned()))?;
    let data_bytes = len_u32
        .checked_mul(2)
        .ok_or_else(|| SpeakError::InvalidAudio("waveform exceeds WAV size limit".to_owned()))?;
    let riff_size = 36u32
        .checked_add(data_bytes)
        .ok_or_else(|| SpeakError::InvalidAudio("waveform exceeds WAV size limit".to_owned()))?;

    let mut out = Vec::with_capacity(44 + data_bytes as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&riff_size.to_le_bytes());
    out.extend_from_slice(b"WAVE");

    // fmt chunk
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes()); // PCM chunk size
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM format
    out.extend_from_slice(&1u16.to_le_bytes()); // mono
    out.extend_from_slice(&sample_rate.to_le_bytes());
    let byte_rate = sample_rate * 2;
    out.extend_from_slice(&byte_rate.to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes()); // block align
    out.extend_from_slice(&16u16.to_le_bytes()); // bits per sample

    // data chunk
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_bytes.to_le_bytes());
    for &s in samples {
        if !s.is_finite() {
            return Err(SpeakError::InvalidAudio(
                "non-finite sample value".to_owned(),
            ));
        }
        let clamped = s.clamp(-1.0, 1.0);
        let q = (clamped * 32767.0).round() as i16;
        out.extend_from_slice(&q.to_le_bytes());
    }
    Ok(out)
}

/// Write mono floating-point samples as a 16-bit PCM WAV file.
pub fn write_wav_i16(path: &Path, samples: &[f32], sample_rate: u32) -> Result<(), SpeakError> {
    let bytes = encode_wav_i16(samples, sample_rate)?;
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, bytes)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_valid_mono_16bit_wav_with_rounding() {
        let wav = encode_wav_i16(&[0.0, 0.5, -0.5, 1.0, -1.0], 16_000).unwrap();
        assert_eq!(&wav[0..4], b"RIFF");
        assert_eq!(&wav[8..12], b"WAVE");
        assert_eq!(&wav[36..40], b"data");
        let data_len = u32::from_le_bytes(wav[40..44].try_into().unwrap());
        assert_eq!(data_len, 10);
        let s1 = i16::from_le_bytes(wav[46..48].try_into().unwrap());
        assert_eq!(s1, (0.5f32 * 32767.0).round() as i16);
        assert!(encode_wav_i16(&[], 16_000).is_err());
        assert!(encode_wav_i16(&[f32::NAN], 16_000).is_err());
    }
}
