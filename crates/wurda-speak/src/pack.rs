//! Voice pack manifest, integrity verification, and asset loader.
//!
//! By default (`PackVerification::Full`), every manifest path is strictly
//! relative and canonicalizes inside `pack_dir`, file sizes are checked before
//! reading, and SHA-256 digests are verified before parsing tables or passing
//! ONNX model bytes to ONNX Runtime.
//!
//! Callers that maintain an up-to-date [`PackVerificationRecord`] may opt into
//! [`PackVerification::SkipSha256`] to skip re-hashing unchanged files on disk
//! while still enforcing safe paths, regular-file checks, and size bounds.

use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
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
/// Upper bound on `manifest.json`, records, metadata files, and `kokoro_tokens.txt` size (1 MiB).
pub(crate) const MAX_TOKENS_BYTES: u64 = 1024 * 1024;
/// Upper bound on `em_alex.bin` size (2 MiB).
const MAX_STYLE_BYTES: u64 = 2 * 1024 * 1024;
/// Upper bound on speaker feature pool file size (256 MiB).
const MAX_POOL_BYTES: u64 = 256 * 1024 * 1024;
/// Upper bound on any single ONNX model file size (512 MiB).
pub(crate) const MAX_ONNX_BYTES: u64 = 512 * 1024 * 1024;
/// Current schema version for [`PackVerificationRecord`].
const RECORD_FORMAT_VERSION: u32 = 1;
/// Process-local counter for unique temporary file names.
static TMP_SEQ: AtomicU64 = AtomicU64::new(0);

/// Integrity verification mode when loading a voice pack.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum PackVerification<'a> {
    /// Verify safe paths, exact sizes, and SHA-256 digests of every file (default).
    #[default]
    Full,
    /// Skip SHA-256 hashing of unchanged pack files using the supplied
    /// [`PackVerificationRecord`]. The manifest SHA-256 and every file's path,
    /// size, and timestamps are checked inside the load call. Safe paths,
    /// regular-file checks, and size bounds are always enforced, and explicit
    /// [`FileOverride`] entries are always SHA-256 verified.
    ///
    /// On non-Unix platforms (without `ctime`), this mode always runs `Full`.
    SkipSha256(&'a PackVerificationRecord),
}

/// Recorded size and timestamps for a single verified pack file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct FileStamp {
    /// Relative path from `manifest.json`.
    pub path: String,
    /// Exact byte size at verification time.
    pub size: u64,
    /// Last modification time seconds since Unix epoch.
    pub mtime_secs: i64,
    /// Last modification time subsecond nanoseconds.
    pub mtime_nanos: u32,
    /// Inode status change time seconds since Unix epoch (Unix only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ctime_secs: Option<i64>,
    /// Inode status change time subsecond nanoseconds (Unix only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ctime_nanos: Option<u32>,
}

/// Sidecar record written next to an installed voice pack after full verification.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct PackVerificationRecord {
    /// Record format version (must be 1).
    pub format_version: u32,
    /// Lowercase SHA-256 hex digest of `manifest.json`.
    pub manifest_sha256: String,
    /// Sorted file stamps matching every entry in `manifest.files`.
    pub files: Vec<FileStamp>,
}

impl PackVerificationRecord {
    /// Default path for the verification record stored next to `pack_dir`:
    /// `<parent>/<dir_name>.verified.json`.
    pub fn record_path(pack_dir: &Path) -> Result<PathBuf, SpeakError> {
        let pack_root = fs::canonicalize(pack_dir).map_err(|e| {
            SpeakError::InvalidPack(format!(
                "cannot resolve pack dir '{}': {e}",
                pack_dir.display()
            ))
        })?;
        let parent = pack_root.parent().ok_or_else(|| {
            SpeakError::InvalidPack(format!(
                "voice pack dir '{}' has no parent directory",
                pack_dir.display()
            ))
        })?;
        let name = pack_root
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .ok_or_else(|| {
                SpeakError::InvalidPack(format!(
                    "voice pack dir '{}' has no directory name",
                    pack_dir.display()
                ))
            })?;
        Ok(parent.join(format!("{name}.verified.json")))
    }

    /// Read and parse a verification record from `path` (capped at 1 MiB).
    pub fn read_from(path: &Path) -> Result<Self, SpeakError> {
        let meta = fs::metadata(path).map_err(|e| {
            SpeakError::InvalidPack(format!(
                "cannot read verification record '{}': {e}",
                path.display()
            ))
        })?;
        if !meta.is_file() || meta.len() > MAX_TOKENS_BYTES {
            return Err(SpeakError::InvalidPack(format!(
                "invalid verification record size at '{}'",
                path.display()
            )));
        }
        let bytes = fs::read(path)?;
        let record: Self = serde_json::from_slice(&bytes).map_err(|e| {
            SpeakError::InvalidPack(format!(
                "corrupt verification record '{}': {e}",
                path.display()
            ))
        })?;
        if record.format_version != RECORD_FORMAT_VERSION {
            return Err(SpeakError::InvalidPack(format!(
                "unsupported verification record format_version {}",
                record.format_version
            )));
        }
        Ok(record)
    }

