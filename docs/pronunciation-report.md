# Pronunciation evaluation report (STOP 1 v2)

Every pronunciation in `wurda-pronounce` is **reconstructed**. No recordings of Proto-Germanic, Old Norse, Gothic, Old English, or Old Frisian exist, and **no specialist has checked these outputs**.

## Method

- Source files: the pinned `2026-10-01` (Proto-Germanic) and `2026-10-30` (Old Norse, Gothic, Old English, Old Frisian) English Wiktionary extracts exported to `data/pronunciation-<lang>.json` in `wurda-lexicon-data` (CC BY-SA 4.0).
- Word hints: deterministic POS, compound/verbal-prefix splits, Old English dotted transfers (plus unresolved undotted flags), and Old Frisian POS-matched unique macron twins from `data/pronunciation-hints-<lang>.json` in `wurda-lexicon-data`.
- Split: each Wiktionary IPA entry is assigned deterministically by `SHA-256(entry.id)[0] % 5 == 0` to either **held-out** (about 20%) or **dev** (about 80%).
- Spoken form (Section A):
  - Wiktionary's original display text stays unchanged.
  - Old Norse spoken form always uses the c. 1200 rules (`v`, no nasal vowels, syllabic `r̩`).
  - Proto-Germanic, Gothic, Old English, and Old Frisian prefer Wiktionary's bracketed `[...]` phonetic variant when present, and otherwise apply the language's allophone pass to Wiktionary's broad IPA (preserving stress).
- Metrics (computed against pronounced words):
  - **strict / broad / coarse**: string comparisons with stress marks `ˈ`, `ˌ` and `.` stripped.
  - **sound accuracy**: token-level Levenshtein alignment accuracy against primary Wiktionary IPA.
  - **stress agree**: exact match of the 0-based primary-stressed syllable index against Wiktionary (reported overall and separately for prefix verbs).
  - **rules vs `[br]`** and **allo vs `[br]`**: comparison against Wiktionary's bracketed `[...]` phonetic line only, where one exists.

## Coverage across active dictionary headwords (with hints)

| Language | Active IDs | Wiktionary IPA | By rule (non-Wiktionary) | Undecided (non-Wiktionary) | Unmapped (non-Wiktionary) |
| --- | ---: | ---: | ---: | ---: | ---: |
| `gem-pro` (Proto-Germanic) | 5,764 | 4,899 (85.0%) | 855 | 0 | 10 |
| `non` (Old Norse) | 30,761 | 356 (7.1%) | 30,314 | 0 | 91 |
| `got` (Gothic) | 3,675 | 1,001 (27.2%) | 2,660 | 9 | 5 |
| `ang` (Old English) | 34,523 | 16,612 (90.9%) | 14,782 | 3,025 | 104 |
| `ofs` (Old Frisian) | 9,034 | 194 (31.3%) | 4,465 | 4,368 | 7 |

Refusal breakdown on non-Wiktionary active headwords:
- `got`: 9 `ggw` words refused (`"Gothic ggw is either geminate ɡɡw or nasal ŋɡw; spelling does not decide it"`).
- `ang`: 3,013 unresolved undotted `c`/`g` words beside front vowels and 12 unresolved undotted `cg` words refused rather than guessed.
- `ofs`: 4,368 unmacroned open-syllable or single-coda monosyllable words refused (`"vowel length is not marked in this spelling"`).

## Agreement with Wiktionary (dev vs held-out)

| Language | Split | n (pronounced) | Strict (primary / any) | Broad (primary / any) | Coarse (any) | Sound | Stress (overall / prefix verbs) | Rules vs `[br]` (strict / broad) | Allo vs `[br]` (strict / broad) |
| --- | --- | ---: | --- | --- | ---: | ---: | --- | --- | --- |
| `gem-pro` | dev | 3,867 (3,863) | 91.9% / 91.9% | 92.1% / 92.2% | 94.1% | 98.5% | 97.9% (3,690/3,769) / 72.8% (67/92) | 0/2 / 0/2 | 0/2 / 0/2 |
| `gem-pro` | held-out | 1,032 (1,031) | 91.0% / 91.0% | 91.6% / 91.6% | 93.5% | 98.4% | 97.9% (981/1,002) / 79.2% (19/24) | 0/0 | 0/0 |
| `non` | dev | 271 (271) | 39.1% / 41.7% | 39.5% / 42.1% | 84.9% | 79.1% | 100.0% (241/241) / 0/0 | 1/11 (9.1%) / 2/11 (18.2%) | 1/11 (9.1%) / 2/11 (18.2%) |
| `non` | held-out | 85 (85) | 34.1% / 35.3% | 34.1% / 35.3% | 78.8% | 78.1% | 100.0% (76/76) / 0/0 | 1/7 (14.3%) / 1/7 (14.3%) | 1/7 (14.3%) / 1/7 (14.3%) |
| `got` | dev | 804 (779) | 80.0% / 86.1% | 80.2% / 86.4% | 86.4% | 96.5% | 87.4% (631/722) / 91.2% (186/204) | 51/126 (40.5%) / 51/126 (40.5%) | 64/126 (50.8%) / 64/126 (50.8%) |
| `got` | held-out | 197 (191) | 75.9% / 82.2% | 76.4% / 82.7% | 82.7% | 95.6% | 87.6% (155/177) / 81.8% (36/44) | 14/33 (42.4%) / 14/33 (42.4%) | 18/33 (54.5%) / 18/33 (54.5%) |
| `ang` | dev | 13,248 (13,003) | 40.7% / 56.1% | 60.4% / 86.0% | 86.0% | 92.9% | 94.7% (10,636/11,226) / 86.9% (1,362/1,568) | 1,975/6,969 (28.3%) / 4,967/6,969 (71.3%) | 2,825/6,969 (40.5%) / 5,410/6,969 (77.6%) |
| `ang` | held-out | 3,364 (3,296) | 41.6% / 57.2% | 60.3% / 86.3% | 86.3% | 92.9% | 95.3% (2,708/2,843) / 90.8% (355/391) | 502/1,749 (28.7%) / 1,224/1,749 (70.0%) | 710/1,749 (40.6%) / 1,314/1,749 (75.1%) |
| `ofs` | dev | 153 (131) | 77.9% / 77.9% | 78.6% / 78.6% | 90.1% | 93.3% | 100.0% (122/122) / 0/0 | 8/44 (18.2%) / 9/44 (20.5%) | 11/44 (25.0%) / 11/44 (25.0%) |
| `ofs` | held-out | 41 (39) | 76.9% / 76.9% | 76.9% / 76.9% | 84.6% | 91.8% | 100.0% (37/37) / 0/0 | 2/12 (16.7%) / 2/12 (16.7%) | 3/12 (25.0%) / 3/12 (25.0%) |

