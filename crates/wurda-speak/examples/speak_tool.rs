//! CLI helper example for parity tests, tuning, and STOP 2 audio generation.
//! Reads a JSONL job spec and synthesizes each item with `wurda-speak`.

use std::env;
use std::fs;
use std::path::PathBuf;
use std::time::Instant;

use serde::{Deserialize, Serialize};
use wurda_speak::{FileOverride, PackOverrides, SpeakSettings, SpeechEngine, write_wav_i16};

#[derive(Deserialize)]
struct Job {
    id: String,
    ipa: String,
    kind: String, // "word" or "line"
    out_wav: PathBuf,
    #[serde(default)]
    speed: Option<f32>,
    #[serde(default)]
    style_offset: Option<usize>,
    #[serde(default)]
    r_symbol: Option<String>,
    #[serde(default)]
    mix_alpha: Option<f32>,
    #[serde(default)]
    cut_pause_fraction: Option<f64>,
    #[serde(default)]
    carrier_prefix: Option<String>,
    #[serde(default)]
    carrier_suffix: Option<String>,
    #[serde(default)]
    dump_debug_dir: Option<PathBuf>,
}

#[derive(Serialize)]
struct JobResult {
    id: String,
    out_wav: String,
    spoken_tokens: String,
    samples: usize,
    duration_sec: f64,
    synth_ms: f64,
    kokoro_ms: f64,
    resample_ms: f64,
    wavlm_ms: f64,
    knn_ms: f64,
    vocoder_ms: f64,
    peak: f32,
    rms: f32,
}

