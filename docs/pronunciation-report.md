# Pronunciation evaluation report

Every pronunciation in `wurda-pronounce` is **reconstructed**. No recordings of Proto-Germanic, Old Norse, Gothic, Old English, or Old Frisian exist, and **no specialist has checked these outputs**.

## Method and pinned inputs

- `wurda-lexicon-data` commit: `4b86fe15004848df239f990059654c6f8a8fbdc6` (merged `main` after the word-hints PR).
- Source files: the pinned `2026-10-01` (Proto-Germanic) and `2026-10-30` (Old Norse, Gothic, Old English, Old Frisian) English Wiktionary extracts exported to `data/pronunciation-<lang>.json` in `wurda-lexicon-data` (CC BY-SA 4.0).
- Word hints: deterministic POS, compound and verbal-prefix splits, Old English dotted transfers with `dot_source`, and Old Frisian POS-matched unique macron twins from `data/pronunciation-hints-<lang>.json` in `wurda-lexicon-data`.
- Known follow-up exceptions in `wurda-lexicon-data` hints: four Old English words (`ġeōwine`, `ġeārdagas`, `ġeatolīċ`, `ġeonofer`) are over-split by the looser nominal `ġe-` before a vowel rule and remain noted for a later hints update.
- Split: each Wiktionary IPA entry is assigned deterministically by `SHA-256(entry.id)[0] % 5 == 0` to either **held-out** (about 20%) or **dev** (about 80%).
- Spoken form:
  - Wiktionary's original display text stays unchanged.
  - Old Norse spoken form always uses the c. 1200 rules (`v`, no nasal vowels, syllabic `r̩`).
  - Proto-Germanic spoken forms normalize mixed `a, f, h` to settled `ɑ, ɸ, x`.
  - Old English spoken forms keep geminate `/ɡɡ/` (for example `docga`) as stops and block prefix-boundary `g -> ɣ` across stress marks (for example `āgān` `/ɑːˈɡɑːn/` stays `ɑːˈɡɑːn`).
  - Initial `h` before `l`, `r`, `n`, `w` stays `/x/` in both Old English rules (`hlāf`, `hring`, `hnitu`, `hwæt`) and Old English spoken forms; only `h` before a vowel becomes `/h/`.
  - All spoken forms strip non-sound marks (`(`, `)`, `[`, `]`, `/`, `-`, ASCII digits).
- Stress metric: marked `n/a (no syllable dots)` when fewer than 25% of pronounced Wiktionary entries carry syllable dots (`non` and `ofs`), so missing dots cannot inflate agreement to 100%.
- Metric names: **segment-exact** ignores stress marks and syllable dots; **broad** also normalizes affricate tie bars, `g`/`ɡ`, `ɾ`/`r`, `:`, and `ɫ`; **coarse** also folds fine vowel and fricative quality differences.

Every table and hash below is generated directly by `cargo run --release --features authoring -p wurda-pronounce --example eval_pronounce -- --lexicon-data <wurda-lexicon-data> --mode full --check-kokoro <kokoro_tokens.txt>`.

### Pinned input SHA-256 digests

- `kokoro_tokens.txt`: `6ebb6bb288f20f3ae8d004d3c2ca27697da27c037d75e81a60e2a6a663f95425`
- `data/pronunciation-gem-pro.json`: `2178641bea452309f9f79d7e17485af27f77a17b21f7fc7b7d671cb395825280`
- `data/pronunciation-hints-gem-pro.json`: `e59ac6256021ce314b280f99e5c5e7c0b04ddb28efc8ce8e0203810dca873dfb`
- `ids/gem-pro.tsv`: `ca0324d487c6e8a30147735ceabde23166b2967c4df11bc67e79552d91458805`
- `data/pronunciation-non.json`: `c0cbc0d75485eacbd23ea85ff1a4ad00ea430c98d2480ea5d29f544ab7f281ee`
- `data/pronunciation-hints-non.json`: `54515382403a23e1f1cf05e4debca4d0a537b3396b5e754b4c0c95f6e4b9eb36`
- `ids/non.tsv`: `559831e8dea71ac17736ecc67e7c9e9a7f934d5b28e02c89c0728cee2b564b87`
- `data/pronunciation-got.json`: `7bf792c4a01e927d2af06f71180c0e636a2cffb522eab87f9912f08f0b0a3658`
- `data/pronunciation-hints-got.json`: `cc405c57fa23d6a9265a3f0cee0dd3d32630eddbdaed8397903f3d0966dabee7`
- `ids/got.tsv`: `9e366f29a0363b71313840c7cd5ad86801fcb2b3c09694e172480ff2a9ab8f81`
- `data/pronunciation-ang.json`: `a0fc69dde05f7e570d5cdf5f53015da43bd5545b45492204e818fe3ef1c0cdb5`
- `data/pronunciation-hints-ang.json`: `159e1a2ce29880bc205c3f9d845b326cf25303d3e80295a6cde3cddc8a6152c5`
- `ids/ang.tsv`: `8651b573259acb939dda3b562ae6d72b6d6a403881b5c1fb3f0050384dd9d20b`
- `data/pronunciation-ofs.json`: `5bbafe60a42e6c366c3cb22f1119f017dfad3b20c28314437e47badc7a91b2b6`
- `data/pronunciation-hints-ofs.json`: `f9c3f7fd213231d7e0153103da3b13fbcfc0b2a96e17c22465bb7518493df925`
- `ids/ofs.tsv`: `60d054ae9e27214e14201a3eeacbebce95fe1e112c92353226cbdd7b2e9737b0`

