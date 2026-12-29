//! Voice pack manifest, integrity verification, and asset loader.
//!
//! Verifies every manifest path is strictly relative and canonicalizes inside
//! `pack_dir`, checks file sizes before reading, and streams SHA-256 digests
//! before passing any file to ONNX Runtime.

use std::fs::{self, File};
use std::io::Read;
use std::path::{Component, Path, PathBuf};

use serde::Deserialize;
use sha2::{Digest, Sha256};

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
/// Upper bound on `kokoro_tokens.txt` size (1 MiB).
const MAX_TOKENS_BYTES: u64 = 1024 * 1024;
/// Upper bound on `em_alex.bin` size (2 MiB).
const MAX_STYLE_BYTES: u64 = 2 * 1024 * 1024;
/// Upper bound on speaker feature pool file size (256 MiB).
const MAX_POOL_BYTES: u64 = 256 * 1024 * 1024;

/// Subset of `manifest.json` required at runtime.
#[derive(Debug, Clone, Deserialize)]
pub struct VoicePackManifest {
    /// Manifest format version (must be 1).
    pub format_version: u32,
    /// Pack release identifier.
    pub pack_version: String,
    /// Logical voice identifier (e.g. `"free-man-2"`).
    pub voice_id: String,
    /// Expected Kokoro synthesis sample rate (must be 24000).
    pub kokoro_sample_rate: u32,
    /// Expected output sample rate (must be 16000).
    pub output_sample_rate: u32,
    /// Reference speaker credit and non-endorsement metadata.
    pub speaker: String,
    /// Machine-readable synthetic-voice notice that callers should display.
    pub notice: String,
    /// Reference pool dimensions.
    pub pool: PoolMeta,
    /// File entries in the pack.
    pub files: Vec<ManifestFile>,
}

/// Dimensions and dtype of the speaker reference feature pool.
#[derive(Debug, Clone, Deserialize)]
pub struct PoolMeta {
    /// Number of feature frames (must be >= 1).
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
    /// Expected lowercase SHA-256 hex digest.
    pub sha256: String,
    /// Upstream SPDX licence identifier.
    pub licence: String,
}

/// Optional overrides for testing reduced-precision pool or vocoder files.
#[derive(Debug, Clone, Default)]
pub struct PackOverrides {
    /// Alternative path to the HiFi-GAN vocoder ONNX file (e.g. `hifigan_vocoder_f16.onnx`).
    pub vocoder_path: Option<PathBuf>,
    /// Optional expected SHA-256 hex digest for `vocoder_path`.
    pub vocoder_sha256: Option<String>,
    /// Alternative path to the reference feature pool (`float16` or `float32`).
    pub pool_path: Option<PathBuf>,
    /// Optional expected SHA-256 hex digest for `pool_path`.
    pub pool_sha256: Option<String>,
    /// Whether `pool_path` stores IEEE 754 binary16 values (`true`) or float32 (`false`).
    pub pool_is_f16: bool,
}

