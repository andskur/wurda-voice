# wurda-pronounce

Deterministic spelling-to-IPA engine for Proto-Germanic, Old Norse, Gothic, Old English, and Old Frisian.

- Reuses `wurda-alphabet::Alphabet::segment` for normalisation, segmentation, and articulatory features.
- Runs ordered rules in three stages: contextual sound rules, syllables (including syllabic consonants), and stress.
- Every pronunciation is labelled `reconstructed`.
- Every rule cites a registered source in `data/sources.toml`.
- When spelling does not decide a sound, returns `WordPronunciation::Undecided` with a reason and never guesses.
- No network, no clock, no `unsafe`, and builds for `wasm32-unknown-unknown`.
