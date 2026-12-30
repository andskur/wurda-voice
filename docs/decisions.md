# Design decisions

## Reuse `wurda-alphabet::Alphabet::segment`

Decision: `wurda-pronounce` calls `Alphabet::segment(phonology_profile, word, true)` instead of copying `data/phonology/*.toml` or `data/sounds.toml`.

Why: One source of truth for normalisation, longest-match segmentation, and articulatory features. Old spelling rules and rune writing stay in sync without duplicating tables.

## Preserve original input slices alongside sound IDs

Decision: After calling `Alphabet::segment`, `wurda-pronounce` reads each unit's byte span in the caller's input (lowercased NFC) and stores it as `original` on the working segment.

Why: `wurda-alphabet` collapses distinctions that do not change rune choice (for example Old Norse `ð` and `þ` both map to sound `θ`, and `v` maps to `w`). Carrying `original` lets pronunciation rules inspect the original letter without modifying `wurda-alphabet`'s phonology tables or rune writing behavior.

## Three-stage declarative language files

Decision: Each language has one TOML file under `crates/wurda-pronounce/data/languages/` with `[defaults]`, `[[sound_rule]]`, `[syllables]`, and `[stress]`.

Why: Easy to read, review, schema-check, and cite source-by-source. All five languages share one small engine.

## Refuse instead of guessing

Decision: Sound rules support `action = { refuse = { reason = "..." } }` and optional `word_guard = { lacks_any_char = [...] }`. If any word in a text is `Undecided`, `TextPronunciation::ipa` is `None`.

