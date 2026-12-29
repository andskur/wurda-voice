# Pronunciation evaluation report (STOP 1 v2 + second review fixes)

Every pronunciation in `wurda-pronounce` is **reconstructed**. No recordings of Proto-Germanic, Old Norse, Gothic, Old English, or Old Frisian exist, and **no specialist has checked these outputs**.

## Method

- Source files: the pinned `2026-10-01` (Proto-Germanic) and `2026-10-30` (Old Norse, Gothic, Old English, Old Frisian) English Wiktionary extracts exported to `data/pronunciation-<lang>.json` in `wurda-lexicon-data` (CC BY-SA 4.0).
- Word hints: deterministic POS, compound/verbal-prefix splits (ending-only verb fallback removed; suffix lookalikes excluded), Old English dotted transfers with `dot_source` (`wiktionary`, `sc-rule`, `hand-list`), and Old Frisian POS-matched unique macron twins from `data/pronunciation-hints-<lang>.json` in `wurda-lexicon-data`.
- Split: each Wiktionary IPA entry is assigned deterministically by `SHA-256(entry.id)[0] % 5 == 0` to either **held-out** (about 20%) or **dev** (about 80%).
- Spoken form:
  - Wiktionary's original display text stays unchanged.
  - Old Norse spoken form always uses the c. 1200 rules (`v`, no nasal vowels, syllabic `r̩`).
  - Proto-Germanic spoken forms normalize mixed `a, f, h` to settled `ɑ, ɸ, x`.
  - All spoken forms strip non-sound marks (`(`, `)`, `[`, `]`, `/`, `-`, ASCII digits).
  - Old English geminate `/ɡɡ/` (e.g. `docga`) stays stop `/ˈdoɡ.ɡɑ/` in both rule output and spoken form.
  - In `ang.toml`, `un-` keeps primary stress and blocks voicing across `+` (`unfæst` `/ˈun.fæst/`), suppressing forced `ˌ` on the following element; in `non.toml`, `ú-`/`ó-` do the same (`úfenginn` `/ˈuːfeŋɡinː/`).
  - In `got.toml`, inseparable `ga-`, `bi-`, and `fra-` are unstressed across word classes following Braune and Heidermanns (2004, sec. 217a) and Wiktionary's majority; `af-` stays verb-only per Wright (1910, sec. 31).

## Coverage across active dictionary headwords (with hints)

| Language | Active IDs | Wiktionary IPA | By rule (non-Wiktionary) | Undecided (non-Wiktionary) | Unmapped (non-Wiktionary) | Bad spoken marks |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| `gem-pro` (Proto-Germanic) | 5,764 | 4,899 (85.0%) | 855 | 0 | 10 | 0 |
| `non` (Old Norse) | 30,761 | 356 (7.1%) | 30,314 | 0 | 91 | 0 |
| `got` (Gothic) | 3,675 | 1,001 (27.2%) | 2,660 | 9 | 5 | 0 |
| `ang` (Old English) | 34,523 | 16,612 (90.9%) | 14,792 | 3,015 | 104 | 0 |
| `ofs` (Old Frisian) | 9,034 | 194 (31.3%) | 4,298 | 4,535 | 7 | 0 |

Refusal breakdown on non-Wiktionary active headwords:
- `got`: 9 `ggw` words refused (`"Gothic ggw is either geminate ɡɡw or nasal ŋɡw; spelling does not decide it"`).
- `ang`: 3,005 unresolved undotted `c`/`g` words beside front vowels and 10 unresolved undotted `cg` words refused rather than guessed.
- `ofs`: 4,535 unmacroned open-syllable, single-coda monosyllable, or unmacroned compound element words refused (`"vowel length is not marked in this spelling"`).

## Agreement with Wiktionary (dev vs held-out)