    /// Write this record atomically using a unique sibling temporary file and rename.
    pub fn write_atomic(&self, path: &Path) -> Result<(), SpeakError> {
        let parent = path.parent().unwrap_or_else(|| Path::new("."));
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)?;
        }
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("verified.json");
        let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let tmp = parent.join(format!(".{name}.tmp.{}.{seq}", std::process::id()));
        let mut bytes = serde_json::to_vec_pretty(self)
            .map_err(|e| SpeakError::InvalidPack(format!("failed serializing record: {e}")))?;
        bytes.push(b'\n');
        let res = (|| -> Result<(), std::io::Error> {
            let mut file = OpenOptions::new().write(true).create_new(true).open(&tmp)?;
            file.write_all(&bytes)?;
            file.sync_all()?;
            drop(file);
            fs::rename(&tmp, path)?;
            Ok(())
        })();
        if let Err(err) = res {
            let _ = fs::remove_file(&tmp);
            return Err(SpeakError::Io(err));
        }
        Ok(())
    }

    /// Return `true` only if `manifest.json` SHA-256 and every file's path,
    /// size, and timestamps match this record exactly.
    ///
    /// Always returns `Ok(false)` on non-Unix platforms because `ctime` is not
    /// available to detect same-size replacements with restored `mtime`.
    pub fn matches_pack(&self, pack_dir: &Path) -> Result<bool, SpeakError> {
        #[cfg(not(unix))]
        {
            let _ = pack_dir;
            Ok(false)
        }
        #[cfg(unix)]
        {
            if self.format_version != RECORD_FORMAT_VERSION {
                return Ok(false);
            }
            let Ok((pack_root, m_sha, manifest)) = load_manifest_checked(pack_dir) else {
                return Ok(false);
            };
            Ok(self.matches_loaded_manifest(&pack_root, &m_sha, &manifest))
        }
    }

    #[cfg(unix)]
    pub(crate) fn matches_loaded_manifest(
        &self,
        pack_root: &Path,
        manifest_sha: &str,
        manifest: &VoicePackManifest,
    ) -> bool {
        if self.format_version != RECORD_FORMAT_VERSION || manifest_sha != self.manifest_sha256 {
            return false;
        }
        if manifest.files.len() != self.files.len() {
            return false;
        }
        let mut entries: Vec<&ManifestFile> = manifest.files.iter().collect();
        entries.sort_by(|a, b| a.path.cmp(&b.path));
        let mut recorded: Vec<&FileStamp> = self.files.iter().collect();
        recorded.sort_by(|a, b| a.path.cmp(&b.path));
        for (entry, stamp) in entries.into_iter().zip(recorded) {
            if entry.path != stamp.path || entry.size != stamp.size {
                return false;
            }
            let Ok(resolved) = resolve_safe_pack_path(pack_root, &entry.path) else {
                return false;
            };
            let Ok(file) = File::open(&resolved) else {
                return false;
            };
            let Ok(meta) = file.metadata() else {
                return false;
            };
            if !meta.is_file() {
                return false;
            }
            if !stamp_matches_meta(stamp, &meta) {
                return false;
            }
        }
        true
    }

    #[cfg(unix)]
    pub(crate) fn stamp_for(&self, path: &str) -> Option<&FileStamp> {
        self.files.iter().find(|f| f.path == path)
    }
}

/// Read, hash, parse, and validate `manifest.json` without reading model files.
pub fn manifest_sha256(pack_dir: &Path) -> Result<(String, VoicePackManifest), SpeakError> {
    let (_root, sha, manifest) = load_manifest_checked(pack_dir)?;
    Ok((sha, manifest))
}

/// Fully verify `manifest.json` and every file listed in `manifest.files`
/// (safe relative path, regular file, size bound, exact size, exact SHA-256),
/// returning a fresh [`PackVerificationRecord`] on success.
pub fn verify_pack_files_full(pack_dir: &Path) -> Result<PackVerificationRecord, SpeakError> {
    let (pack_root, m_sha, manifest) = load_manifest_checked(pack_dir)?;
    let mut files = Vec::with_capacity(manifest.files.len());
    for entry in &manifest.files {
        let resolved = resolve_safe_pack_path(&pack_root, &entry.path)?;
        let max_bytes = max_bytes_for_entry(&entry.name);
        let meta =
            stream_verify_file(&resolved, entry.size, &entry.sha256, max_bytes, &entry.name)?;
        files.push(file_stamp_from_meta(&entry.path, &meta));
    }
    files.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(PackVerificationRecord {
        format_version: RECORD_FORMAT_VERSION,
        manifest_sha256: m_sha,
        files,
    })
}

fn max_bytes_for_entry(name: &str) -> u64 {
    match name {
        "kokoro_d.onnx" | "wavlm_enc6.onnx" | "hifigan_vocoder.onnx" => MAX_ONNX_BYTES,
        "thorsten_pool.bin" => MAX_POOL_BYTES,
        "em_alex.bin" => MAX_STYLE_BYTES,
        _ => MAX_TOKENS_BYTES,
    }
}

#[cfg(unix)]
fn stamp_matches_meta(stamp: &FileStamp, meta: &fs::Metadata) -> bool {
    let current = file_stamp_from_meta(&stamp.path, meta);
    current.size == stamp.size
        && current.mtime_secs == stamp.mtime_secs
        && current.mtime_nanos == stamp.mtime_nanos
        && current.ctime_secs == stamp.ctime_secs
        && current.ctime_nanos == stamp.ctime_nanos
}

pub(crate) fn file_stamp_from_meta(path: &str, meta: &fs::Metadata) -> FileStamp {
    let (mtime_secs, mtime_nanos) = system_time_to_pair(meta.modified().ok());
    #[cfg(unix)]
    let (ctime_secs, ctime_nanos) = {
        use std::os::unix::fs::MetadataExt;
        (Some(meta.ctime()), Some(meta.ctime_nsec() as u32))
    };
    #[cfg(not(unix))]
    let (ctime_secs, ctime_nanos) = (None, None);
    FileStamp {
        path: path.to_owned(),
        size: meta.len(),
        mtime_secs,
        mtime_nanos,
        ctime_secs,
        ctime_nanos,
    }
}

fn system_time_to_pair(t: Option<SystemTime>) -> (i64, u32) {
    let Some(t) = t else {
        return (0, 0);
    };
    match t.duration_since(UNIX_EPOCH) {
        Ok(d) => (d.as_secs() as i64, d.subsec_nanos()),
        Err(e) => {
            let d = e.duration();
            if d.subsec_nanos() == 0 {
                (-(d.as_secs() as i64), 0)
            } else {
                (-(d.as_secs() as i64) - 1, 1_000_000_000 - d.subsec_nanos())
            }
        }
    }
}

