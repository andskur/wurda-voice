# Changelog

All notable changes to `wurda-voice` are documented in this file.

## [0.2.0] - 2027-01-02

`wurda-pronounce` remains at `0.1.0`.

### Added

- `PackVerification` (`Full` default, `SkipSha256(&PackVerificationRecord)` opt-in, marked `#[non_exhaustive]`) for `LoadedPackMeta::load_with_verification` and `SpeechEngine::load_with_verification`.
- `PackVerificationRecord`, `FileStamp` (both `#[non_exhaustive]`), `manifest_sha256`, `verify_pack_files_full`, and `SpeechEngine::verification_record()` to save and check manifest SHA-256, file sizes, and modification/change times in a sidecar `<dir>.verified.json` file. Records can only be produced by full SHA-256 verification.

### Changed

- `PackVerification::Full` now verifies every entry in `manifest.files` (including attribution and licence files), takes stamps from the open file handle, and loads ONNX models one at a time via `commit_from_memory`, dropping each buffer immediately to reduce peak memory.
- `PackVerification::SkipSha256(&record)` binds the verification record into the load call, checks manifest SHA-256, safe relative paths, regular files, size bounds, exact manifest sizes, and recorded timestamps (using `file.metadata()` on open handles for tables and pool), and always SHA-256 verifies explicit `FileOverride` inputs. On non-Unix platforms without `ctime`, it always runs `Full`. On Unix, it loads the three ONNX models via `commit_from_file` and the speaker pool in parallel with `GraphOptimizationLevel::Level3`. Audio output is unchanged.

## [0.1.0] - 2026-12-30

### Added

- `wurda-voice` workspace with `wurda-pronounce` and `wurda-speak`.
- `wurda-pronounce`: 3-stage deterministic rule engine (contextual sound rules, syllabic consonants and syllabification, primary and secondary stress) with refusal on undecided spelling, trace steps, `WURDAVP\0` binary rule pack, JSON Schemas, authoring compiler, and Wiktionary spoken-form helper.
- Cited language rule files for Proto-Germanic, Old Norse, Gothic, Old English, and Old Frisian, plus evaluation report against Wiktionary.
- `wurda-speak`: offline speech synthesis engine using ONNX Runtime (`ort` 2.0.0-rc.15) with Kokoro 82M (`em_alex`), 6-layer WavLM kNN-VC (Thorsten-Voice 2022.10), and HiFi-GAN, deterministic for the same program build on the same machine, with stress placement, full-pause cut tuning, and flat 11-file voice pack `2026.12.3` (`ATTRIBUTION.md` and four licence texts included).
- Voice pack build script (`scripts/build_voice_pack.py`), attribution and licence notes, and design decisions in `docs/decisions.md`.