## Summary of STOP 1 review fixes applied

1. **`non` `æ`**: changed short normalised `æ` to long `ɛː` (`sær` `/sɛːr/`, `frændr` `/ˈfrɛːndr̩/`), citing Gordon (1957, sec. 13) and Noreen (1923, sec. 49).
2. **`non` `g` after `r`/`l`**: Gordon (1957, sec. 25) and Noreen (1923, sec. 37) both classify non-geminate `g` medially and finally (outside `ng`, `gg`, and before `s`/`t`) as voiced velar fricative `ɣ` (`vargr` `/ˈvarɣr̩/`, `varg` `/varɣ/`). Page numbers were not cited because the printed page numbers could not be checked directly.
3. **`non`/`ang` compounds**: hints export unambiguous `+` compound splits (`borð+fastr` `/ˈborðˌfastr̩/`, `dæġ+sang` `/ˈdæjˌsɑŋɡ/`).
4. **`ang` Clark Hall dots**: hints transfer unambiguous Wiktionary dots (`twi+sprǣċ` `/ˈtwiˌspræːtʃ/`); unresolved undotted `c`/`g` beside front vowels are refused (`3,013` words).
5. **`ang` undotted `cg`**: verified `/ɡɡ/` stems (`docga` `/ˈdok.ɡɑ/`, `frogga`, `micga`, etc.) stay velar; verified palatal stems get `ċġ`; compound `c+g` splits keep a boundary; 12 unresolved `cg` words are refused.
6. **`ang` medial `ċġ`**: split into `d.dʒ` between vowels (`byċġan` `/ˈbyd.dʒɑn/`).
7. **`ang` inner `ge-`**: hints split `A+ġe+B` (`wæter+ġe+lād` `/ˈwæ.ter.jeˌlɑːd/`), and Stage 3 skips secondary stress on unstressed inner prefixes.
8. **`ang` prefix verbs**: added cited verbal prefixes conditioned on `word_class = verb` (`ā+bēatan` `/ɑːˈbæɑː.tɑn/`); held-out prefix-verb stress agreement is 90.8% (355/391).
9. **`got` prefix verbs**: added cited verbal prefixes conditioned on `word_class = verb` (`ga+liuhtjan` `/ɡaˈliu̯htjan/`); held-out prefix-verb stress agreement is 81.8% (36/44).
10. **`got` `ggw`**: refused as ambiguous between Holtzmann geminate `ɡɡw` and nasal `ŋɡw` (`untriggws` returns `Undecided`; 9 non-Wiktionary words refused).
11. **`ofs` unmarked vowel length**: extended refusal to open final syllables and single short coda monosyllables (`fot`, `en` refused); hints map POS-matched unique macron twins only when length >= 3 and no Wiktionary plain short-vowel entry exists (`friond` → `friōnd`, while `en` stays unmapped).
12. **`ofs` `i` diphthongs/glides**: falling `Vː+i` (`āin` `/aːi̯n/`), initial `i`+vowel glide `j`, and stem-initial rising `i`+vowel diphthongs (`friond` `/fri̯ond/`) run before refusal while leaving non-initial `-ia` (`āskia` `/ˈaː.ski.a/`) disyllabic.
13. **Compound boundary splits and `h`**: added element-initial `h` rules before palatal `ç` (`buccinga+hām` `/ˈbuk.kiŋ.ɡɑˌhɑːm/`), restricted `ç` to true front vowels, and added `["ʃ", "r"]` to `ang` onsets (`riht+sċrīfend` `/ˈriçtˌʃriː.vend/`).
14. **`gem-pro` prefix verbs**: added `ana, and, af, in, furi, umbi` conditioned on `word_class = verb` (`*bi+getaną` `/biˈɣe.tɑ.nɑ̃/`); held-out prefix-verb stress agreement is 79.2% (19/24).

## Limits

- Every pronunciation is reconstructed from standard handbooks and Wiktionary.
- No specialist has checked these rules, hints, or generated outputs.
- Wiktionary data and word hints stay outside `wurda-pronounce` in `wurda-lexicon-data`.
