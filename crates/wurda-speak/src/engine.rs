//! Deterministic offline speech synthesis engine (`Kokoro 82M` + `kNN-VC` `thor5`).
//!
//! Takes IPA strings only and knows nothing about historical languages or spellings.

use std::path::Path;
use std::time::Instant;

use ort::ep::CPU;
use ort::session::Session;
use ort::session::builder::{AutoDevicePolicy, GraphOptimizationLevel};
use ort::value::Tensor;

use crate::error::SpeakError;
use crate::ipa::ensure_primary_stress;
use crate::pack::{
    FEATURE_DIM, FileStamp, KOKORO_SAMPLE_RATE, LoadedPackMeta, MAX_ONNX_BYTES, MAX_TOKENS_BYTES,
    ManifestFile, OUTPUT_SAMPLE_RATE, PackOverrides, PackVerification, PackVerificationRecord,
    STYLE_DIM, STYLE_ROWS, file_stamp_from_meta, l2_normalize_rows, load_and_prepare_pool,
    prepare_pack_header, read_and_verify_bytes, resolve_effective_verification,
    resolve_safe_pack_path, stream_verify_file,
};
use crate::resample::resample_24k_to_16k;

/// Maximum number of body tokens accepted by Kokoro (leaving room for BOS/EOS).
pub const MAX_KOKORO_TOKENS: usize = 508;

/// Default carrier prefix used around isolated single words (`xˈɔrna ˈɛk tˈawiðoː, `).
pub const DEFAULT_CARRIER_PREFIX: &str = "xˈɔrna ˈɛk tˈawiðoː, ";
/// Default carrier suffix used around isolated single words (`. ˈɛk tˈawiðoː.`).
pub const DEFAULT_CARRIER_SUFFIX: &str = ". ˈɛk tˈawiðoː.";

/// Synthesis parameters matching the `thor5` recipe.
#[derive(Debug, Clone)]
pub struct SpeakSettings {
    /// Kokoro speaking speed multiplier (default `0.85`).
    pub speed: f32,
    /// Offset added to token count when indexing the `em_alex` style table.
    pub style_offset: usize,
    /// Rhotic symbol substituted for `'r'` (`'r'` or `'ɾ'`).
    pub r_symbol: char,
    /// Fraction of the original Kokoro WavLM features kept in kNN-VC blend (`0.5`).
    pub mix_alpha: f32,
    /// Number of nearest reference frames averaged (`4`).
    pub top_k: usize,
    /// Fraction of the full post-word pause (trailing punctuation and whitespace
    /// tokens of `carrier_suffix`) included when cutting a single word (`0.35`).
    pub cut_pause_fraction: f64,
    /// Samples before word start kept at 24 kHz (`900`).
    pub lead_pad_24k: usize,
    /// Linear fade-in/fade-out length in 16 kHz samples for cut single words (`270`).
    pub fade_samples_16k: usize,
    /// Target peak amplitude after normalization (`0.85`).
    pub peak_target: f32,
    /// Carrier sentence prefix for isolated single words.
    pub carrier_prefix: String,
    /// Carrier sentence suffix for isolated single words.
    pub carrier_suffix: String,
    /// Intra-op thread count for deterministic execution (`4`).
    pub intra_threads: usize,
}

impl Default for SpeakSettings {
    fn default() -> Self {
        Self {
            speed: 0.85,
            style_offset: 0,
            r_symbol: 'r',
            mix_alpha: 0.5,
            top_k: 4,
            cut_pause_fraction: 0.35,
            lead_pad_24k: 900,
            fade_samples_16k: 270,
            peak_target: 0.85,
            carrier_prefix: DEFAULT_CARRIER_PREFIX.to_owned(),
            carrier_suffix: DEFAULT_CARRIER_SUFFIX.to_owned(),
            intra_threads: 4,
        }
    }
}

/// Per-stage wall-clock timing breakdown in milliseconds.
#[derive(Debug, Clone, Default)]
pub struct StageTimings {
    /// Kokoro 82M synthesis time.
    pub kokoro_ms: f64,
    /// 24 kHz -> 16 kHz resampling time.
    pub resample_ms: f64,
    /// WavLM 6-layer feature extraction time.
    pub wavlm_ms: f64,
    /// kNN-VC nearest-neighbor matching and blending time.
    pub knn_ms: f64,
    /// HiFi-GAN vocoder inference time.
    pub vocoder_ms: f64,
    /// Total end-to-end synthesis time.
    pub total_ms: f64,
}

