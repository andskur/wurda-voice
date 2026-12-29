# wurda-voice

Pronunciation and offline speech engine for Wurda.

This workspace holds two crates:

- `wurda-pronounce`: spelling to reconstructed phonetic spelling (IPA) by cited rules, for Proto-Germanic, Old Norse, Gothic, Old English, and Old Frisian.
- `wurda-speak`: phonetic spelling to mono speech samples and WAV output offline (via Kokoro 82M `em_alex` + WavLM 6-layer kNN-VC).

Every pronunciation is labelled `reconstructed`, because no recordings of these languages exist.

## Ground rules

- `wurda-pronounce` reuses `wurda-alphabet::Alphabet::segment` instead of copying phonology tables.
- Every rule cites a registered source in `crates/wurda-pronounce/data/sources.toml`.
- If the spelling does not decide a sound, `wurda-pronounce` returns `Undecided` with the reason. It never guesses.
- Same input, same output. No network, no clock, no `unsafe`.
- Builds for `wasm32-unknown-unknown` (`wurda-pronounce`).

## Licence

MPL-2.0. See `LICENSE`.
