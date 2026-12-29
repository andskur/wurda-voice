//! Voice pack manifest and asset loader.
//!
//! Supports loading the full-precision FP32 reference pack as well as optional
//! half-precision (`f16`) pool and vocoder overrides for A/B comparison.

use std::fs;
use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::error::SpeakError;
use crate::ipa::TokenInventory;

/// Sample rate produced by Kokoro 82M 1.0.
pub const KOKORO_SAMPLE_RATE: u32 = 24_000;
/// Final output sample rate produced by the kNN-VC HiFi-GAN vocoder.
pub const OUTPUT_SAMPLE_RATE: u32 = 16_000;
/// Width of the single-voice Kokoro style embedding table (`[510, 256]`).
pub const STYLE_DIM: usize = 256;
/// Number of length-indexed style rows in `em_alex.bin`.
pub const STYLE_ROWS: usize = 510;
/// Width of each WavLM layer-6 feature frame.
pub const FEATURE_DIM: usize = 1024;

/// Subset of `manifest.json` required at runtime.
#[derive(Debug, Clone, Deserialize)]
pub struct VoicePackManifest {
    /// Manifest format version (must be 1).
    pub format_version: u32,
    /// Pack release identifier.
    pub pack_version: String,
    /// Logical voice identifier (e.g. `"free-man-2"`).
    pub voice_id: String,
    /// Reference pool dimensions.
    pub pool: PoolMeta,
    /// File entries in the pack.
    pub files: Vec<ManifestFile>,
}

/// Dimensions and dtype of the speaker reference feature pool.
#[derive(Debug, Clone, Deserialize)]
pub struct PoolMeta {
    /// Number of feature frames.
    pub rows: usize,
    /// Feature dimensionality (1024 for WavLM layer 6).
    pub cols: usize,
    /// `"float32"` or `"float16"`.
    pub dtype: String,
}

/// Single file entry in `manifest.json`.
#[derive(Debug, Clone, Deserialize)]
pub struct ManifestFile {
    /// Logical asset name (`kokoro_d.onnx`, `wavlm_enc6.onnx`, etc.).
    pub name: String,
    /// Relative path inside the pack root directory.
    pub path: String,
    /// Expected byte size.
    pub size: u64,
    /// Expected SHA-256 hex digest.
    pub sha256: String,
    /// Upstream licence identifier.
    pub licence: String,
}

/// Optional overrides for testing reduced-precision pool or vocoder files.
#[derive(Debug, Clone, Default)]
pub struct PackOverrides {
    /// Alternative path to the HiFi-GAN vocoder ONNX file (e.g. `hifigan_vocoder_f16.onnx`).
    pub vocoder_path: Option<PathBuf>,
    /// Alternative path to the reference feature pool (`float16` or `float32`).
    pub pool_path: Option<PathBuf>,
    /// Whether `pool_path` stores IEEE 754 binary16 values (`true`) or float32 (`false`).
    pub pool_is_f16: bool,
}

/// Resolved paths and preloaded lightweight tables for a voice pack.
#[derive(Debug, Clone)]
pub struct LoadedPackMeta {
    /// Pack manifest.
    pub manifest: VoicePackManifest,
    /// Kokoro ONNX path.
    pub kokoro_onnx: PathBuf,
    /// WavLM 6-layer encoder ONNX path.
    pub wavlm_onnx: PathBuf,
    /// HiFi-GAN vocoder ONNX path.
    pub vocoder_onnx: PathBuf,
    /// Kokoro token vocabulary.
    pub tokens: TokenInventory,
    /// Single-voice Kokoro style matrix (`STYLE_ROWS * STYLE_DIM` f32 values).
    pub style_table: Vec<f32>,
    /// Row-major L2-normalized reference pool (`rows * FEATURE_DIM` f32 values).
    pub pool_norm: Vec<f32>,
    /// Raw reference pool values (`rows * FEATURE_DIM` f32 values) used for blending.
    pub pool_raw: Vec<f32>,
    /// Number of feature frames in the pool.
    pub pool_rows: usize,
}