/// Synthesized mono waveform returned by [`SpeechEngine`].
#[derive(Debug, Clone)]
pub struct SynthesizedAudio {
    /// Mono floating-point samples in `-1.0..=1.0`.
    pub samples: Vec<f32>,
    /// Sample rate in Hz (`16_000`).
    pub sample_rate: u32,
    /// Normalized Kokoro IPA string that was spoken.
    pub spoken_tokens: String,
    /// Per-stage wall-clock timings.
    pub timings: StageTimings,
}

/// Intermediate pipeline tensors returned by [`SpeechEngine::synthesize_debug`]
/// for stage-by-stage numerical parity checks against Python.
#[derive(Debug, Clone)]
pub struct DebugTrace {
    /// Raw Kokoro waveform at 24 kHz.
    pub kokoro_24k: Vec<f32>,
    /// Raw Kokoro token durations.
    pub durations: Vec<f32>,
    /// Resampled waveform at 16 kHz (before padding).
    pub resampled_16k: Vec<f32>,
    /// WavLM layer-6 feature matrix (`frames * 1024`).
    pub wavlm_feats: Vec<f32>,
    /// Number of WavLM feature frames.
    pub feat_frames: usize,
    /// Top-4 nearest pool frame indices per query frame (`frames * top_k`).
    pub topk_indices: Vec<usize>,
    /// Blended kNN-VC features (`frames * 1024`).
    pub blended_feats: Vec<f32>,
    /// HiFi-GAN output waveform at 16 kHz (cropped to `[1600 .. 1600 + L]`).
    pub vocoder_16k: Vec<f32>,
    /// Cut window `(start_sec, end_sec)` if synthesized inside a carrier sentence.
    pub cut_window: Option<(f64, f64)>,
    /// Final normalized mono waveform.
    pub final_audio: Vec<f32>,
    /// Per-stage wall-clock timings.
    pub timings: StageTimings,
}

/// Loaded offline speech synthesis engine.
pub struct SpeechEngine {
    meta: LoadedPackMeta,
    verification_record: Option<PackVerificationRecord>,
    kokoro: Session,
    wavlm: Session,
    vocoder: Session,
}

impl SpeechEngine {
    /// Load a voice pack from `pack_dir` using default FP32 files and full SHA-256 verification.
    pub fn load(pack_dir: &Path, intra_threads: usize) -> Result<Self, SpeakError> {
        Self::load_with_overrides(pack_dir, &PackOverrides::default(), intra_threads)
    }

    /// Load a voice pack from `pack_dir` with optional overrides and full SHA-256 verification.
    pub fn load_with_overrides(
        pack_dir: &Path,
        overrides: &PackOverrides,
        intra_threads: usize,
    ) -> Result<Self, SpeakError> {
        Self::load_with_verification(pack_dir, overrides, intra_threads, PackVerification::Full)
    }