/// Reference speaker credit and non-endorsement metadata matching `manifest.json`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct SpeakerInfo {
    /// Reference speaker name.
    pub name: String,
    /// Upstream dataset citation.
    pub source_dataset: String,
    /// SPDX licence identifier for the source recordings.
    pub source_licence: String,
    /// Whether the speaker has endorsed this project or synthetic voice (`false`).
    pub endorsed: bool,
}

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
    pub speaker: SpeakerInfo,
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

/// Verified override file with mandatory size and SHA-256 digest.
#[derive(Debug, Clone)]
pub struct FileOverride {
    /// Path to the override file.
    pub path: PathBuf,
    /// Expected byte size (checked before reading).
    pub size: u64,
    /// Expected SHA-256 hex digest (verified in memory before use).
    pub sha256: String,
}

/// Optional overrides for testing reduced-precision pool or vocoder files.
#[derive(Debug, Clone, Default)]
pub struct PackOverrides {
    /// Alternative HiFi-GAN vocoder ONNX file (with mandatory size and SHA-256).
    pub vocoder: Option<FileOverride>,
    /// Alternative reference feature pool (`float16` or `float32`, with mandatory size and SHA-256).
    pub pool: Option<FileOverride>,
    /// Whether `pool` stores IEEE 754 binary16 values (`true`) or float32 (`false`).
    pub pool_is_f16: bool,
}

/// Prepared voice pack header and resolved asset paths before model/pool loading.
pub(crate) struct PreparedPackHeader {
    pub(crate) manifest: VoicePackManifest,
    pub(crate) manifest_sha256: String,
    pub(crate) pack_root: PathBuf,
    pub(crate) kokoro_onnx: PathBuf,
    pub(crate) wavlm_onnx: PathBuf,
    pub(crate) vocoder_onnx: PathBuf,
    pub(crate) pool_path: PathBuf,
    pub(crate) pool_is_f16: bool,
    pub(crate) tokens: TokenInventory,
    pub(crate) style_table: Vec<f32>,
    pub(crate) table_stamps: Vec<FileStamp>,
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
    /// Load and fully verify manifest metadata, tokens, style table, all file
    /// digests, and speaker feature pool from `pack_dir`.
    pub fn load(pack_dir: &Path, overrides: &PackOverrides) -> Result<Self, SpeakError> {
        Self::load_with_verification(pack_dir, overrides, PackVerification::Full)
    }

    /// Load manifest metadata, tokens, style table, and speaker feature pool
    /// from `pack_dir` using the chosen [`PackVerification`] mode.
    pub fn load_with_verification(
        pack_dir: &Path,
        overrides: &PackOverrides,
        verification: PackVerification<'_>,
    ) -> Result<Self, SpeakError> {
        let effective = resolve_effective_verification(verification);
        let header = prepare_pack_header(pack_dir, overrides, effective)?;
        let find_entry = |name: &str| -> Result<&ManifestFile, SpeakError> {
            header
                .manifest
                .files
                .iter()
                .find(|f| f.name == name)
                .ok_or_else(|| {
                    SpeakError::InvalidPack(format!("missing {name} entry in manifest.json"))
                })
        };

        if matches!(effective, PackVerification::Full) {
            for entry in &header.manifest.files {
                if entry.name == "kokoro_tokens.txt"
                    || entry.name == "em_alex.bin"
                    || entry.name == "thorsten_pool.bin"
                {
                    continue;
                }
                if entry.name == "hifigan_vocoder.onnx" && overrides.vocoder.is_some() {
                    continue;
                }
                let resolved = resolve_safe_pack_path(&header.pack_root, &entry.path)?;
                let _ = stream_verify_file(
                    &resolved,
                    entry.size,
                    &entry.sha256,
                    max_bytes_for_entry(&entry.name),
                    &entry.name,
                )?;
            }
            if let Some(ov) = &overrides.vocoder {
                let _ = stream_verify_file(
                    &ov.path,
                    ov.size,
                    &ov.sha256,
                    MAX_ONNX_BYTES,
                    "vocoder_override",
                )?;
            }
        }

        let pool = load_and_prepare_pool(
            &header.pool_path,
            &header.manifest,
            overrides,
            find_entry("thorsten_pool.bin").ok(),
            header.pool_is_f16,
            effective,
        )?;

        Ok(Self {
            pool_rows: header.manifest.pool.rows,
            manifest: header.manifest,
            kokoro_onnx: header.kokoro_onnx,
            wavlm_onnx: header.wavlm_onnx,
            vocoder_onnx: header.vocoder_onnx,
            tokens: header.tokens,
            style_table: header.style_table,
            pool_norm: pool.norm,
            pool_raw: pool.raw,
        })
    }
}

pub(crate) fn resolve_effective_verification(
    verification: PackVerification<'_>,
) -> PackVerification<'_> {
    #[cfg(not(unix))]
    {
        let _ = verification;
        PackVerification::Full
    }
    #[cfg(unix)]
    {
        verification
    }
}

