# Wurda Voice specification

## Summary

`wurda-voice` is the fifth Wurda engine. It has two crates:

- `wurda-pronounce`: converts spelling in Proto-Germanic, Old Norse, Gothic, Old English, and Old Frisian into reconstructed phonetic spelling (IPA) using cited, ordered rules.
- `wurda-speak`: converts phonetic spelling (IPA) into mono speech samples and WAV output offline (implemented in a later change; scaffolded here).

Every pronunciation is labelled `reconstructed`, including attested words, because no recordings of these languages exist.

## Ground rules

- Same input, same output. No network, no clock, no randomness, and `#![forbid(unsafe_code)]`.
- Reuse `wurda-alphabet::Alphabet::segment` instead of copying phonology tables.
- Every rule, override, syllabification table, and stress setting cites one or more registered sources in `data/sources.toml`.
- If the spelling does not decide a sound, return `WordPronunciation::Undecided` with the rule ID, reason, optional span, and sources. Never guess.
- `wurda-pronounce` builds for `wasm32-unknown-unknown`.

## Architecture of `wurda-pronounce`

`Pronouncer::pronounce_word(language, word)` runs four stages in order:

1. **Segment**: applies any declared `defaults.input_substitutions` (while mapping byte spans back to the caller's input), calls `Alphabet::segment(phonology_profile, text, true)` to normalise spelling and split it into shared inventory sounds with articulatory features and input spans, and records `default_ipa` overrides in the trace. Each unit also keeps its lowercased NFC original slice so collapsed distinctions (such as Old Norse `þ` vs `ð` or Gothic `aí` vs `ai`) remain visible to sound rules.
2. **Sound rules (Stage 1)**: ordered top-to-bottom contextual rules (`[[sound_rule]]`) that can set IPA, merge adjacent segments into one sound or diphthong with its own identity, replace segments, delete segments, or refuse the word (`Refuse`) with a plain reason. A `word_guard` applies to the enclosing compound element so a macron in one element cannot hide an ambiguous spelling in another.
3. **Syllables (Stage 2)**: runs ordered syllabic consonant rules (`[[syllables.syllabic_consonants]]`), then splits segments into syllables using Maximal Onset with the language's `allowed_onsets` and emits a `syllables.split` trace step when a word has more than one syllable. Optional `split_geminates` splits intervocalic long consonants across syllable boundaries. Optional `mark_boundaries` inserts `.` between syllables.
4. **Stress (Stage 3)**: assigns primary stress `ˈ` to the first syllable by default (or skips the mark on monosyllables when `mark_monosyllable = false`). Cited `unstressed_prefixes` insert a safe morpheme boundary before Stage 1 (when `only_with_boundary = false`, avoiding diphthongs, geminates, and non-onset clusters) and shift primary stress onto the root syllable. Compound element boundaries (`+`) place secondary stress `ˌ` on subsequent elements when `mark_secondary_in_compounds = true`.

`Pronouncer::pronounce_text(language, text)` splits whitespace and keeps punctuation (`,`, `;`, `:`, `.`, `!`, `?`) as separators. If every word is `Pronounced`, `TextPronunciation::ipa` is `Some(...)`. If any word is `Undecided`, `TextPronunciation::ipa` is `None` and every undecided word is listed in `TextPronunciation::undecided`.

## Binary rule pack (`WURDAVP\0`)

At compile time, `build.rs` validates all TOML files under `crates/wurda-pronounce/data/` against JSON Schemas (Draft 2020-12), checks every source citation against `data/sources.toml`, checks that every `phonology_profile`, sound ID, `original` value, and onset token is valid against `Alphabet::builtin()`, and encodes `builtin.wurda-vp`:

- `0..8`: magic `b"WURDAVP\0"`
- `8..10`: `format_major` (`u16` LE, currently `1`)
- `10..12`: `format_minor` (`u16` LE, currently `2`)
- `12..14`: `content_version_len` (`u16` LE, `1..=64`)
- `14..(14 + len)`: UTF-8 `content_version` (`YYYY.MM.COUNTER`)
- next 32 bytes: SHA-256 digest of payload bytes
- next 4 bytes: `payload_len` (`u32` LE, capped at 1 MiB)
- remaining bytes: `postcard`-encoded `RulePackPayload`

Runtime loading verifies magic, major and minor version, content version format, payload length bound, and SHA-256 hash before decoding. Any unknown `format_minor` is rejected because the `postcard` payload layout is positional.

## Spoken-form derivation (`spoken_from_wiktionary`)

`Pronouncer::spoken_from_wiktionary` derives a single spoken IPA string for speech synthesis without modifying Wiktionary's display text:

- For Old Norse (`non`), it always applies the settled c. 1200 rule set (`v`, no nasal vowels, syllabic `r`).
- When Wiktionary provides a bracketed phonetic variant `[...]`, it prefers that variant (normalizing mixed Proto-Germanic `a, f, h` to `ɑ, ɸ, x`).
- Otherwise it applies the language's allophone pass to Wiktionary's broad IPA while keeping its stress. These IPA-to-IPA allophone rules live in `src/spoken.rs` rather than the spelling TOML files because the TOML engine maps orthography (via `wurda-alphabet`) to IPA, not IPA to IPA. Every transformation cites registered sources from `data/sources.toml` (`ringe-2017`, `kroonen-2013`, `campbell-1959`, `hogg-1992`, `braune-heidermanns-2004`, `wright-1910`, `bremmer-2009`, `gordon-1957`, `noreen-1923`). A unit test checks that every emitted source ID exists in the registry.

## Input bounds and errors

- `MAX_WORD_RAW_BYTES = 1024`
- `MAX_TEXT_RAW_BYTES = 8192`
- `MAX_TEXT_WORDS = 128`
- Unknown language returns `PronounceError::UnknownLanguage`.
- Empty or whitespace-only input returns `PronounceError::EmptyInput`.
- Characters outside the phonology profile return `PronounceError::UnmappedInput`.
- Valid spelling with ambiguous phonetic value returns `WordPronunciation::Undecided`.

## Trace

Every `PronouncedWord` and `UndecidedWord` carries `Vec<PronounceTraceStep>` with:

- `stage`: `Segment`, `Sound`, `Syllable`, `Stress`, or `Refuse`
- `rule`: rule ID (for example `non.f-voiced`)
- `note`: plain short English explanation
- `before` and `after` strings
- `span`: byte span in the caller's original input
- `sources`: registered source IDs

## `wurda-speak` (scope)

`wurda-speak` takes phonetic spelling (IPA) and produces mono audio samples and WAV output offline using a separately downloaded voice pack. It knows nothing about languages or spelling.

### Voice pack layout and `manifest.json`

A built voice pack directory contains:

- `manifest.json`: machine-readable pack metadata (`format_version`, `pack_version`, `voice_id`, `kokoro_sample_rate`, `output_sample_rate`, `speaker`, `notice`, `pool`, `total_bytes`, `sources`, `files`). Every entry in `files` carries `name`, `path`, `size`, `sha256`, `licence` (SPDX ID), and optional `derived_from` / `licence_note`.
- `ATTRIBUTION.md`: upstream credits, copyright notices, Apache-2.0 §4(b) and CC-BY-SA-3.0 §4(c) modification notices, and non-endorsement notice.
- Flat pack root layout (suitable for GitHub Releases): `kokoro_d.onnx`, `kokoro_tokens.txt`, `em_alex.bin`, `wavlm_enc6.onnx`, `hifigan_vocoder.onnx`, `thorsten_pool.bin`, `ATTRIBUTION.md`, `Apache-2.0.txt`, `MIT-knn-vc.txt`, `CC-BY-SA-3.0.txt`, and `CC0-1.0.txt` (all 11 listed in `manifest.json` with flat paths, sizes, and SHA-256 digests).
- `quant/` (optional comparison artifacts): `thorsten_pool_f16.bin` and `hifigan_vocoder_f16.onnx`.