impl LoadedPackMeta {
    /// Load manifest metadata, tokens, style table, and speaker feature pool from `pack_dir`.
    pub fn load(pack_dir: &Path, overrides: &PackOverrides) -> Result<Self, SpeakError> {
        let manifest_path = pack_dir.join("manifest.json");
        let manifest_text = fs::read_to_string(&manifest_path)?;
        let manifest: VoicePackManifest = serde_json::from_str(&manifest_text)
            .map_err(|e| SpeakError::InvalidPack(format!("manifest.json parse error: {e}")))?;
        if manifest.format_version != 1 {
            return Err(SpeakError::InvalidPack(format!(
                "unsupported manifest format_version {}",
                manifest.format_version
            )));
        }
        if manifest.pool.cols != FEATURE_DIM {
            return Err(SpeakError::InvalidPack(format!(
                "expected pool cols {FEATURE_DIM}, got {}",
                manifest.pool.cols
            )));
        }

        let file_path = |name: &str| -> Result<PathBuf, SpeakError> {
            let entry = manifest
                .files
                .iter()
                .find(|f| f.name == name)
                .ok_or_else(|| {
                    SpeakError::InvalidPack(format!("missing {name} entry in manifest.json"))
                })?;
            Ok(pack_dir.join(&entry.path))
        };

        let kokoro_onnx = file_path("kokoro_d.onnx")?;
        let wavlm_onnx = file_path("wavlm_enc6.onnx")?;
        let vocoder_onnx = match &overrides.vocoder_path {
            Some(p) => p.clone(),
            None => file_path("hifigan_vocoder.onnx")?,
        };
        let tokens_path = file_path("kokoro_tokens.txt")?;
        let style_path = file_path("em_alex.bin")?;

        let tokens = TokenInventory::from_text(&fs::read_to_string(&tokens_path)?)?;

        let style_bytes = fs::read(&style_path)?;
        let expected_style_bytes = STYLE_ROWS * STYLE_DIM * 4;
        if style_bytes.len() != expected_style_bytes {
            return Err(SpeakError::InvalidPack(format!(
                "em_alex.bin size {} != expected {expected_style_bytes}",
                style_bytes.len()
            )));
        }
        let style_table: Vec<f32> = style_bytes
            .as_chunks::<4>()
            .0
            .iter()
            .map(|b| f32::from_le_bytes(*b))
            .collect();

        let (pool_path, is_f16) = match &overrides.pool_path {
            Some(p) => (p.clone(), overrides.pool_is_f16),
            None => (
                file_path("thorsten_pool.bin")?,
                manifest.pool.dtype == "float16",
            ),
        };
        let pool_raw = read_pool(&pool_path, manifest.pool.rows, FEATURE_DIM, is_f16)?;
        let pool_norm = l2_normalize_rows(&pool_raw, FEATURE_DIM);

        Ok(Self {
            pool_rows: manifest.pool.rows,
            manifest,
            kokoro_onnx,
            wavlm_onnx,
            vocoder_onnx,
            tokens,
            style_table,
            pool_norm,
            pool_raw,
        })
    }
}

fn read_pool(path: &Path, rows: usize, cols: usize, is_f16: bool) -> Result<Vec<f32>, SpeakError> {
    let bytes = fs::read(path)?;
    let count = rows
        .checked_mul(cols)
        .ok_or_else(|| SpeakError::InvalidPack("pool dimensions overflow".to_owned()))?;
    let expected_bytes = if is_f16 { count * 2 } else { count * 4 };
    if bytes.len() != expected_bytes {
        return Err(SpeakError::InvalidPack(format!(
            "pool {} size {} != expected {expected_bytes}",
            path.display(),
            bytes.len()
        )));
    }
    if is_f16 {
        Ok(bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|b| f16_to_f32(u16::from_le_bytes(*b)))
            .collect())
    } else {
        Ok(bytes
            .as_chunks::<4>()
            .0
            .iter()
            .map(|b| f32::from_le_bytes(*b))
            .collect())
    }
}

/// Convert IEEE 754 binary16 bits to `f32` (pure safe Rust, no extra dep).
pub(crate) fn f16_to_f32(bits: u16) -> f32 {
    let sign = ((bits >> 15) as u32) << 31;
    let exp = (bits >> 10) & 0x1f;
    let mant = (bits & 0x03ff) as u32;
    let out_bits = if exp == 0 {
        if mant == 0 {
            sign
        } else {
            // Subnormal binary16
            let mut m = mant;
            let mut e = -14i32;
            while (m & 0x0400) == 0 {
                m <<= 1;
                e -= 1;
            }
            m &= 0x03ff;
            sign | (((e + 127) as u32) << 23) | (m << 13)
        }
    } else if exp == 0x1f {
        sign | 0x7f80_0000 | (mant << 13)
    } else {
        let e = (exp as i32 - 15 + 127) as u32;
        sign | (e << 23) | (mant << 13)
    };
    f32::from_bits(out_bits)
}

pub(crate) fn l2_normalize_rows(data: &[f32], cols: usize) -> Vec<f32> {
    let mut out = Vec::with_capacity(data.len());
    for row in data.chunks_exact(cols) {
        let sum_sq: f64 = row.iter().map(|&v| (v as f64) * (v as f64)).sum();
        let inv = if sum_sq > 0.0 {
            (1.0 / sum_sq.sqrt()) as f32
        } else {
            0.0
        };
        out.extend(row.iter().map(|&v| v * inv));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn f16_conversion_matches_known_values() {
        assert_eq!(f16_to_f32(0x0000), 0.0);
        assert_eq!(f16_to_f32(0x3c00), 1.0);
        assert_eq!(f16_to_f32(0xbc00), -1.0);
        assert_eq!(f16_to_f32(0x3800), 0.5);
        assert_eq!(f16_to_f32(0x4000), 2.0);
    }
}