fn write_f32_bin(path: &PathBuf, data: &[f32]) {
    let mut bytes = Vec::with_capacity(data.len() * 4);
    for &v in data {
        bytes.extend_from_slice(&v.to_le_bytes());
    }
    fs::write(path, bytes).expect("write f32 bin");
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = env::args().skip(1);
    let mut pack_dir: Option<PathBuf> = None;
    let mut jobs_path: Option<PathBuf> = None;
    let mut results_path: Option<PathBuf> = None;
    let mut vocoder_override: Option<PathBuf> = None;
    let mut vocoder_size: Option<u64> = None;
    let mut vocoder_sha256: Option<String> = None;
    let mut pool_override: Option<PathBuf> = None;
    let mut pool_size: Option<u64> = None;
    let mut pool_sha256: Option<String> = None;
    let mut pool_is_f16 = false;
    let mut threads = 4usize;

    while let Some(a) = args.next() {
        match a.as_str() {
            "--pack" => pack_dir = args.next().map(PathBuf::from),
            "--jobs" => jobs_path = args.next().map(PathBuf::from),
            "--results" => results_path = args.next().map(PathBuf::from),
            "--vocoder" => vocoder_override = args.next().map(PathBuf::from),
            "--vocoder-size" => vocoder_size = args.next().and_then(|v| v.parse().ok()),
            "--vocoder-sha256" => vocoder_sha256 = args.next(),
            "--pool" => pool_override = args.next().map(PathBuf::from),
            "--pool-size" => pool_size = args.next().and_then(|v| v.parse().ok()),
            "--pool-sha256" => pool_sha256 = args.next(),
            "--pool-f16" => pool_is_f16 = true,
            "--threads" => {
                if let Some(v) = args.next() {
                    threads = v.parse()?;
                }
            }
            other => return Err(format!("unknown flag {other}").into()),
        }
    }

    let pack_dir = pack_dir.ok_or("--pack required")?;
    let jobs_path = jobs_path.ok_or("--jobs required")?;

    let vocoder = match vocoder_override {
        Some(path) => Some(FileOverride {
            path,
            size: vocoder_size.ok_or("--vocoder-size required with --vocoder")?,
            sha256: vocoder_sha256.ok_or("--vocoder-sha256 required with --vocoder")?,
        }),
        None => None,
    };
    let pool = match pool_override {
        Some(path) => Some(FileOverride {
            path,
            size: pool_size.ok_or("--pool-size required with --pool")?,
            sha256: pool_sha256.ok_or("--pool-sha256 required with --pool")?,
        }),
        None => None,
    };
    let overrides = PackOverrides {
        vocoder,
        pool,
        pool_is_f16,
    };

    let t_load = Instant::now();
    let mut engine = SpeechEngine::load_with_overrides(&pack_dir, &overrides, threads)?;
    eprintln!(
        "Loaded voice pack in {:.1} ms (pool={}x1024)",
        t_load.elapsed().as_secs_f64() * 1000.0,
        engine.meta().pool_rows
    );
    let spk = &engine.meta().manifest.speaker;
    eprintln!("Notice: {}", engine.meta().manifest.notice);
    eprintln!(
        "Speaker: {} ({}, {}, endorsed={})",
        spk.name, spk.source_dataset, spk.source_licence, spk.endorsed
    );

    let raw = fs::read_to_string(&jobs_path)?;
    let mut results = Vec::new();

    for line in raw.lines() {
        if line.trim().is_empty() {
            continue;
        }
        let job: Job = serde_json::from_str(line)?;
        let mut settings = SpeakSettings {
            intra_threads: threads,
            ..SpeakSettings::default()
        };
        if let Some(v) = job.speed {
            settings.speed = v;
        }
        if let Some(v) = job.style_offset {
            settings.style_offset = v;
        }
        if let Some(r) = &job.r_symbol
            && let Some(ch) = r.chars().next()
        {
            settings.r_symbol = ch;
        }
        if let Some(v) = job.mix_alpha {
            settings.mix_alpha = v;
        }
        if let Some(v) = job.cut_pause_fraction {
            settings.cut_pause_fraction = v;
        }
        if let Some(p) = &job.carrier_prefix {
            settings.carrier_prefix = p.clone();
        }
        if let Some(q) = &job.carrier_suffix {
            settings.carrier_suffix = q.clone();
        }

        let t0 = Instant::now();
        let is_word = job.kind == "word";
        let (samples, sr, spoken, timings) = if let Some(dump_dir) = &job.dump_debug_dir {
            fs::create_dir_all(dump_dir)?;
            let tr = engine.synthesize_debug(&job.ipa, is_word, &settings)?;
            write_f32_bin(&dump_dir.join("kokoro_24k.f32"), &tr.kokoro_24k);
            write_f32_bin(&dump_dir.join("durations.f32"), &tr.durations);
            write_f32_bin(&dump_dir.join("resampled_16k.f32"), &tr.resampled_16k);
            write_f32_bin(&dump_dir.join("wavlm_feats.f32"), &tr.wavlm_feats);
            write_f32_bin(&dump_dir.join("blended_feats.f32"), &tr.blended_feats);
            write_f32_bin(&dump_dir.join("vocoder_16k.f32"), &tr.vocoder_16k);
            let idx_json = serde_json::json!({
                "feat_frames": tr.feat_frames,
                "topk_indices": tr.topk_indices,
                "cut_window": tr.cut_window,
            });
            fs::write(
                dump_dir.join("meta.json"),
                serde_json::to_string_pretty(&idx_json)?,
            )?;
            let (_ids, tok_str) = engine
                .meta()
                .tokens
                .encode(&job.ipa, settings.r_symbol, true)?;
            (tr.final_audio, 16_000u32, tok_str, tr.timings)
        } else if is_word {
            let out = engine.speak_word(&job.ipa, &settings)?;
            (out.samples, out.sample_rate, out.spoken_tokens, out.timings)
        } else {
            let out = engine.speak_line(&job.ipa, &settings)?;
            (out.samples, out.sample_rate, out.spoken_tokens, out.timings)
        };
        let synth_ms = t0.elapsed().as_secs_f64() * 1000.0;
        write_wav_i16(&job.out_wav, &samples, sr)?;
        let peak = samples.iter().map(|v| v.abs()).fold(0.0f32, f32::max);
        let rms = (samples.iter().map(|v| v * v).sum::<f32>() / samples.len() as f32).sqrt();
        results.push(JobResult {
            id: job.id,
            out_wav: job.out_wav.display().to_string(),
            spoken_tokens: spoken,
            samples: samples.len(),
            duration_sec: samples.len() as f64 / sr as f64,
            synth_ms,
            kokoro_ms: timings.kokoro_ms,
            resample_ms: timings.resample_ms,
            wavlm_ms: timings.wavlm_ms,
            knn_ms: timings.knn_ms,
            vocoder_ms: timings.vocoder_ms,
            peak,
            rms,
        });
    }

    if let Some(rp) = results_path {
        fs::write(rp, serde_json::to_string_pretty(&results)? + "\n")?;
    } else {
        println!("{}", serde_json::to_string_pretty(&results)?);
    }
    Ok(())
}