    /// Load a voice pack from `pack_dir` using the chosen [`PackVerification`] mode.
    ///
    /// - [`PackVerification::Full`]: reads and SHA-256 verifies every file in `manifest.files`,
    ///   loading each ONNX model one at a time via `commit_from_memory` and dropping its buffer
    ///   immediately to avoid TOCTOU races and limit peak memory.
    /// - [`PackVerification::SkipSha256`]: binds the supplied [`PackVerificationRecord`] into
    ///   this load call, enforces manifest SHA-256, safe paths, regular files, size bounds, and
    ///   recorded timestamps (using `file.metadata()` on open handles for tables and pool), then
    ///   loads all three ONNX models via `commit_from_file` and the speaker pool in parallel to
    ///   keep peak memory below about 1.3 GB. On non-Unix platforms, falls back to `Full`.
    pub fn load_with_verification(
        pack_dir: &Path,
        overrides: &PackOverrides,
        intra_threads: usize,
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

        let env = ort::init()
            .build()
            .map_err(|e| SpeakError::Inference(format!("ort init failed: {e}")))?;

        let make_builder = || -> Result<ort::session::builder::SessionBuilder, SpeakError> {
            Session::builder(&env)
                .map_err(|e| SpeakError::Inference(format!("session builder failed: {e}")))?
                .with_auto_device(AutoDevicePolicy::PreferCPU)
                .map_err(|e| SpeakError::Inference(format!("auto device policy failed: {e}")))?
                .with_execution_providers([CPU::default().build()])
                .map_err(|e| SpeakError::Inference(format!("cpu ep failed: {e}")))?
                .with_optimization_level(GraphOptimizationLevel::Level3)
                .map_err(|e| SpeakError::Inference(format!("opt level failed: {e}")))?
                .with_intra_threads(intra_threads)
                .map_err(|e| SpeakError::Inference(format!("thread count failed: {e}")))
        };

        match effective {
            PackVerification::Full => {
                let mut stamps: Vec<FileStamp> = header.table_stamps;
                // Verify all remaining non-model/non-table entries (attribution and licence texts).
                for entry in &header.manifest.files {
                    if matches!(
                        entry.name.as_str(),
                        "kokoro_d.onnx"
                            | "wavlm_enc6.onnx"
                            | "hifigan_vocoder.onnx"
                            | "kokoro_tokens.txt"
                            | "em_alex.bin"
                            | "thorsten_pool.bin"
                    ) {
                        continue;
                    }
                    let resolved = resolve_safe_pack_path(&header.pack_root, &entry.path)?;
                    let meta = stream_verify_file(
                        &resolved,
                        entry.size,
                        &entry.sha256,
                        MAX_TOKENS_BYTES,
                        &entry.name,
                    )?;
                    stamps.push(file_stamp_from_meta(&entry.path, &meta));
                }

                let pool = load_and_prepare_pool(
                    &header.pool_path,
                    &header.manifest,
                    overrides,
                    Some(find_entry("thorsten_pool.bin")?),
                    header.pool_is_f16,
                    PackVerification::Full,
                )?;
                if let Some(ps) = pool.stamp {
                    stamps.push(ps);
                }

                let load_model_mem =
                    |path: &Path,
                     size: u64,
                     sha: &str,
                     label: &str|
                     -> Result<(Session, std::fs::Metadata), SpeakError> {
                        let (bytes, meta) =
                            read_and_verify_bytes(path, size, sha, MAX_ONNX_BYTES, label)?;
                        let session = make_builder()?.commit_from_memory(&bytes).map_err(|e| {
                            SpeakError::Inference(format!("load {label} failed: {e}"))
                        })?;
                        drop(bytes);
                        Ok((session, meta))
                    };

                let kok_entry = find_entry("kokoro_d.onnx")?;
                let (kokoro, kok_meta) = load_model_mem(
                    &header.kokoro_onnx,
                    kok_entry.size,
                    &kok_entry.sha256,
                    "kokoro_d.onnx",
                )?;
                stamps.push(file_stamp_from_meta(&kok_entry.path, &kok_meta));
                let wav_entry = find_entry("wavlm_enc6.onnx")?;
                let (wavlm, wav_meta) = load_model_mem(
                    &header.wavlm_onnx,
                    wav_entry.size,
                    &wav_entry.sha256,
                    "wavlm_enc6.onnx",
                )?;
                stamps.push(file_stamp_from_meta(&wav_entry.path, &wav_meta));
                let vocoder = match &overrides.vocoder {
                    Some(ov) => {
                        let (sess, _meta) =
                            load_model_mem(&ov.path, ov.size, &ov.sha256, "vocoder_override")?;
                        sess
                    }
                    None => {
                        let voc_entry = find_entry("hifigan_vocoder.onnx")?;
                        let (sess, voc_meta) = load_model_mem(
                            &header.vocoder_onnx,
                            voc_entry.size,
                            &voc_entry.sha256,
                            "hifigan_vocoder.onnx",
                        )?;
                        stamps.push(file_stamp_from_meta(&voc_entry.path, &voc_meta));
                        sess
                    }
                };

                let verification_record = if overrides.vocoder.is_none() && overrides.pool.is_none()
                {
                    stamps.sort_by(|a, b| a.path.cmp(&b.path));
                    Some(PackVerificationRecord {
                        format_version: 1,
                        manifest_sha256: header.manifest_sha256,
                        files: stamps,
                    })
                } else {
                    None
                };

                let meta = LoadedPackMeta {
                    pool_rows: header.manifest.pool.rows,
                    manifest: header.manifest,
                    kokoro_onnx: header.kokoro_onnx,
                    wavlm_onnx: header.wavlm_onnx,
                    vocoder_onnx: header.vocoder_onnx,
                    tokens: header.tokens,
                    style_table: header.style_table,
                    pool_norm: pool.norm,
                    pool_raw: pool.raw,
                };
                Ok(Self {
                    meta,
                    verification_record,
                    kokoro,
                    wavlm,
                    vocoder,
                })
            }
            PackVerification::SkipSha256(record) => {
                let pool_entry = find_entry("thorsten_pool.bin").ok();
                let (kok_res, wav_res, voc_res, pool_res) = std::thread::scope(|scope| {
                    let h_kok = scope.spawn(|| {
                        make_builder()?
                            .commit_from_file(&header.kokoro_onnx)
                            .map_err(|e| {
                                SpeakError::Inference(format!("load kokoro_d.onnx failed: {e}"))
                            })
                    });
                    let h_wav = scope.spawn(|| {
                        make_builder()?
                            .commit_from_file(&header.wavlm_onnx)
                            .map_err(|e| {
                                SpeakError::Inference(format!("load wavlm_enc6.onnx failed: {e}"))
                            })
                    });
                    let h_voc = scope.spawn(|| match &overrides.vocoder {
                        Some(ov) => {
                            let (bytes, _meta) = read_and_verify_bytes(
                                &ov.path,
                                ov.size,
                                &ov.sha256,
                                MAX_ONNX_BYTES,
                                "vocoder_override",
                            )?;
                            make_builder()?.commit_from_memory(&bytes).map_err(|e| {
                                SpeakError::Inference(format!("load vocoder_override failed: {e}"))
                            })
                        }
                        None => make_builder()?
                            .commit_from_file(&header.vocoder_onnx)
                            .map_err(|e| {
                                SpeakError::Inference(format!(
                                    "load hifigan_vocoder.onnx failed: {e}"
                                ))
                            }),
                    });
                    let h_pool = scope.spawn(|| {
                        load_and_prepare_pool(
                            &header.pool_path,
                            &header.manifest,
                            overrides,
                            pool_entry,
                            header.pool_is_f16,
                            PackVerification::SkipSha256(record),
                        )
                    });
                    (
                        h_kok.join().unwrap_or_else(|_| {
                            Err(SpeakError::Inference(
                                "kokoro loader thread panicked".to_owned(),
                            ))
                        }),
                        h_wav.join().unwrap_or_else(|_| {
                            Err(SpeakError::Inference(
                                "wavlm loader thread panicked".to_owned(),
                            ))
                        }),
                        h_voc.join().unwrap_or_else(|_| {
                            Err(SpeakError::Inference(
                                "vocoder loader thread panicked".to_owned(),
                            ))
                        }),
                        h_pool.join().unwrap_or_else(|_| {
                            Err(SpeakError::Inference(
                                "pool loader thread panicked".to_owned(),
                            ))
                        }),
                    )
                });

                let kokoro = kok_res?;
                let wavlm = wav_res?;
                let vocoder = voc_res?;
                let pool = pool_res?;

                let meta = LoadedPackMeta {
                    pool_rows: header.manifest.pool.rows,
                    manifest: header.manifest,
                    kokoro_onnx: header.kokoro_onnx,
                    wavlm_onnx: header.wavlm_onnx,
                    vocoder_onnx: header.vocoder_onnx,
                    tokens: header.tokens,
                    style_table: header.style_table,
                    pool_norm: pool.norm,
                    pool_raw: pool.raw,
                };
                Ok(Self {
                    meta,
                    verification_record: None,
                    kokoro,
                    wavlm,
                    vocoder,
                })
            }
        }
    }