/// Resolved paths and preloaded lightweight tables for a voice pack.
#[derive(Debug, Clone)]
pub struct LoadedPackMeta {
    /// Verified pack manifest (includes `speaker`, `notice`, and per-file licences).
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
    /// Load and verify manifest metadata, tokens, style table, ONNX file digests,
    /// and speaker feature pool from `pack_dir`.
    pub fn load(pack_dir: &Path, overrides: &PackOverrides) -> Result<Self, SpeakError> {
        let pack_root = fs::canonicalize(pack_dir).map_err(|e| {
            SpeakError::InvalidPack(format!(
                "cannot resolve pack dir '{}': {e}",
                pack_dir.display()
            ))
        })?;
        let manifest_path = pack_root.join("manifest.json");
        let manifest_meta = fs::metadata(&manifest_path).map_err(|e| {
            SpeakError::InvalidPack(format!(
                "missing manifest.json in '{}': {e}",
                pack_dir.display()
            ))
        })?;
        if manifest_meta.len() > MAX_TOKENS_BYTES {
            return Err(SpeakError::InvalidPack(format!(
                "manifest.json exceeds size limit ({} > {MAX_TOKENS_BYTES})",
                manifest_meta.len()
            )));
        }
        let manifest_text = fs::read_to_string(&manifest_path)?;
        let manifest: VoicePackManifest = serde_json::from_str(&manifest_text)
            .map_err(|e| SpeakError::InvalidPack(format!("manifest.json parse error: {e}")))?;
        if manifest.format_version != 1 {
            return Err(SpeakError::InvalidPack(format!(
                "unsupported manifest format_version {}",
                manifest.format_version
            )));
        }
        if manifest.kokoro_sample_rate != KOKORO_SAMPLE_RATE {
            return Err(SpeakError::InvalidPack(format!(
                "expected kokoro_sample_rate {KOKORO_SAMPLE_RATE}, got {}",
                manifest.kokoro_sample_rate
            )));
        }
        if manifest.output_sample_rate != OUTPUT_SAMPLE_RATE {
            return Err(SpeakError::InvalidPack(format!(
                "expected output_sample_rate {OUTPUT_SAMPLE_RATE}, got {}",
                manifest.output_sample_rate
            )));
        }
        if manifest.speaker.trim().is_empty() || manifest.notice.trim().is_empty() {
            return Err(SpeakError::InvalidPack(
                "manifest.json must include non-empty speaker and notice fields".to_owned(),
            ));
        }
        if manifest.pool.rows == 0 {
            return Err(SpeakError::InvalidPack(
                "pool.rows must be greater than zero".to_owned(),
            ));
        }
        if manifest.pool.cols != FEATURE_DIM {
            return Err(SpeakError::InvalidPack(format!(
                "expected pool cols {FEATURE_DIM}, got {}",
                manifest.pool.cols
            )));
        }
        let manifest_pool_is_f16 = match manifest.pool.dtype.as_str() {
            "float32" => false,
            "float16" => true,
            other => {
                return Err(SpeakError::InvalidPack(format!(
                    "unsupported pool dtype '{other}' (expected float32 or float16)"
                )));
            }
        };

        let verify_entry = |name: &str, max_bytes: Option<u64>| -> Result<PathBuf, SpeakError> {
            let entry = manifest
                .files
                .iter()
                .find(|f| f.name == name)
                .ok_or_else(|| {
                    SpeakError::InvalidPack(format!("missing {name} entry in manifest.json"))
                })?;
            let resolved = resolve_safe_pack_path(&pack_root, &entry.path)?;
            verify_file_size_and_sha256(&resolved, entry.size, &entry.sha256, max_bytes, name)?;
            Ok(resolved)
        };

        let kokoro_onnx = verify_entry("kokoro_d.onnx", None)?;
        let wavlm_onnx = verify_entry("wavlm_enc6.onnx", None)?;
        let vocoder_onnx = match &overrides.vocoder_path {
            Some(p) => {
                if let Some(expected_sha) = &overrides.vocoder_sha256 {
                    let sz = fs::metadata(p)?.len();
                    verify_file_size_and_sha256(p, sz, expected_sha, None, "vocoder_override")?;
                }
                p.clone()
            }
            None => verify_entry("hifigan_vocoder.onnx", None)?,
        };
        let tokens_path = verify_entry("kokoro_tokens.txt", Some(MAX_TOKENS_BYTES))?;
        let style_path = verify_entry("em_alex.bin", Some(MAX_STYLE_BYTES))?;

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
            Some(p) => {
                if let Some(expected_sha) = &overrides.pool_sha256 {
                    let sz = fs::metadata(p)?.len();
                    verify_file_size_and_sha256(
                        p,
                        sz,
                        expected_sha,
                        Some(MAX_POOL_BYTES),
                        "pool_override",
                    )?;
                }
                (p.clone(), overrides.pool_is_f16)
            }
            None => (
                verify_entry("thorsten_pool.bin", Some(MAX_POOL_BYTES))?,
                manifest_pool_is_f16,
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

fn resolve_safe_pack_path(pack_root: &Path, raw: &str) -> Result<PathBuf, SpeakError> {
    let rel = Path::new(raw);
    if raw.is_empty() || rel.is_absolute() {
        return Err(SpeakError::InvalidPack(format!(
            "manifest path '{raw}' must be relative"
        )));
    }
    for comp in rel.components() {
        match comp {
            Component::Normal(_) | Component::CurDir => {}
            _ => {
                return Err(SpeakError::InvalidPack(format!(
                    "manifest path '{raw}' escapes pack directory"
                )));
            }
        }
    }
    let joined = pack_root.join(rel);
    let canon = fs::canonicalize(&joined)
        .map_err(|e| SpeakError::InvalidPack(format!("cannot resolve pack file '{raw}': {e}")))?;
    if !canon.starts_with(pack_root) {
        return Err(SpeakError::InvalidPack(format!(
            "manifest path '{raw}' escapes pack directory after symlink resolution"
        )));
    }
    Ok(canon)
}

fn verify_file_size_and_sha256(
    path: &Path,
    expected_size: u64,
    expected_sha256: &str,
    max_bytes: Option<u64>,
    label: &str,
) -> Result<(), SpeakError> {
    let meta = fs::metadata(path)
        .map_err(|e| SpeakError::InvalidPack(format!("missing pack file '{label}': {e}")))?;
    if !meta.is_file() {
        return Err(SpeakError::InvalidPack(format!(
            "pack entry '{label}' is not a regular file"
        )));
    }
    if let Some(limit) = max_bytes
        && meta.len() > limit
    {
        return Err(SpeakError::InvalidPack(format!(
            "pack entry '{label}' exceeds size bound ({} > {limit})",
            meta.len()
        )));
    }
    if meta.len() != expected_size {
        return Err(SpeakError::InvalidPack(format!(
            "pack entry '{label}' size mismatch: got {}, expected {expected_size}",
            meta.len()
        )));
    }
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(64);
    for b in digest {
        hex.push_str(&format!("{b:02x}"));
    }
    if hex != expected_sha256.to_lowercase() {
        return Err(SpeakError::InvalidPack(format!(
            "pack entry '{label}' SHA-256 mismatch: got {hex}, expected {expected_sha256}"
        )));
    }
    Ok(())
}

fn read_pool(path: &Path, rows: usize, cols: usize, is_f16: bool) -> Result<Vec<f32>, SpeakError> {
    let count = rows
        .checked_mul(cols)
        .ok_or_else(|| SpeakError::InvalidPack("pool dimensions overflow".to_owned()))?;
    let elem_bytes = if is_f16 { 2usize } else { 4usize };
    let expected_bytes = count
        .checked_mul(elem_bytes)
        .ok_or_else(|| SpeakError::InvalidPack("pool byte size overflow".to_owned()))?;
    let meta = fs::metadata(path)?;
    if meta.len() > MAX_POOL_BYTES {
        return Err(SpeakError::InvalidPack(format!(
            "pool {} exceeds maximum size ({} > {MAX_POOL_BYTES})",
            path.display(),
            meta.len()
        )));
    }
    if meta.len() != expected_bytes as u64 {
        return Err(SpeakError::InvalidPack(format!(
            "pool {} size {} != expected {expected_bytes}",
            path.display(),
            meta.len()
        )));
    }
    let bytes = fs::read(path)?;
    let values: Vec<f32> = if is_f16 {
        bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|b| f16_to_f32(u16::from_le_bytes(*b)))
            .collect()
    } else {
        bytes
            .as_chunks::<4>()
            .0
            .iter()
            .map(|b| f32::from_le_bytes(*b))
            .collect()
    };
    if values.iter().any(|v| !v.is_finite()) {
        return Err(SpeakError::InvalidPack(format!(
            "pool {} contains NaN or infinite values",
            path.display()
        )));
    }
    Ok(values)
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

    fn sha_hex(data: &[u8]) -> String {
        let d = Sha256::digest(data);
        let mut s = String::with_capacity(64);
        for b in d {
            s.push_str(&format!("{b:02x}"));
        }
        s
    }

    fn write_synthetic_pack(dir: &Path) -> Vec<serde_json::Value> {
        fs::create_dir_all(dir).unwrap();
        let style = vec![0u8; STYLE_ROWS * STYLE_DIM * 4];
        let pool = vec![0u8; FEATURE_DIM * 4];
        let tokens = b"a 43\n".to_vec();
        let dummy = b"onnx".to_vec();
        let items: Vec<(&str, &str, Vec<u8>, &str)> = vec![
            (
                "kokoro_d.onnx",
                "kokoro_d.onnx",
                dummy.clone(),
                "Apache-2.0",
            ),
            (
                "wavlm_enc6.onnx",
                "wavlm_enc6.onnx",
                dummy.clone(),
                "CC-BY-SA-3.0",
            ),
            ("hifigan_vocoder.onnx", "hifigan_vocoder.onnx", dummy, "MIT"),
            (
                "kokoro_tokens.txt",
                "kokoro_tokens.txt",
                tokens,
                "Apache-2.0",
            ),
            ("em_alex.bin", "em_alex.bin", style, "Apache-2.0"),
            (
                "thorsten_pool.bin",
                "thorsten_pool.bin",
                pool,
                "CC0-1.0 AND CC-BY-SA-3.0",
            ),
        ];
        let mut entries = Vec::new();
        for (name, path, bytes, lic) in items {
            fs::write(dir.join(path), &bytes).unwrap();
            entries.push(serde_json::json!({
                "name": name,
                "path": path,
                "size": bytes.len(),
                "sha256": sha_hex(&bytes),
                "licence": lic,
            }));
        }
        entries
    }

    fn write_manifest(dir: &Path, files: serde_json::Value, rows: usize, dtype: &str) {
        let m = serde_json::json!({
            "format_version": 1,
            "pack_version": "test-1",
            "voice_id": "free-man-2",
            "kokoro_sample_rate": 24000,
            "output_sample_rate": 16000,
            "speaker": "Thorsten-Voice 2022.10 (CC0); not endorsed.",
            "notice": "Computer-generated synthetic voice.",
            "pool": { "rows": rows, "cols": 1024, "dtype": dtype },
            "files": files,
        });
        fs::write(dir.join("manifest.json"), serde_json::to_vec(&m).unwrap()).unwrap();
    }

    #[test]
    fn f16_conversion_matches_known_values_and_subnormals() {
        assert_eq!(f16_to_f32(0x0000), 0.0);
        assert_eq!(f16_to_f32(0x3c00), 1.0);
        assert_eq!(f16_to_f32(0xbc00), -1.0);
        assert_eq!(f16_to_f32(0x3800), 0.5);
        assert_eq!(f16_to_f32(0x4000), 2.0);
        // Smallest positive subnormal binary16 = 2^-24
        assert!((f16_to_f32(0x0001) - 2.0f32.powi(-24)).abs() < 1e-12);
    }

    #[test]
    fn rejects_bad_hash_size_traversal_missing_and_zero_rows() {
        let base =
            std::env::temp_dir().join(format!("wurda-speak-pack-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let files = write_synthetic_pack(&base);

        // Valid pack loads and exposes speaker/notice.
        write_manifest(&base, serde_json::Value::Array(files.clone()), 1, "float32");
        let ok = LoadedPackMeta::load(&base, &PackOverrides::default()).unwrap();
        assert_eq!(
            ok.manifest.speaker,
            "Thorsten-Voice 2022.10 (CC0); not endorsed."
        );
        assert_eq!(ok.manifest.notice, "Computer-generated synthetic voice.");

        // Zero rows rejected.
        write_manifest(&base, serde_json::Value::Array(files.clone()), 0, "float32");
        assert!(LoadedPackMeta::load(&base, &PackOverrides::default()).is_err());

        // Bad dtype rejected.
        write_manifest(&base, serde_json::Value::Array(files.clone()), 1, "int8");
        assert!(LoadedPackMeta::load(&base, &PackOverrides::default()).is_err());

        // Bad hash rejected.
        let mut bad_hash = files.clone();
        bad_hash[0]["sha256"] = serde_json::json!("0".repeat(64));
        write_manifest(&base, serde_json::Value::Array(bad_hash), 1, "float32");
        assert!(LoadedPackMeta::load(&base, &PackOverrides::default()).is_err());

        // Wrong size rejected.
        let mut bad_size = files.clone();
        bad_size[0]["size"] = serde_json::json!(999);
        write_manifest(&base, serde_json::Value::Array(bad_size), 1, "float32");
        assert!(LoadedPackMeta::load(&base, &PackOverrides::default()).is_err());

        // Traversal rejected.
        let mut trav = files.clone();
        trav[0]["path"] = serde_json::json!("../outside.onnx");
        write_manifest(&base, serde_json::Value::Array(trav), 1, "float32");
        assert!(LoadedPackMeta::load(&base, &PackOverrides::default()).is_err());

        // Missing entry rejected.
        let missing = files[1..].to_vec();
        write_manifest(&base, serde_json::Value::Array(missing), 1, "float32");
        assert!(LoadedPackMeta::load(&base, &PackOverrides::default()).is_err());

        let _ = fs::remove_dir_all(&base);
    }
}