## Coverage across active dictionary headwords (with hints)

| Language | Active IDs | Wiktionary IPA | By rule (non-Wiktionary) | Undecided (non-Wiktionary) | Unmapped (non-Wiktionary) | Bad spoken marks |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| `gem-pro` | 5764 | 4899 (85.0%) | 855 | 0 | 10 | 0 |
| `non` | 30761 | 356 (1.2%) | 30314 | 0 | 91 | 0 |
| `got` | 3675 | 1001 (27.2%) | 2660 | 9 | 5 | 0 |
| `ang` | 34523 | 16612 (48.1%) | 14792 | 3015 | 104 | 0 |
| `ofs` | 9034 | 194 (2.1%) | 4431 | 4402 | 7 | 0 |

Refusal breakdown on non-Wiktionary active headwords:
- `got`: 9 `ggw` words refused (`"Gothic ggw is either geminate ɡɡw or nasal ŋɡw; spelling does not decide it"`).
- `ang`: 3,005 unresolved undotted `c`/`g` words beside front vowels and 10 unresolved undotted `cg` words refused rather than guessed.
- `ofs`: 4,402 unmacroned open-syllable, single-coda monosyllable, or unmacroned compound element words refused (`"vowel length is not marked in this spelling"`).

## Agreement with Wiktionary (dev vs held-out)

| Language | Split | n (pronounced) | Segment-exact primary / any (of pronounced; of total) | Broad (primary / any) | Coarse (any) | Sound | Stress (overall / prefix verbs / prefix nom+adj) | Rules vs `[br]` (seg-exact / broad) | Allo vs `[br]` (seg-exact / broad) |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `gem-pro` | dev | 3867 (3863) | 92.0% / 92.1% (91.9% of total) | 92.2% / 92.2% | 94.1% | 98.5% | 98.3% (3706/3769) / 92.6% (63/68) / 0/0 | 0/2 (0.0%) / 0/2 (0.0%) | 0/2 (0.0%) / 0/2 (0.0%) |
| `gem-pro` | held-out | 1032 (1031) | 91.3% / 91.3% (91.2% of total) | 91.6% / 91.6% | 93.5% | 98.4% | 98.0% (982/1002) / 94.1% (16/17) / 0/0 | 0/0 | 0/0 |
| `non` | dev | 271 (271) | 39.1% / 41.7% (39.1% of total) | 39.5% / 42.1% | 84.9% | 79.1% | n/a (no syllable dots) | 1/11 (9.1%) / 2/11 (18.2%) | 1/11 (9.1%) / 2/11 (18.2%) |
| `non` | held-out | 85 (85) | 34.1% / 35.3% (34.1% of total) | 34.1% / 35.3% | 78.8% | 78.1% | n/a (no syllable dots) | 1/7 (14.3%) / 1/7 (14.3%) | 1/7 (14.3%) / 1/7 (14.3%) |
| `got` | dev | 804 (779) | 80.4% / 86.8% (77.9% of total) | 80.6% / 87.0% | 87.0% | 96.6% | 86.4% (624/722) / 86.1% (136/158) / 20/21 | 53/126 (42.1%) / 53/126 (42.1%) | 64/126 (50.8%) / 64/126 (50.8%) |
| `got` | held-out | 197 (191) | 77.0% / 83.8% (74.6% of total) | 77.5% / 84.3% | 84.3% | 95.8% | 90.4% (160/177) / 80.6% (25/31) / 8/9 | 15/33 (45.5%) / 15/33 (45.5%) | 18/33 (54.5%) / 18/33 (54.5%) |
| `ang` | dev | 13248 (13003) | 42.6% / 58.2% (41.8% of total) | 63.0% / 88.8% | 88.8% | 93.5% | 94.7% (10634/11226) / 88.0% (1264/1437) / 408/451 | 1994/6969 (28.6%) / 4998/6969 (71.7%) | 2844/6969 (40.8%) / 5442/6969 (78.1%) |
| `ang` | held-out | 3364 (3296) | 43.5% / 59.3% (42.6% of total) | 62.9% / 89.2% | 89.2% | 93.5% | 95.4% (2712/2843) / 91.7% (341/372) / 104/113 | 509/1749 (29.1%) / 1234/1749 (70.6%) | 723/1749 (41.3%) / 1331/1749 (76.1%) |
| `ofs` | dev | 153 (131) | 77.9% / 77.9% (66.7% of total) | 78.6% / 78.6% | 90.1% | 93.3% | n/a (no syllable dots) | 8/44 (18.2%) / 9/44 (20.5%) | 11/44 (25.0%) / 11/44 (25.0%) |
| `ofs` | held-out | 41 (39) | 76.9% / 76.9% (73.2% of total) | 76.9% / 76.9% | 84.6% | 91.8% | n/a (no syllable dots) | 2/12 (16.7%) / 2/12 (16.7%) | 3/12 (25.0%) / 3/12 (25.0%) |