Why: Unmarked vowel length (such as Richthofen's Old Frisian headwords) or undecided spelling must never produce a fabricated pronunciation.

## `WURDAVP\0` binary rule pack

Decision: `build.rs` validates TOML against Draft 2020-12 JSON Schemas and compiles `data/` into `builtin.wurda-vp` using `postcard` and SHA-256, matching `wurda-prosody`.

Why: Runtime binaries stay fast, deterministic, and free of TOML and JSON Schema dependencies.

## Sibling path dependency until first crates.io release

Decision: During development before `wurda-alphabet` 0.7.0 is published, workspace `Cargo.toml` uses `wurda-alphabet = { path = "../wurda-alphabet" }`, and CI checks out the pinned `wurda-alphabet` commit via `wurda-ci`.

Why: Reuses the new `Alphabet::segment` API immediately without publishing crates before the release gate.

## `wasm32-unknown-unknown` check scoped to `wurda-pronounce`

Decision: CI passes `wasm-args: "-p wurda-pronounce"`.

Why: `wurda-pronounce` is pure rules with no I/O or native libraries and stays wasm-compatible. `wurda-speak` will run offline speech models natively in a later change.

## ONNX runtime choice: `ort` over `tract`

Decision: `wurda-speak` uses `ort` (`2.0.0-rc.15`, ONNX Runtime 1.31) instead of `tract-onnx` (`0.23.12`).

Measured comparison on macOS (Apple Silicon, FP32 reference pack):

| Metric | `ort` `2.0.0-rc.15` | `tract-onnx` `0.23.12` |
| --- | --- | --- |
| Release build time | 28 s | 4 m 54 s |
| Binary size | 26 MB | 27 MB |
| `kokoro_d.onnx` | OK (3.0 to 3.4 s) | FAILED (`/text_encoder/TopK`: `TDim is not a number`) |
| `wavlm_enc6.onnx` | OK (1.2 to 1.5 s) | OK (optimize+run 796 ms) |
| `hifigan_vocoder.onnx` | OK (0.41 s) | OK (optimize+run 145 ms) |
| Peak RSS (word / line) | 2.11 GB cold / 1.99 GB warm (CoreML EP); 1.06 GB / 1.22 GB (CPU EP) | 1.28 GB (without Kokoro) |
| Platform support | Apple Silicon macOS, Linux, Windows prebuilt binaries (Intel macOS not covered by pyke prebuilt) | Pure Rust (cannot run Kokoro) |

Why: `tract-onnx` cannot optimize or execute `kokoro_d.onnx` due to dynamic `TopK` shape inference. `ort` runs all three networks cleanly, compiles 10x faster, produces a smaller binary, and supports macOS, Linux, and Windows.

Note on `deny.toml`: `CDLA-Permissive-2.0` is added for build-time dependency `webpki-root-certs` (pulled in by `ureq` inside `ort-sys` when downloading ONNX Runtime).

## Kokoro internal random noise and repeatability

Decision: `scripts/build_voice_pack.py` replaces the two random nodes in `kokoro_d.onnx` (`RandomUniformLike` and `RandomNormalLike`) with fixed-seed deterministic constant subgraphs (`default_rng(0)` and a tiled `default_rng(1)` table), and `wurda-speak` sets `.with_auto_device(AutoDevicePolicy::PreferCPU)` with `CPU::default().build()` and 4 intra-op threads.

Why:
- Earlier runs with upstream `kokoro_d.onnx` varied between repeated calls (`cos = 0.955`), which also polluted the FP32 vs half-size comparison (`cos = 0.57` to `0.93`).
- `ort` `2.0.0-rc.15` defaults to `AutoDevicePolicy::MaxEfficiency`, which automatically registered `CoreMLExecutionProvider` on macOS even when `CPU::default().build()` was passed. That caused WavLM identical-input parity to drift to `cos = 0.999777` (`max_abs = 1.81`), matching Python CoreML (`cos = 0.99999972`) rather than PyTorch/Python CPU (`cos = 0.9999999999`).
- Setting `AutoDevicePolicy::PreferCPU` gives exact parity and faster startup:
  - Pack load time: 26.5 s (CoreML partition compile) down to 1.6 s (CPU EP).
  - `kokoro_24k` and `durations` parity vs Python CPU: `max_abs = 0.000000`, `cos = 1.00000000`.
  - Identical-input WavLM parity vs Python CPU (`pgm_word` and `gallehus_line`): `max_abs = 0.000000`, `cos = 1.0000000000`.
  - Remaining end-to-end difference: pure-Rust windowed-sinc 24 kHz to 16 kHz resampler vs Python `soxr` (`cos = 0.99974` / `0.99968`).
  - Repeatability (`A -> B -> A` on final merged code with `0.35 * full_pause` cut fix and flat `2026.12.3` pack, same machine): bit-identical WAV SHA-256 (`562a7bddad1f6ca0eb6be28bae61fa0fd8f8103ca54701e34be8ee32bc27cc7a`, replacing pre-cut-fix `fa8ee3141d79b1254b582475a4154928a6e5dab8330fa38500f4ea52bafae714`). Output is guaranteed bit-identical for the same program build on the same machine, not across different builds: `562a7bdd...` differs from an earlier build's file of the same word with the same cut fix (`03b606f9...`) by at most 1 step of 16-bit rounding (inaudible, but build-dependent).
  - Valid deterministic FP32 vs half-size (`thorsten_pool_f16.bin` + `hifigan_vocoder_f16.onnx`, 20 pairs): median waveform `cos = 0.999999` (min `0.972708` on `ofs` `thū`, max `1.000000`).
  - Why `thū` scored `0.972708` while all other 19 pairs were `>= 0.999567`: testing each component separately showed `pool32 + voc16` gave `wav_cos = 0.999962` with zero changed top-4 neighbors, while `pool16 + voc32` gave `wav_cos = 0.972623` (`blended_cos = 0.999948`) because one single frame right after the word window (frame 80, word window `63..78`, inside HiFi-GAN's convolutional receptive field) flipped a nearly tied kNN-VC neighbor under f16 quantization, shifting the phase on the tail of short `uː`.

## Single-word tuning, full-pause cut fix, and stage timings

Decision: `SpeakSettings::default()` uses `speed = 0.85`, `r_symbol = 'r'`, `mix_alpha = 0.50`, `cut_pause_fraction = 0.35` over the full trailing pause (leading punctuation and whitespace tokens of `carrier_suffix`, for example `". "`), with stress marks moved immediately before the first vowel of each syllable and `ˈ` ensured on any unstressed standalone single word.

Why the cut fix was needed:
- Previously `cut_window` measured only the single `'.'` token (`25 ms` median) instead of the full `". "` pause (`75 ms` median). At `0.40 * dot` (`10 ms`), the `270`-sample (`16.9 ms`) final fade started `6.9 ms` before word end, cutting into the end of short words like `dýr` (`0.223 s`, pre-fade RMS ratio `0.339`).
- Across all 50 words, measuring `cut_pause_fraction` over the full `". "` pause gave:
  - `0.35 * full_pause` (~26 ms after word end on a 75 ms pause): `med_pre = 0.050`, `max_pre = 0.226`, `med_tail = 0.061`, `0/50` leaking next carrier word, `dýr` pre-fade ratio `0.168`.
  - `0.50 * full_pause`: `6/50` leaking (`max_tail = 0.439`).
  - `0.55 * full_pause`: `18/50` leaking (`max_tail = 0.512`).
- `0.35 * full_pause` keeps the entire `16.9 ms` fade after word end without leaking the next carrier word.

50-word tuning sweep (Allosaurus/panphon weighted feature edit distance, rough guide only; final default uses `cut_pause_fraction = 0.35` over the full trailing pause):
- `cut_040` (`cut = 0.40` of dot token): avg WED `4.2158` (short/mono `4.1459`) -- best dot-only variant; superseded by `0.35` of full `". "` pause
- `base_r` (`cut = 0.55`): avg WED `4.3634` (short/mono `4.8482`)
- `base_tap` (`r = ɾ`): avg WED `4.5644`
- `alpha_065`: avg WED `4.6635`
- `slow_075`: avg WED `4.8489`
- `slow_068`: avg WED `5.2215`

kNN-VC matching uses an 8-lane unrolled `chunks_exact(8)` dot product parallelized deterministically over disjoint query-frame slices via `std::thread::scope` (no `unsafe`), cutting `knn_ms` from ~4.7 s to ~0.3 s.

Median per-stage timings (macOS ARM64 CPU EP, 4 intra-op threads):
- Standalone word (n=50): Kokoro `2020.8 ms`, resample `2.5 ms`, WavLM `482.8 ms`, kNN-VC `312.7 ms`, HiFi-GAN `1227.8 ms`, total `4221.3 ms`. Peak RSS: `1055.7 MB`.
- Line (n=10): Kokoro `1384.1 ms`, resample `2.2 ms`, WavLM `391.7 ms`, kNN-VC `283.8 ms`, HiFi-GAN `1014.6 ms`, total `2836.9 ms`. Peak RSS: `1216.5 MB`.