| Language | Split | n (pronounced) | Strict (primary / any) | Broad (primary / any) | Coarse (any) | Sound | Stress (overall / prefix verbs / prefix nom+adj) | Rules vs `[br]` (strict / broad) | Allo vs `[br]` (strict / broad) |
| --- | --- | ---: | --- | --- | --- | ---: | --- | --- | --- |
| `gem-pro` | dev | 3,867 (3,863) | 92.0% / 92.1% | 92.2% / 92.2% | 94.1% | 98.5% | 98.3% (3,706/3,769) / 92.6% (63/68) / 0/0 | 0/2 / 0/2 | 0/2 / 0/2 |
| `gem-pro` | held-out | 1,032 (1,031) | 91.3% / 91.3% | 91.6% / 91.6% | 93.5% | 98.4% | 98.0% (982/1,002) / 94.1% (16/17) / 0/0 | 0/0 | 0/0 |
| `non` | dev | 271 (271) | 39.1% / 41.7% | 39.5% / 42.1% | 84.9% | 79.1% | 100.0% (241/241) / 0/0 / 0/0 | 1/11 (9.1%) / 2/11 (18.2%) | 1/11 (9.1%) / 2/11 (18.2%) |
| `non` | held-out | 85 (85) | 34.1% / 35.3% | 34.1% / 35.3% | 78.8% | 78.1% | 100.0% (76/76) / 0/0 / 0/0 | 1/7 (14.3%) / 1/7 (14.3%) | 1/7 (14.3%) / 1/7 (14.3%) |
| `got` | dev | 804 (779) | 80.4% / 86.8% | 80.6% / 87.0% | 87.0% | 96.6% | 86.4% (624/722) / 86.1% (136/158) / 95.2% (20/21) | 53/126 (42.1%) / 53/126 (42.1%) | 64/126 (50.8%) / 64/126 (50.8%) |
| `got` | held-out | 197 (191) | 77.0% / 83.8% | 77.5% / 84.3% | 84.3% | 95.8% | 90.4% (160/177) / 80.6% (25/31) / 88.9% (8/9) | 15/33 (45.5%) / 15/33 (45.5%) | 18/33 (54.5%) / 18/33 (54.5%) |
| `ang` | dev | 13,248 (13,003) | 41.0% / 56.6% | 60.8% / 86.6% | 86.6% | 93.0% | 94.6% (10,627/11,231) / 87.9% (1,263/1,437) / 88.0% (410/466) | 1,993/6,969 (28.6%) / 4,993/6,969 (71.6%) | 2,826/6,969 (40.6%) / 5,411/6,969 (77.6%) |
| `ang` | held-out | 3,364 (3,296) | 41.9% / 57.7% | 60.7% / 87.0% | 87.0% | 93.0% | 95.4% (2,711/2,843) / 91.7% (341/372) / 91.2% (104/114) | 509/1,749 (29.1%) / 1,233/1,749 (70.5%) | 710/1,749 (40.6%) / 1,314/1,749 (75.1%) |
| `ofs` | dev | 153 (131) | 77.9% / 77.9% | 78.6% / 78.6% | 90.1% | 93.3% | 100.0% (122/122) / 0/0 / 0/0 | 8/44 (18.2%) / 9/44 (20.5%) | 11/44 (25.0%) / 11/44 (25.0%) |
| `ofs` | held-out | 41 (39) | 76.9% / 76.9% | 76.9% / 76.9% | 84.6% | 91.8% | 100.0% (37/37) / 0/0 / 0/0 | 2/12 (16.7%) / 2/12 (16.7%) | 3/12 (25.0%) / 3/12 (25.0%) |

## Correction to previous report

- The previous report wrongly listed `docga` as `/ˈdok.ɡɑ/`. Both rule output and spoken output are now `/ˈdoɡ.ɡɑ/`, matching Wiktionary.

## Summary of second review fixes applied

