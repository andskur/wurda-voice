# Changelog

All notable changes to `wurda-voice` are documented in this file.

## [0.2.0] - 2027-01-02

`wurda-pronounce` remains at `0.1.0`.

### Added

- `PackVerification` (`Full` default, `SkipSha256` opt-in) for `LoadedPackMeta::load_with_verification` and `SpeechEngine::load_with_verification`.
- `PackVerificationRecord`, `FileStamp`, `manifest_sha256`, and `verify_pack_files_full` to save and check manifest SHA-256, file sizes, and modification/change times in a sidecar `<dir>.verified.json` file.

### Changed

- `PackVerification::Full` now verifies every entry in `manifest.files` (including attribution and licence files) and loads ONNX models one at a time via `commit_from_memory`, dropping each buffer immediately to reduce peak memory.
- `PackVerification::SkipSha256` still enforces safe relative paths, regular files, size bounds, and exact manifest sizes (and always SHA-256 verifies explicit `FileOverride` inputs), then loads the three ONNX models via `commit_from_file` and the speaker pool in parallel with `GraphOptimizationLevel::Level3`. Audio output is unchanged.

## [0.1.0] - 2026-12-30

### Added

- `wurda-voice` workspace with `wurda-pronounce` and `wurda-speak`.
- `wurda-pronounce`: 3-stage deterministic rule engine (contextual sound rules, syllabic consonants and syllabification, primary and secondary stress) with refusal on undecided spelling, trace steps, `WURDAVP\0` binary rule pack, JSON Schemas, authoring compiler, and Wiktionary spoken-form helper.
- Cited language rule files for Proto-Germanic, Old Norse, Gothic, Old English, and Old Frisian, plus evaluation report against Wiktionary.
- `wurda-speak`: offline speech synthesis engine using ONNX Runtime (`ort` 2.0.0-rc.15) with Kokoro 82M (`em_alex`), 6-layer WavLM kNN-VC (Thorsten-Voice 2022.10), and HiFi-GAN, deterministic for the same program build on the same machine, with stress placement, full-pause cut tuning, and flat 11-file voice pack `2026.12.3` (`ATTRIBUTION.md` and four licence texts included).
- Voice pack build script (`scripts/build_voice_pack.py`), attribution and licence notes, and design decisions in `docs/decisions.md`.