    /// Loaded pack metadata.
    pub fn meta(&self) -> &LoadedPackMeta {
        &self.meta
    }

    /// Verification record produced from the open file handles hashed during
    /// [`PackVerification::Full`] loading (without overrides).
    pub fn verification_record(&self) -> Option<&PackVerificationRecord> {
        self.verification_record.as_ref()
    }

    /// Synthesize a standalone word inside a carrier sentence, converting the
    /// whole sentence first and cutting afterwards at `settings.cut_pause_fraction`.
    pub fn speak_word(
        &mut self,
        word_ipa: &str,
        settings: &SpeakSettings,
    ) -> Result<SynthesizedAudio, SpeakError> {
        let (trace, spoken) = self.synthesize_internal(word_ipa, true, settings)?;
        Ok(SynthesizedAudio {
            samples: trace.final_audio,
            sample_rate: OUTPUT_SAMPLE_RATE,
            spoken_tokens: spoken,
            timings: trace.timings,
        })
    }

    /// Synthesize a full line or phrase directly.
    pub fn speak_line(
        &mut self,
        line_ipa: &str,
        settings: &SpeakSettings,
    ) -> Result<SynthesizedAudio, SpeakError> {
        let (trace, spoken) = self.synthesize_internal(line_ipa, false, settings)?;
        Ok(SynthesizedAudio {
            samples: trace.final_audio,
            sample_rate: OUTPUT_SAMPLE_RATE,
            spoken_tokens: spoken,
            timings: trace.timings,
        })
    }