pub(crate) fn load_manifest_checked(
    pack_dir: &Path,
) -> Result<(PathBuf, String, VoicePackManifest), SpeakError> {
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
    if !manifest_meta.is_file() {
        return Err(SpeakError::InvalidPack(
            "manifest.json is not a regular file".to_owned(),
        ));
    }
    if manifest_meta.len() > MAX_TOKENS_BYTES {
        return Err(SpeakError::InvalidPack(format!(
            "manifest.json exceeds size limit ({} > {MAX_TOKENS_BYTES})",
            manifest_meta.len()
        )));
    }
    let manifest_bytes = fs::read(&manifest_path)?;
    let manifest_sha = sha256_hex(&manifest_bytes);
    let manifest: VoicePackManifest = serde_json::from_slice(&manifest_bytes)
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
    if manifest.speaker.name.trim().is_empty()
        || manifest.speaker.source_dataset.trim().is_empty()
        || manifest.speaker.source_licence.trim().is_empty()
        || manifest.notice.trim().is_empty()
    {
        return Err(SpeakError::InvalidPack(
            "manifest.json must include non-empty speaker fields and notice".to_owned(),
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
    if !matches!(manifest.pool.dtype.as_str(), "float32" | "float16") {
        return Err(SpeakError::InvalidPack(format!(
            "unsupported pool dtype '{}' (expected float32 or float16)",
            manifest.pool.dtype
        )));
    }
    Ok((pack_root, manifest_sha, manifest))
}

pub(crate) fn prepare_pack_header(
    pack_dir: &Path,
    overrides: &PackOverrides,
    verification: PackVerification<'_>,
) -> Result<PreparedPackHeader, SpeakError> {
    let (pack_root, manifest_sha, manifest) = load_manifest_checked(pack_dir)?;
    let manifest_pool_is_f16 = manifest.pool.dtype == "float16";

    // Always validate safe paths, regular files, bounds, and exact sizes for every manifest entry.
    for entry in &manifest.files {
        let resolved = resolve_safe_pack_path(&pack_root, &entry.path)?;
        check_file_meta(
            &resolved,
            entry.size,
            max_bytes_for_entry(&entry.name),
            &entry.name,
        )?;
    }

    // Bind SkipSha256 directly to the manifest SHA-256 and file stamps in this same call.
    if let PackVerification::SkipSha256(record) = verification {
        #[cfg(not(unix))]
        {
            let _ = (record, &manifest_sha);
            return Err(SpeakError::InvalidPack(
                "SkipSha256 is not supported on this platform".to_owned(),
            ));
        }
        #[cfg(unix)]
        if !record.matches_loaded_manifest(&pack_root, &manifest_sha, &manifest) {
            return Err(SpeakError::InvalidPack(
                "verification record does not match current voice pack manifest or files"
                    .to_owned(),
            ));
        }
    }

    let find_entry = |name: &str| -> Result<&ManifestFile, SpeakError> {
        manifest
            .files
            .iter()
            .find(|f| f.name == name)
            .ok_or_else(|| {
                SpeakError::InvalidPack(format!("missing {name} entry in manifest.json"))
            })
    };

    let kokoro_onnx = resolve_safe_pack_path(&pack_root, &find_entry("kokoro_d.onnx")?.path)?;
    let wavlm_onnx = resolve_safe_pack_path(&pack_root, &find_entry("wavlm_enc6.onnx")?.path)?;
    let vocoder_onnx = match &overrides.vocoder {
        Some(ov) => ov.path.clone(),
        None => resolve_safe_pack_path(&pack_root, &find_entry("hifigan_vocoder.onnx")?.path)?,
    };

    let tokens_entry = find_entry("kokoro_tokens.txt")?;
    let tokens_path = resolve_safe_pack_path(&pack_root, &tokens_entry.path)?;
    let (tokens_bytes, tokens_meta) = read_checked_bytes(
        &tokens_path,
        &tokens_entry.path,
        tokens_entry.size,
        &tokens_entry.sha256,
        MAX_TOKENS_BYTES,
        "kokoro_tokens.txt",
        verification,
    )?;
    let tokens_text = String::from_utf8(tokens_bytes).map_err(|e| {
        SpeakError::InvalidPack(format!("kokoro_tokens.txt is not valid UTF-8: {e}"))
    })?;
    let tokens = TokenInventory::from_text(&tokens_text)?;

    let style_entry = find_entry("em_alex.bin")?;
    let style_path = resolve_safe_pack_path(&pack_root, &style_entry.path)?;
    let (style_bytes, style_meta) = read_checked_bytes(
        &style_path,
        &style_entry.path,
        style_entry.size,
        &style_entry.sha256,
        MAX_STYLE_BYTES,
        "em_alex.bin",
        verification,
    )?;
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

    let table_stamps = vec![
        file_stamp_from_meta(&tokens_entry.path, &tokens_meta),
        file_stamp_from_meta(&style_entry.path, &style_meta),
    ];

    let (pool_path, pool_is_f16) = match &overrides.pool {
        Some(ov) => (ov.path.clone(), overrides.pool_is_f16),
        None => (
            resolve_safe_pack_path(&pack_root, &find_entry("thorsten_pool.bin")?.path)?,
            manifest_pool_is_f16,
        ),
    };

    Ok(PreparedPackHeader {
        manifest,
        manifest_sha256: manifest_sha,
        pack_root,
        kokoro_onnx,
        wavlm_onnx,
        vocoder_onnx,
        pool_path,
        pool_is_f16,
        tokens,
        style_table,
        table_stamps,
    })
}

pub(crate) struct PreparedPool {
    pub(crate) raw: Vec<f32>,
    pub(crate) norm: Vec<f32>,
    pub(crate) stamp: Option<FileStamp>,
}

pub(crate) fn load_and_prepare_pool(
    pool_path: &Path,
    manifest: &VoicePackManifest,
    overrides: &PackOverrides,
    manifest_entry: Option<&ManifestFile>,
    is_f16: bool,
    verification: PackVerification<'_>,
) -> Result<PreparedPool, SpeakError> {
    let (pool_bytes, pool_stamp) = match &overrides.pool {
        Some(ov) => {
            let (b, _meta) = read_and_verify_bytes(
                &ov.path,
                ov.size,
                &ov.sha256,
                MAX_POOL_BYTES,
                "pool_override",
            )?;
            (b, None)
        }
        None => {
            let entry = manifest_entry.ok_or_else(|| {
                SpeakError::InvalidPack(
                    "missing thorsten_pool.bin entry in manifest.json".to_owned(),
                )
            })?;
            let (b, meta) = read_checked_bytes(
                pool_path,
                &entry.path,
                entry.size,
                &entry.sha256,
                MAX_POOL_BYTES,
                "thorsten_pool.bin",
                verification,
            )?;
            (b, Some(file_stamp_from_meta(&entry.path, &meta)))
        }
    };
    let pool_raw = parse_pool_bytes(
        pool_path,
        &pool_bytes,
        manifest.pool.rows,
        FEATURE_DIM,
        is_f16,
    )?;
    drop(pool_bytes);
    let pool_norm = l2_normalize_rows(&pool_raw, FEATURE_DIM);
    Ok(PreparedPool {
        raw: pool_raw,
        norm: pool_norm,
        stamp: pool_stamp,
    })
}

pub(crate) fn resolve_safe_pack_path(pack_root: &Path, raw: &str) -> Result<PathBuf, SpeakError> {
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

fn check_file_meta(
    path: &Path,
    expected_size: u64,
    max_bytes: u64,
    label: &str,
) -> Result<fs::Metadata, SpeakError> {
    let meta = fs::metadata(path)
        .map_err(|e| SpeakError::InvalidPack(format!("missing pack file '{label}': {e}")))?;
    if !meta.is_file() {
        return Err(SpeakError::InvalidPack(format!(
            "pack entry '{label}' is not a regular file"
        )));
    }
    if expected_size > max_bytes || meta.len() > max_bytes {
        return Err(SpeakError::InvalidPack(format!(
            "pack entry '{label}' exceeds size bound ({} > {max_bytes})",
            meta.len()
        )));
    }
    if meta.len() != expected_size {
        return Err(SpeakError::InvalidPack(format!(
            "pack entry '{label}' size mismatch: got {}, expected {expected_size}",
            meta.len()
        )));
    }
    Ok(meta)
}

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut hex = String::with_capacity(64);
    for b in digest {
        hex.push_str(&format!("{b:02x}"));
    }
    hex
}

pub(crate) fn stream_verify_file(
    path: &Path,
    expected_size: u64,
    expected_sha256: &str,
    max_bytes: u64,
    label: &str,
) -> Result<fs::Metadata, SpeakError> {
    let mut file = File::open(path)
        .map_err(|e| SpeakError::InvalidPack(format!("missing pack file '{label}': {e}")))?;
    let meta = file.metadata()?;
    check_metadata_bounds(&meta, expected_size, max_bytes, label)?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    let mut total = 0u64;
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        total += n as u64;
        if total > expected_size {
            return Err(SpeakError::InvalidPack(format!(
                "pack entry '{label}' grew during read (> {expected_size})"
            )));
        }
        hasher.update(&buf[..n]);
    }
    if total != expected_size {
        return Err(SpeakError::InvalidPack(format!(
            "pack entry '{label}' size changed during read: got {total}, expected {expected_size}"
        )));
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
    Ok(meta)
}

fn check_metadata_bounds(
    meta: &fs::Metadata,
    expected_size: u64,
    max_bytes: u64,
    label: &str,
) -> Result<(), SpeakError> {
    if !meta.is_file() {
        return Err(SpeakError::InvalidPack(format!(
            "pack entry '{label}' is not a regular file"
        )));
    }
    if expected_size > max_bytes || meta.len() > max_bytes {
        return Err(SpeakError::InvalidPack(format!(
            "pack entry '{label}' exceeds size bound ({} > {max_bytes})",
            meta.len()
        )));
    }
    if meta.len() != expected_size {
        return Err(SpeakError::InvalidPack(format!(
            "pack entry '{label}' size mismatch: got {}, expected {expected_size}",
            meta.len()
        )));
    }
    Ok(())
}

fn read_checked_bytes(
    path: &Path,
    stamp_key: &str,
    expected_size: u64,
    expected_sha256: &str,
    max_bytes: u64,
    label: &str,
    verification: PackVerification<'_>,
) -> Result<(Vec<u8>, fs::Metadata), SpeakError> {
    match verification {
        PackVerification::Full => {
            read_and_verify_bytes(path, expected_size, expected_sha256, max_bytes, label)
        }
        PackVerification::SkipSha256(record) => {
            let file = File::open(path).map_err(|e| {
                SpeakError::InvalidPack(format!("missing pack file '{label}': {e}"))
            })?;
            let meta = file.metadata()?;
            check_metadata_bounds(&meta, expected_size, max_bytes, label)?;
            #[cfg(unix)]
            {
                let stamp = record.stamp_for(stamp_key).ok_or_else(|| {
                    SpeakError::InvalidPack(format!(
                        "verification record missing entry for '{stamp_key}'"
                    ))
                })?;
                if !stamp_matches_meta(stamp, &meta) {
                    return Err(SpeakError::InvalidPack(format!(
                        "pack entry '{stamp_key}' changed since verification record was written"
                    )));
                }
            }
            #[cfg(not(unix))]
            let _ = (record, stamp_key);
            let cap = usize::try_from(expected_size)
                .map_err(|_| SpeakError::InvalidPack(format!("pack entry '{label}' too large")))?;
            let mut bytes = Vec::with_capacity(cap);
            let n = file.take(expected_size + 1).read_to_end(&mut bytes)?;
            if n as u64 != expected_size {
                return Err(SpeakError::InvalidPack(format!(
                    "pack entry '{label}' size changed during read: got {n}, expected {expected_size}"
                )));
            }
            Ok((bytes, meta))
        }
    }
}

pub(crate) fn read_and_verify_bytes(
    path: &Path,
    expected_size: u64,
    expected_sha256: &str,
    max_bytes: u64,
    label: &str,
) -> Result<(Vec<u8>, fs::Metadata), SpeakError> {
    let file = File::open(path)
        .map_err(|e| SpeakError::InvalidPack(format!("missing pack file '{label}': {e}")))?;
    let meta = file.metadata()?;
    check_metadata_bounds(&meta, expected_size, max_bytes, label)?;
    let cap = usize::try_from(expected_size)
        .map_err(|_| SpeakError::InvalidPack(format!("pack entry '{label}' too large")))?;
    let mut bytes = Vec::with_capacity(cap);
    let n = file.take(expected_size + 1).read_to_end(&mut bytes)?;
    if n as u64 != expected_size {
        return Err(SpeakError::InvalidPack(format!(
            "pack entry '{label}' size changed during read: got {n}, expected {expected_size}"
        )));
    }
    let hex = sha256_hex(&bytes);
    if hex != expected_sha256.to_lowercase() {
        return Err(SpeakError::InvalidPack(format!(
            "pack entry '{label}' SHA-256 mismatch: got {hex}, expected {expected_sha256}"
        )));
    }
    Ok((bytes, meta))
}

fn parse_pool_bytes(
    path: &Path,
    bytes: &[u8],
    rows: usize,
    cols: usize,
    is_f16: bool,
) -> Result<Vec<f32>, SpeakError> {
    let count = rows
        .checked_mul(cols)
        .ok_or_else(|| SpeakError::InvalidPack("pool dimensions overflow".to_owned()))?;
    let elem_bytes = if is_f16 { 2usize } else { 4usize };
    let expected_bytes = count
        .checked_mul(elem_bytes)
        .ok_or_else(|| SpeakError::InvalidPack("pool byte size overflow".to_owned()))?;
    if bytes.len() != expected_bytes {
        return Err(SpeakError::InvalidPack(format!(
            "pool {} size {} != expected {expected_bytes}",
            path.display(),
            bytes.len()
        )));
    }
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
    use std::time::Duration;

    fn sha_hex(data: &[u8]) -> String {
        sha256_hex(data)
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
            "pack_version": "2026.12.2",
            "voice_id": "free-man-2",
            "kokoro_sample_rate": 24000,
            "output_sample_rate": 16000,
            "speaker": {
                "name": "Thorsten M\u{00fc}ller",
                "source_dataset": "Thorsten-Voice Dataset 2022.10 (DOI:10.5281/zenodo.7265581)",
                "source_licence": "CC0-1.0",
                "endorsed": false,
            },
            "notice": "This voice is made by a computer.",
            "pool": { "rows": rows, "cols": 1024, "dtype": dtype },
            "files": files,
        });
        fs::write(dir.join("manifest.json"), serde_json::to_vec(&m).unwrap()).unwrap();
    }

    fn assert_invalid_pack(res: Result<LoadedPackMeta, SpeakError>, expected_substr: &str) {
        match res {
            Err(SpeakError::InvalidPack(msg)) => assert!(
                msg.contains(expected_substr),
                "expected '{expected_substr}' in '{msg}'"
            ),
            other => panic!("expected InvalidPack('{expected_substr}'), got {other:?}"),
        }
    }

    #[test]
    fn f16_conversion_matches_known_values_and_subnormals() {
        assert_eq!(f16_to_f32(0x0000), 0.0);
        assert_eq!(f16_to_f32(0x3c00), 1.0);
        assert_eq!(f16_to_f32(0xbc00), -1.0);
        assert_eq!(f16_to_f32(0x3800), 0.5);
        assert_eq!(f16_to_f32(0x4000), 2.0);
        assert!((f16_to_f32(0x0001) - 2.0f32.powi(-24)).abs() < 1e-12);
    }

    #[test]
    fn validates_builder_manifest_shape_and_rejects_bad_inputs() {
        let base =
            std::env::temp_dir().join(format!("wurda-speak-pack-test-{}", std::process::id()));
        let outside =
            std::env::temp_dir().join(format!("wurda-speak-pack-outside-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let _ = fs::remove_dir_all(&outside);
        fs::create_dir_all(&outside).unwrap();
        let outside_file = outside.join("ext.onnx");
        fs::write(&outside_file, b"onnx").unwrap();

        let files = write_synthetic_pack(&base);

        // Valid builder-shaped manifest loads and exposes structured speaker + notice.
        write_manifest(&base, serde_json::Value::Array(files.clone()), 1, "float32");
        let ok = LoadedPackMeta::load(&base, &PackOverrides::default()).unwrap();
        assert_eq!(ok.manifest.speaker.source_licence, "CC0-1.0");
        assert!(!ok.manifest.speaker.endorsed);
        assert_eq!(ok.manifest.notice, "This voice is made by a computer.");

        // Zero rows rejected.
        write_manifest(&base, serde_json::Value::Array(files.clone()), 0, "float32");
        assert_invalid_pack(
            LoadedPackMeta::load(&base, &PackOverrides::default()),
            "pool.rows",
        );

        // Bad dtype rejected.
        write_manifest(&base, serde_json::Value::Array(files.clone()), 1, "int8");
        assert_invalid_pack(
            LoadedPackMeta::load(&base, &PackOverrides::default()),
            "unsupported pool dtype",
        );

        // Bad hash rejected.
        let mut bad_hash = files.clone();
        bad_hash[0]["sha256"] = serde_json::json!("0".repeat(64));
        write_manifest(&base, serde_json::Value::Array(bad_hash), 1, "float32");
        assert_invalid_pack(
            LoadedPackMeta::load(&base, &PackOverrides::default()),
            "SHA-256 mismatch",
        );

        // Wrong size rejected.
        let mut bad_size = files.clone();
        bad_size[0]["size"] = serde_json::json!(999);
        write_manifest(&base, serde_json::Value::Array(bad_size), 1, "float32");
        assert_invalid_pack(
            LoadedPackMeta::load(&base, &PackOverrides::default()),
            "size mismatch",
        );
        // SkipSha256 still rejects size mismatch.
        let size_rec = PackVerificationRecord {
            format_version: RECORD_FORMAT_VERSION,
            manifest_sha256: "0".repeat(64),
            files: Vec::new(),
        };
        assert_invalid_pack(
            LoadedPackMeta::load_with_verification(
                &base,
                &PackOverrides::default(),
                PackVerification::SkipSha256(&size_rec),
            ),
            "size mismatch",
        );

        // Relative traversal rejected in both Full and SkipSha256 (LoadedPackMeta and SpeechEngine).
        let mut trav = files.clone();
        trav[0]["path"] = serde_json::json!("../outside.onnx");
        write_manifest(&base, serde_json::Value::Array(trav), 1, "float32");
        assert_invalid_pack(
            LoadedPackMeta::load(&base, &PackOverrides::default()),
            "escapes pack directory",
        );
        assert_invalid_pack(
            LoadedPackMeta::load_with_verification(
                &base,
                &PackOverrides::default(),
                PackVerification::SkipSha256(&size_rec),
            ),
            "escapes pack directory",
        );
        match crate::SpeechEngine::load_with_verification(
            &base,
            &PackOverrides::default(),
            1,
            PackVerification::Full,
        ) {
            Err(SpeakError::InvalidPack(msg)) => {
                assert!(msg.contains("escapes pack directory"), "{msg}")
            }
            Err(other) => panic!("expected escapes pack directory error, got {other:?}"),
            Ok(_) => panic!("expected escapes pack directory error, got Ok"),
        }

        // Absolute path rejected.
        let mut abs_p = files.clone();
        abs_p[0]["path"] = serde_json::json!(outside_file.to_string_lossy());
        write_manifest(&base, serde_json::Value::Array(abs_p), 1, "float32");
        assert_invalid_pack(
            LoadedPackMeta::load(&base, &PackOverrides::default()),
            "must be relative",
        );

        // Symlink escape rejected on Unix in both modes.
        #[cfg(unix)]
        {
            let link = base.join("escape.onnx");
            std::os::unix::fs::symlink(&outside_file, &link).unwrap();
            let mut sym = files.clone();
            sym[0]["path"] = serde_json::json!("escape.onnx");
            write_manifest(&base, serde_json::Value::Array(sym), 1, "float32");
            assert_invalid_pack(
                LoadedPackMeta::load(&base, &PackOverrides::default()),
                "symlink resolution",
            );
            assert_invalid_pack(
                LoadedPackMeta::load_with_verification(
                    &base,
                    &PackOverrides::default(),
                    PackVerification::SkipSha256(&size_rec),
                ),
                "symlink resolution",
            );
            // SpeechEngine::load_with_verification enforces symlink escape too.
            for mode in [
                PackVerification::SkipSha256(&size_rec),
                PackVerification::Full,
            ] {
                match crate::SpeechEngine::load_with_verification(
                    &base,
                    &PackOverrides::default(),
                    1,
                    mode,
                ) {
                    Err(SpeakError::InvalidPack(msg)) => {
                        assert!(msg.contains("symlink resolution"), "{msg}")
                    }
                    Err(other) => panic!("expected symlink resolution error, got {other:?}"),
                    Ok(_) => panic!("expected symlink resolution error, got Ok"),
                }
            }
        }

        // Missing entry rejected.
        let missing = files[1..].to_vec();
        write_manifest(&base, serde_json::Value::Array(missing), 1, "float32");
        assert_invalid_pack(
            LoadedPackMeta::load(&base, &PackOverrides::default()),
            "missing kokoro_d.onnx",
        );

        // Override with bad SHA-256 rejected.
        write_manifest(&base, serde_json::Value::Array(files), 1, "float32");
        let bad_ov = PackOverrides {
            vocoder: Some(FileOverride {
                path: outside_file.clone(),
                size: 4,
                sha256: "f".repeat(64),
            }),
            pool: None,
            pool_is_f16: false,
        };
        assert_invalid_pack(LoadedPackMeta::load(&base, &bad_ov), "SHA-256 mismatch");

        let _ = fs::remove_dir_all(&base);
        let _ = fs::remove_dir_all(&outside);
    }

    #[test]
    fn verification_record_detects_missing_corrupt_changed_and_same_size_damage() {
        let root = std::env::temp_dir().join(format!(
            "wurda-speak-record-test-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let pack_dir = root.join("free-man-2");
        let _ = fs::remove_dir_all(&root);
        let files = write_synthetic_pack(&pack_dir);
        write_manifest(
            &pack_dir,
            serde_json::Value::Array(files.clone()),
            1,
            "float32",
        );

        let rec_path = PackVerificationRecord::record_path(&pack_dir).unwrap();
        assert_eq!(
            rec_path.file_name().and_then(|s| s.to_str()),
            Some("free-man-2.verified.json")
        );
        assert!(PackVerificationRecord::read_from(&rec_path).is_err());

        // Full verify writes a matching record.
        let rec = verify_pack_files_full(&pack_dir).unwrap();
        rec.write_atomic(&rec_path).unwrap();
        let loaded = PackVerificationRecord::read_from(&rec_path).unwrap();
        assert!(loaded.matches_pack(&pack_dir).unwrap());

        // Corrupt record fails to parse.
        fs::write(&rec_path, b"{not json").unwrap();
        assert!(PackVerificationRecord::read_from(&rec_path).is_err());

        // Restore valid record.
        rec.write_atomic(&rec_path).unwrap();

        // Damaged file with the SAME size invalidates record (timestamp changes) and fails full verify.
        let kok_path = pack_dir.join("kokoro_d.onnx");
        fs::write(&kok_path, b"xxxx").unwrap();
        let f = File::open(&kok_path).unwrap();
        f.set_modified(SystemTime::now() + Duration::from_secs(2))
            .unwrap();
        drop(f);
        assert!(!rec.matches_pack(&pack_dir).unwrap());
        match verify_pack_files_full(&pack_dir) {
            Err(SpeakError::InvalidPack(msg)) => assert!(msg.contains("SHA-256 mismatch"), "{msg}"),
            other => panic!("expected SHA-256 mismatch, got {other:?}"),
        }

        // Restore original bytes and check changed manifest invalidates record.
        fs::write(&kok_path, b"onnx").unwrap();
        let rec2 = verify_pack_files_full(&pack_dir).unwrap();
        rec2.write_atomic(&rec_path).unwrap();
        assert!(rec2.matches_pack(&pack_dir).unwrap());
        assert!(
            LoadedPackMeta::load_with_verification(
                &pack_dir,
                &PackOverrides::default(),
                PackVerification::SkipSha256(&rec2),
            )
            .is_ok()
        );

        // Forged record with wrong manifest_sha256 is rejected inside load_with_verification.
        let forged = PackVerificationRecord {
            format_version: RECORD_FORMAT_VERSION,
            manifest_sha256: "f".repeat(64),
            files: rec2.files.clone(),
        };
        assert_invalid_pack(
            LoadedPackMeta::load_with_verification(
                &pack_dir,
                &PackOverrides::default(),
                PackVerification::SkipSha256(&forged),
            ),
            "verification record does not match",
        );

        #[cfg(unix)]
        {
            // Wait briefly so ctime advances strictly on fast filesystems.
            std::thread::sleep(Duration::from_millis(10));
            let orig_mtime = fs::metadata(&kok_path).unwrap().modified().unwrap();

            // Same-size overwrite with preserved mtime is caught via ctime.
            fs::write(&kok_path, b"yyyy").unwrap();
            File::open(&kok_path)
                .unwrap()
                .set_modified(orig_mtime)
                .unwrap();
            assert!(!rec2.matches_pack(&pack_dir).unwrap());
            assert_invalid_pack(
                LoadedPackMeta::load_with_verification(
                    &pack_dir,
                    &PackOverrides::default(),
                    PackVerification::SkipSha256(&rec2),
                ),
                "verification record does not match",
            );

            // Restore and test rename-in replacement with preserved mtime.
            fs::write(&kok_path, b"onnx").unwrap();
            let rec_ren = verify_pack_files_full(&pack_dir).unwrap();
            let orig_mtime = fs::metadata(&kok_path).unwrap().modified().unwrap();
            std::thread::sleep(Duration::from_millis(10));
            let tmp_in = pack_dir.join("kokoro_d.onnx.new");
            fs::write(&tmp_in, b"zzzz").unwrap();
            File::open(&tmp_in)
                .unwrap()
                .set_modified(orig_mtime)
                .unwrap();
            fs::rename(&tmp_in, &kok_path).unwrap();
            assert!(!rec_ren.matches_pack(&pack_dir).unwrap());
            assert_invalid_pack(
                LoadedPackMeta::load_with_verification(
                    &pack_dir,
                    &PackOverrides::default(),
                    PackVerification::SkipSha256(&rec_ren),
                ),
                "verification record does not match",
            );

            // Restore and test hardlink replacement.
            fs::write(&kok_path, b"onnx").unwrap();
            let rec_hl = verify_pack_files_full(&pack_dir).unwrap();
            let orig_mtime = fs::metadata(&kok_path).unwrap().modified().unwrap();
            let alt = root.join("alt.onnx");
            fs::write(&alt, b"wwww").unwrap();
            File::open(&alt).unwrap().set_modified(orig_mtime).unwrap();
            std::thread::sleep(Duration::from_millis(10));
            fs::remove_file(&kok_path).unwrap();
            fs::hard_link(&alt, &kok_path).unwrap();
            assert!(!rec_hl.matches_pack(&pack_dir).unwrap());
            assert_invalid_pack(
                LoadedPackMeta::load_with_verification(
                    &pack_dir,
                    &PackOverrides::default(),
                    PackVerification::SkipSha256(&rec_hl),
                ),
                "verification record does not match",
            );

            // Restore original bytes for manifest-change check below.
            fs::remove_file(&kok_path).unwrap();
            fs::write(&kok_path, b"onnx").unwrap();
        }

        let rec3 = verify_pack_files_full(&pack_dir).unwrap();
        write_manifest(&pack_dir, serde_json::Value::Array(files), 2, "float32");
        assert!(!rec3.matches_pack(&pack_dir).unwrap());
        assert_invalid_pack(
            LoadedPackMeta::load_with_verification(
                &pack_dir,
                &PackOverrides::default(),
                PackVerification::SkipSha256(&rec3),
            ),
            "verification record does not match",
        );

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn flat_github_release_manifest_with_attribution_and_licences_loads() {
        let base =
            std::env::temp_dir().join(format!("wurda-speak-flat-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let mut files = write_synthetic_pack(&base);
        for (name, bytes, lic) in [
            ("ATTRIBUTION.md", b"# Attribution\n".as_slice(), "MPL-2.0"),
            ("Apache-2.0.txt", b"Apache 2.0\n".as_slice(), "Apache-2.0"),
            (
                "CC-BY-SA-3.0.txt",
                b"CC BY-SA 3.0\n".as_slice(),
                "CC-BY-SA-3.0",
            ),
            ("CC0-1.0.txt", b"CC0 1.0\n".as_slice(), "CC0-1.0"),
            ("MIT-knn-vc.txt", b"MIT\n".as_slice(), "MIT"),
        ] {
            fs::write(base.join(name), bytes).unwrap();
            files.push(serde_json::json!({
                "name": name,
                "path": name,
                "size": bytes.len(),
                "sha256": sha_hex(bytes),
                "licence": lic,
            }));
        }
        assert_eq!(files.len(), 11);
        for entry in &files {
            let p = entry["path"].as_str().unwrap();
            assert!(!p.contains('/'), "expected flat path, got {p}");
        }
        write_manifest(&base, serde_json::Value::Array(files), 1, "float32");
        let ok = LoadedPackMeta::load(&base, &PackOverrides::default()).unwrap();
        assert_eq!(ok.manifest.files.len(), 11);
        let _ = fs::remove_dir_all(&base);
    }
}