Note on Old Frisian dev accuracy: 22 of 153 Wiktionary entries are refused because their spelling lacks vowel-length marks, so segment-exact accuracy is `102/131` (77.9%) over pronounced words and `102/153` (66.7%) over all dev entries.

## Exhaustive spoken-form and Kokoro token inventory check

All 76,114 pronounceable active headwords across all 5 languages passed with 0 non-sound marks and 0 unmapped Kokoro tokens against `kokoro_tokens.txt` (`6ebb6bb288f20f3ae8d004d3c2ca27697da27c037d75e81a60e2a6a663f95425`).

| Language | Spoken checked | Failed | Bad marks |
| --- | ---: | ---: | ---: |
| `gem-pro` | 5754 | 0 | 0 |
| `non` | 30670 | 0 | 0 |
| `got` | 3661 | 0 | 0 |
| `ang` | 31404 | 0 | 0 |
| `ofs` | 4625 | 0 | 0 |
| **Total** | **76114** | **0** | **0** |

## Summary of review fixes applied

1. Replaced unregistered `ringe-2006` citation in `src/spoken.rs` with `ringe-2017`, cited registered grammars for `ang`, `got`, and `ofs` spoken allophones, documented in `docs/spec.md` why IPA-to-IPA allophones live in Rust, and added a unit test verifying every emitted source ID exists in `data/sources.toml`.
2. Updated `ang` `g -> ɣ` in `src/spoken.rs` to stop at stress marks so prefix-boundary stops remain stops (`āgān` `/ɑːˈɡɑːn/` stays `ɑːˈɡɑːn`).
3. Restricted `ang.h-initial` and `ang.h-element-initial` (and the matching `src/spoken.rs` pass) to `h` before a vowel so `hlāf`, `hring`, `hnitu`, and `hwæt` keep `/x/`. Updated `ang.cg-velar-geminate` note with Campbell (1959, sec. 439) and Hogg (1992, sec. 7.17-7.18).
4. Enforced exact `format_minor` matching in `decode_rule_pack` (rejecting unknown minor versions because the `postcard` payload is positional), fixed the stale doc comment, and added a `bad_minor` unit test.
5. Added input-size limits (`MAX_WORD_RAW_BYTES`, `MAX_SPOKEN_IPA_BYTES`, `MAX_SPOKEN_VARIANTS`) to `spoken_from_wiktionary`.
6. Updated `eval_pronounce.rs` to hash every input file and the Kokoro token list, rename `strict` to `segment-exact`, mark stress `n/a` when Wiktionary lacks syllable dots, and print Markdown tables directly.
7. Checked Gothic `air` against `data/pronunciation-got.json`: exact lemma `air` does not appear, 0 entries contain `/ɛːr/`, and all `air` entries use `/ɛr/` (Gothic breaking before `r`, Braune and Heidermanns 2004, sec. 20).

## Limits

- Every pronunciation is reconstructed from standard handbooks and Wiktionary.
- No specialist has checked these rules, hints, or generated outputs.
- Wiktionary data and word hints stay outside `wurda-pronounce` in `wurda-lexicon-data`.