    /// Run synthesis and return all intermediate tensors for parity testing.
    pub fn synthesize_debug(
        &mut self,
        ipa: &str,
        as_single_word: bool,
        settings: &SpeakSettings,
    ) -> Result<DebugTrace, SpeakError> {
        let (trace, _) = self.synthesize_internal(ipa, as_single_word, settings)?;
        Ok(trace)
    }

    fn synthesize_internal(
        &mut self,
        ipa: &str,
        as_single_word: bool,
        settings: &SpeakSettings,
    ) -> Result<(DebugTrace, String), SpeakError> {
        let t_total = Instant::now();
        let (prefix_ids, _prefix_str) = if as_single_word {
            self.meta
                .tokens
                .encode(&settings.carrier_prefix, settings.r_symbol, false)?
        } else {
            (Vec::new(), String::new())
        };
        let word_input = if as_single_word {
            ensure_primary_stress(ipa)
        } else {
            ipa.to_owned()
        };
        let (word_ids, word_str) = self
            .meta
            .tokens
            .encode(&word_input, settings.r_symbol, true)?;
        let (suffix_ids, suffix_str) = if as_single_word {
            self.meta
                .tokens
                .encode(&settings.carrier_suffix, settings.r_symbol, false)?
        } else {
            (Vec::new(), String::new())
        };

        let mut tokens =
            Vec::with_capacity(prefix_ids.len() + word_ids.len() + suffix_ids.len() + 2);
        tokens.push(0i64);
        tokens.extend_from_slice(&prefix_ids);
        tokens.extend_from_slice(&word_ids);
        tokens.extend_from_slice(&suffix_ids);
        tokens.push(0i64);

        let body_len = tokens.len() - 2;
        if body_len == 0 {
            return Err(SpeakError::EmptyInput);
        }
        if body_len > MAX_KOKORO_TOKENS {
            return Err(SpeakError::InputTooLong {
                tokens: body_len,
                limit: MAX_KOKORO_TOKENS,
            });
        }
        let style_row = (body_len + settings.style_offset).min(STYLE_ROWS - 1);
        let style =
            self.meta.style_table[style_row * STYLE_DIM..(style_row + 1) * STYLE_DIM].to_vec();

        let t_kok = Instant::now();
        let t_len = tokens.len();
        let kok_out = self
            .kokoro
            .run(ort::inputs![
                "tokens" => Tensor::from_array(([1usize, t_len], tokens))
                    .map_err(|e| SpeakError::Inference(e.to_string()))?,
                "style" => Tensor::from_array(([1usize, STYLE_DIM], style))
                    .map_err(|e| SpeakError::Inference(e.to_string()))?,
                "speed" => Tensor::from_array(([1usize], vec![settings.speed]))
                    .map_err(|e| SpeakError::Inference(e.to_string()))?,
            ])
            .map_err(|e| SpeakError::Inference(format!("kokoro run failed: {e}")))?;

        if kok_out.len() < 2 {
            return Err(SpeakError::InvalidAudio(
                "kokoro returned fewer than 2 outputs (missing durations)".to_owned(),
            ));
        }
        let (_, audio24_slice) = kok_out[0]
            .try_extract_tensor::<f32>()
            .map_err(|e| SpeakError::Inference(format!("kokoro audio extract failed: {e}")))?;
        let (_, durs_slice) = kok_out[kok_out.len() - 1]
            .try_extract_tensor::<f32>()
            .map_err(|e| SpeakError::Inference(format!("kokoro durations extract failed: {e}")))?;
        let kokoro_24k = audio24_slice.to_vec();
        let durations = durs_slice.to_vec();
        drop(kok_out);
        let kokoro_ms = t_kok.elapsed().as_secs_f64() * 1000.0;

        if kokoro_24k.is_empty() {
            return Err(SpeakError::InvalidAudio(
                "kokoro produced 0 samples".to_owned(),
            ));
        }

        // Compute word cut window from Kokoro durations BEFORE voice conversion.
        let cut_window = if as_single_word {
            let dur_sum: f64 = durations.iter().map(|&d| d as f64).sum();
            if dur_sum <= 0.0 {
                return Err(SpeakError::InvalidAudio(
                    "non-positive duration sum".to_owned(),
                ));
            }
            let scale = (kokoro_24k.len() as f64) / dur_sum / (KOKORO_SAMPLE_RATE as f64);
            let mut cum = Vec::with_capacity(durations.len() + 1);
            cum.push(0.0f64);
            let mut acc = 0.0f64;
            for &d in &durations {
                acc += d as f64;
                cum.push(acc * scale);
            }
            let b = 1 + prefix_ids.len();
            let e = b + word_ids.len();
            if e + 1 >= cum.len() {
                return Err(SpeakError::InvalidAudio(format!(
                    "duration array len {} too short for cut indices [{b}, {e}]",
                    cum.len()
                )));
            }
            let lead = (settings.lead_pad_24k as f64) / (KOKORO_SAMPLE_RATE as f64);
            let start_sec = (cum[b] - lead).max(0.0);
            let pause_end = (e + pause_token_count(&suffix_str)).min(cum.len() - 1);
            let end_sec = cum[e] + settings.cut_pause_fraction * (cum[pause_end] - cum[e]);
            Some((start_sec, end_sec))
        } else {
            None
        };

        // Resample whole sentence 24 kHz -> 16 kHz, normalize peak? No, python vc2.py keeps raw resampled.
        let t_res = Instant::now();
        let resampled_16k = resample_24k_to_16k(&kokoro_24k);
        let l16 = resampled_16k.len();
        const PAD: usize = 1600;
        let mut padded = Vec::with_capacity(l16 + 2 * PAD);
        padded.resize(PAD, 0.0f32);
        padded.extend_from_slice(&resampled_16k);
        padded.resize(l16 + 2 * PAD, 0.0f32);
        let resample_ms = t_res.elapsed().as_secs_f64() * 1000.0;

        let t_wavlm = Instant::now();
        let padded_len = padded.len();
        let enc_out = self
            .wavlm
            .run(ort::inputs![
                "x" => Tensor::from_array(([1usize, padded_len], padded))
                    .map_err(|e| SpeakError::Inference(e.to_string()))?,
            ])
            .map_err(|e| SpeakError::Inference(format!("wavlm run failed: {e}")))?;

        let (fshape, feat_slice) = enc_out[0]
            .try_extract_tensor::<f32>()
            .map_err(|e| SpeakError::Inference(format!("wavlm extract failed: {e}")))?;
        let feat_frames = fshape.get(1).copied().unwrap_or(0) as usize;
        if feat_frames == 0 || feat_slice.len() != feat_frames * FEATURE_DIM {
            return Err(SpeakError::InvalidAudio(format!(
                "unexpected wavlm output shape {fshape:?}"
            )));
        }
        let wavlm_feats = feat_slice.to_vec();
        drop(enc_out);
        let wavlm_ms = t_wavlm.elapsed().as_secs_f64() * 1000.0;

        // kNN-VC matching + linear blend (8-lane unrolled dot product, deterministic scoped threads).
        let t_knn = Instant::now();
        let q_norm = l2_normalize_rows(&wavlm_feats, FEATURE_DIM);
        if self.meta.pool_rows == 0 {
            return Err(SpeakError::InvalidPack("empty reference pool".to_owned()));
        }
        let k = settings.top_k.max(1).min(self.meta.pool_rows);
        let alpha = settings.mix_alpha;
        let one_minus_alpha = 1.0 - alpha;
        let inv_k = 1.0 / (k as f32);
        let pool_norm = &self.meta.pool_norm;
        let pool_raw = &self.meta.pool_raw;
        let pool_rows = self.meta.pool_rows;

        let mut topk_indices = vec![0usize; feat_frames * k];
        let mut blended_feats = vec![0.0f32; feat_frames * FEATURE_DIM];
        let n_threads = settings.intra_threads.max(1).min(feat_frames.max(1));
        let frames_per_chunk = feat_frames.div_ceil(n_threads);

        std::thread::scope(|scope| {
            let mut idx_rest = topk_indices.as_mut_slice();
            let mut out_rest = blended_feats.as_mut_slice();
            let mut q_start = 0usize;
            while q_start < feat_frames {
                let take = frames_per_chunk.min(feat_frames - q_start);
                let (idx_chunk, idx_next) = idx_rest.split_at_mut(take * k);
                let (out_chunk, out_next) = out_rest.split_at_mut(take * FEATURE_DIM);
                idx_rest = idx_next;
                out_rest = out_next;
                let qn_slice = &q_norm[q_start * FEATURE_DIM..(q_start + take) * FEATURE_DIM];
                let qraw_slice =
                    &wavlm_feats[q_start * FEATURE_DIM..(q_start + take) * FEATURE_DIM];
                scope.spawn(move || {
                    let mut best: Vec<(f32, usize)> = Vec::with_capacity(k + 1);
                    for lt in 0..take {
                        let qrow = &qn_slice[lt * FEATURE_DIM..(lt + 1) * FEATURE_DIM];
                        let (qchunks, _) = qrow.as_chunks::<8>();
                        best.clear();
                        for p in 0..pool_rows {
                            let prow = &pool_norm[p * FEATURE_DIM..(p + 1) * FEATURE_DIM];
                            let mut s0 = 0.0f32;
                            let mut s1 = 0.0f32;
                            let mut s2 = 0.0f32;
                            let mut s3 = 0.0f32;
                            let mut s4 = 0.0f32;
                            let mut s5 = 0.0f32;
                            let mut s6 = 0.0f32;
                            let mut s7 = 0.0f32;
                            let (pchunks, _) = prow.as_chunks::<8>();
                            for (qa, pa) in qchunks.iter().zip(pchunks.iter()) {
                                s0 += qa[0] * pa[0];
                                s1 += qa[1] * pa[1];
                                s2 += qa[2] * pa[2];
                                s3 += qa[3] * pa[3];
                                s4 += qa[4] * pa[4];
                                s5 += qa[5] * pa[5];
                                s6 += qa[6] * pa[6];
                                s7 += qa[7] * pa[7];
                            }
                            let dot = ((s0 + s1) + (s2 + s3)) + ((s4 + s5) + (s6 + s7));
                            if best.len() < k {
                                best.push((dot, p));
                                best.sort_by(|a, b| {
                                    b.0.total_cmp(&a.0).then_with(|| a.1.cmp(&b.1))
                                });
                            } else if dot > best[k - 1].0 {
                                best[k - 1] = (dot, p);
                                best.sort_by(|a, b| {
                                    b.0.total_cmp(&a.0).then_with(|| a.1.cmp(&b.1))
                                });
                            }
                        }
                        let out_row = &mut out_chunk[lt * FEATURE_DIM..(lt + 1) * FEATURE_DIM];
                        let orig_row = &qraw_slice[lt * FEATURE_DIM..(lt + 1) * FEATURE_DIM];
                        for (slot, &(_, idx)) in best.iter().enumerate() {
                            idx_chunk[lt * k + slot] = idx;
                            let srow = &pool_raw[idx * FEATURE_DIM..(idx + 1) * FEATURE_DIM];
                            for d in 0..FEATURE_DIM {
                                out_row[d] += srow[d];
                            }
                        }
                        for d in 0..FEATURE_DIM {
                            out_row[d] =
                                one_minus_alpha * (out_row[d] * inv_k) + alpha * orig_row[d];
                        }
                    }
                });
                q_start += take;
            }
        });

        let knn_ms = t_knn.elapsed().as_secs_f64() * 1000.0;
        let t_voc = Instant::now();
        let voc_out = self
            .vocoder
            .run(ort::inputs![
                "x" => Tensor::from_array(([1usize, feat_frames, FEATURE_DIM], blended_feats.clone()))
                    .map_err(|e| SpeakError::Inference(e.to_string()))?,
            ])
            .map_err(|e| SpeakError::Inference(format!("vocoder run failed: {e}")))?;

        let (_, wav_slice) = voc_out[0]
            .try_extract_tensor::<f32>()
            .map_err(|e| SpeakError::Inference(format!("vocoder extract failed: {e}")))?;
        let start = PAD.min(wav_slice.len());
        let end = (PAD + l16).min(wav_slice.len());
        let vocoder_16k = wav_slice[start..end].to_vec();
        drop(voc_out);
        let vocoder_ms = t_voc.elapsed().as_secs_f64() * 1000.0;

        // Cut single word AFTER voice conversion and apply linear fades.
        let mut final_audio = if let Some((s_sec, e_sec)) = cut_window {
            let a = (s_sec * OUTPUT_SAMPLE_RATE as f64) as usize;
            let b = (e_sec * OUTPUT_SAMPLE_RATE as f64) as usize;
            if a >= vocoder_16k.len() || b <= a {
                return Err(SpeakError::InvalidAudio(format!(
                    "cut window [{a}..{b}] is empty for audio length {}",
                    vocoder_16k.len()
                )));
            }
            let b = b.min(vocoder_16k.len());
            let mut slice = vocoder_16k[a..b].to_vec();
            let fade = settings.fade_samples_16k.min(slice.len() / 2);
            if fade > 1 {
                let denom = (fade - 1) as f32;
                for i in 0..fade {
                    let g = (i as f32) / denom;
                    slice[i] *= g;
                    let tail = slice.len() - fade + i;
                    slice[tail] *= 1.0 - g;
                }
            }
            slice
        } else {
            vocoder_16k.clone()
        };

        // Peak-normalize deterministically.
        let peak = final_audio
            .iter()
            .map(|v| {
                if v.is_finite() {
                    v.abs()
                } else {
                    f32::INFINITY
                }
            })
            .fold(0.0f32, f32::max);
        if !peak.is_finite() {
            return Err(SpeakError::InvalidAudio(
                "non-finite waveform sample".to_owned(),
            ));
        }
        if peak > 0.0 {
            let scale = settings.peak_target / peak;
            for s in &mut final_audio {
                *s *= scale;
            }
        }

        let total_ms = t_total.elapsed().as_secs_f64() * 1000.0;
        let spoken = word_str;

        Ok((
            DebugTrace {
                kokoro_24k,
                durations,
                resampled_16k,
                wavlm_feats,
                feat_frames,
                topk_indices,
                blended_feats,
                vocoder_16k,
                cut_window,
                final_audio,
                timings: StageTimings {
                    kokoro_ms,
                    resample_ms,
                    wavlm_ms,
                    knn_ms,
                    vocoder_ms,
                    total_ms,
                },
            },
            spoken,
        ))
    }
}

