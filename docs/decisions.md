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