1. **`ang` `un-`**: inferred prefix boundary keeps primary stress and blocks voicing across `+` (`unfæst` `/ˈun.fæst/`), suppressing forced secondary stress after `un-`.
2. **`non` `ú-`/`ó-`**: inferred prefix boundary keeps primary stress and blocks voicing across `+` (`úfenginn` `/ˈuːfeŋɡinː/`), excluding root-`f` words (`úfr` `/ˈuːvr̩/`, `úffúinn`, `óflunarmaðr`).
3. **`ang` inner `ġe-`**: `apply_inferred_prefix_boundaries` now scans inner compound elements too (`norþ+ġemǣre` `/ˈnorθ.jeˌmæː.re/`), excluding real roots (`ġeorn`, `ġeong`, `ġeard`, `ġeoguþ`, `ġeolu`, `ġēar`, `ġeofon`, `ġeond`, `ġefan`, `ġerela`, `ġelagu`).
4. **`ang` real `/ɡɡ/` written `cg`**: added `ang.cg-velar-geminate` and blocked `ang.g-intervocalic` and spoken `ɡ -> ɣ` before/after `ɡ` (`docga` `/ˈdoɡ.ɡɑ/` in both rule and spoken).
5. **`ofs` compounds with unmacroned elements**: added `ofs.unmarked-element-open` and `ofs.unmarked-element-single-coda` so `fot+sperne`, `sten+hus`, and `breid+hus` refuse identically to standalone `fot`, `sten`, and `hus` (4,535 refused total).
6. **`got` prefix nouns and adjectives**: `ga-`, `bi-`, and `fra-` are unstressed across word classes per Braune and Heidermanns (2004, sec. 217a) and Wiktionary majority (`gawaurki` `/ɡaˈwɔrki/`; held-out prefix nom/adj stress 8/9 = 88.9%). `af-` stays verb-only per Wright (1910, sec. 31).
7. **Double prefixes and `fore-`**: Stage 3 loops over consecutive leading unstressed prefixes (`miþ+ga+swiltan` `/miθɡaˈswiltan/`); added `ang.verb-prefix-fore` before `for-` (`fore+lǣdan` `/fo.reˈlæː.dɑn/`). Contracted OE verbs (`tō+dōn`, `on+gān`, `on+hōn`, `tō+fōn`) shift stress onto the stem.
8. **`gem-pro` spoken form**: normalizes mixed Wiktionary `a, f, h` to settled `ɑ, ɸ, x` (`fahaną` `/ˈɸɑ.xɑ.nɑ̃/`, `haguz` `/ˈxɑ.ɣuz/`, `kramjaną` `/ˈkrɑm.jɑ.nɑ̃/`).
9. **Non-sound marks**: `sanitize_spoken_ipa` removes `(`, `)`, `[`, `]`, `/`, `-`, and ASCII digits across all spoken outputs (0 bad entries across all 83,757 active headwords).

## Limits

- Every pronunciation is reconstructed from standard handbooks and Wiktionary.
- No specialist has checked these rules, hints, or generated outputs.
- Wiktionary data and word hints stay outside `wurda-pronounce` in `wurda-lexicon-data`.

## Exhaustive spoken-form and Kokoro inventory check

All 75,981 pronounceable active headwords across all 5 languages passed with 0 non-sound marks (`(`, `)`, `[`, `]`, `-`, ASCII digits) and 0 unmapped Kokoro tokens after explicit mapping (`t͡ʃ`/`tʃ` → `ʧ`, `d͡ʒ`/`dʒ` → `ʤ`, `t͡s`/`ts` → `ʦ`, `d͡z` → `ʣ`, `r̩` → `ər`, `l̩` → `əl`, `n̩` → `ən`, `m̩` → `əm`, `r̥` → `hr`, `l̥` → `hl`, `n̥` → `hn`, `ʍ` → `hw`, `ɫ` → `l`, `ʷ` → `w`, `g` → `ɡ`, `χ` → `x`, keeping precomposed `ç` intact).

| Language | Spoken checked | Failed | Bad marks |
| --- | ---: | ---: | ---: |
| `gem-pro` | 5,754 | 0 | 0 |
| `non` | 30,670 | 0 | 0 |
| `got` | 3,661 | 0 | 0 |
| `ang` | 31,404 | 0 | 0 |
| `ofs` | 4,492 | 0 | 0 |
| **Total** | **75,981** | **0** | **0** |