/// Counts leading punctuation and whitespace tokens in a normalized carrier suffix
/// so the post-word cut spans the full pause (for example `". "` -> 2 tokens),
/// always returning at least 1.
pub(crate) fn pause_token_count(carrier_suffix_normalized: &str) -> usize {
    let count = carrier_suffix_normalized
        .chars()
        .take_while(|c| matches!(c, '.' | ',' | '!' | '?' | ';' | ':' | ' '))
        .count();
    count.max(1)
}

#[cfg(test)]
mod tests {
    use super::pause_token_count;

    #[test]
    fn counts_leading_pause_tokens_in_carrier_suffix() {
        assert_eq!(pause_token_count(". ˈɛk tˈawiðoː."), 2);
        assert_eq!(pause_token_count("."), 1);
        assert_eq!(pause_token_count(",  x"), 3);
        assert_eq!(pause_token_count("abc"), 1);
        assert_eq!(pause_token_count(""), 1);
    }

    #[test]
    fn rejects_empty_and_overlong_token_inventory_inputs() {
        use crate::error::SpeakError;
        use crate::ipa::TokenInventory;
        let inv = TokenInventory::from_text("a 43\n  16\n").unwrap();
        assert!(matches!(
            inv.encode("", 'r', true),
            Err(SpeakError::EmptyInput)
        ));
        assert!(inv.encode("   ", 'r', true).is_ok()); // spaces encode as token 16
        assert!(matches!(
            inv.encode("a", 'r', true).map(|(ids, _)| ids.len()),
            Ok(1)
        ));
    }
}
