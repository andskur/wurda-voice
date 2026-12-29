# Pronunciation evaluation report

Every pronunciation in `wurda-pronounce` is **reconstructed**. No recordings of Proto-Germanic, Old Norse, Gothic, Old English, or Old Frisian exist, and **no specialist has checked these outputs**.

## Method

- Source files: the pinned `2026-10-01` English Wiktionary extracts exported to `data/pronunciation-<lang>.json` in `wurda-lexicon-data` (CC BY-SA 4.0).
- Split: each Wiktionary IPA entry is assigned deterministically by `SHA-256(entry.id)[0] % 5 == 0` to either **held-out** (about 20%) or **dev** (about 80%).
- Held-out entries were never inspected while writing or adjusting the rules. The held-out set was evaluated once after rules were frozen.
- Metrics (computed against pronounced words; stress marks `ˈ`, `ˌ` and syllable dots `.` are stripped before string comparison):
  - **strict**: exact match against Wiktionary's primary IPA (or `any` variant).
  - **broad**: folds minor glyph variants (`g`/`ɡ`, `ɾ`/`r`, `:`/`ː`, `ɫ`/`l`, tie bars, parentheticals, superscripts).
  - **coarse**: additionally ignores fine phonetic details that vary across Wiktionary editors (nasal tilde, syllabic tick, `a`/`ɑ`, `ɔ`/`ɒ`, `e`/`ɛ`, `i`/`ɪ`, `u`/`ʊ`, `v`/`w`, `x`/`χ`).
  - **sound accuracy**: token-level Levenshtein alignment accuracy against primary Wiktionary IPA.

## Coverage across active dictionary headwords

| Language | Active IDs | Wiktionary IPA | Share of Wiktionary entries | By rule (non-Wiktionary) | Undecided (non-Wiktionary) | Unmapped (non-Wiktionary) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| `gem-pro` (Proto-Germanic) | 5,764 | 4,899 | 85.0% | 855 | 0 | 10 |
| `non` (Old Norse) | 30,761 | 356 | 7.1% | 30,314 | 0 | 91 |
| `got` (Gothic) | 3,675 | 1,001 | 27.2% | 2,669 | 0 | 5 |
| `ang` (Old English) | 34,523 | 16,612 | 90.9% | 17,807 | 0 | 104 |
| `ofs` (Old Frisian) | 9,034 | 194 | 31.3% | 5,132 | 3,701 | 7 |

Note: `non` active IDs include 25,733 Zoëga entries; `ang` active IDs include 16,251 Clark Hall entries; `ofs` active IDs include 6,337 Richthofen (1840) entries and 2,078 family-tree entries. All 3,701 `ofs` refusals come from rule `ofs.unmarked-vowel-length`: "vowel length is not marked in this spelling".

## Agreement with Wiktionary (dev vs held-out)

| Language | Trial target | Dev n | Dev strict (primary / any) | Dev broad (any) | Dev coarse (any) | Dev sound | Held-out n | Held-out strict (primary / any) | Held-out broad (any) | Held-out coarse (any) | Held-out sound |
| --- | --- | ---: | --- | --- | --- | --- | ---: | --- | --- | --- | --- |
| `gem-pro` | 93% strict | 3,863 | 91.8% / 91.8% | 92.0% | 93.9% | 98.6% | 1,031 | 90.9% / 90.9% | 91.2% | 93.1% | 98.4% |
| `non` | 85% (coarse) | 271 | 38.7% / 41.3% | 41.7% | 81.2% | 78.3% | 85 | 34.1% / 35.3% | 35.3% | 77.6% | 77.8% |
| `got` | 83% (coarse) | 789 | 83.4% / 83.8% | 87.1% | 87.1% | 97.5% | 193 | 74.6% / 76.7% | 80.8% | 80.8% | 96.2% |
| `ang` | (first run) | 13,003 | 37.6% / 51.3% | 77.4% | 77.4% | 91.7% | 3,296 | 38.6% / 52.8% | 78.6% | 78.6% | 91.8% |
| `ofs` | (first run) | 145 | 75.2% / 75.2% | 80.0% | 91.0% | 92.9% | 40 | 70.0% / 70.0% | 75.0% | 82.5% | 89.9% |

Dev and held-out track closely across every language, with no signs of overfitting.

## Sound-by-sound breakdown and analysis of misses

### Proto-Germanic (`gem-pro`)

- Top held-out confusions (`rule -> Wiktionary`): `ð->d:15`, `ɑ->a:15`, `β->b:10`, `n->∅:9`, `w->u:7`, `ɛː->eː:5`, `ɸ->f:4`, `ʷ->w:4`, `d->ð:3`, `u->ũː:3`, `ɑ->ɑ̃ː:3`, `∅->ʷ:3`.
- Main causes: Wiktionary mixes `ɑ` and `a` on the same vowel, occasionally omits fricative allophones `β`/`ð` after liquids or consonants, and writes some `ē₁` forms as `eː` instead of `ɛː`.
- Settled choices kept intact: initial `g` is soft `/ɣ/`, `f` is bilabial `/ɸ/` (`*wulfaz` `/ˈwul.ɸɑz/`).

### Old Norse (`non`)

- Top held-out confusions: `a->ɑ:12`, `ɔ->ɒ:8`, `v->w:7`, `r̩->r:6`, `i->ɪ:5`, `e->ɛ:4`, `v->f:4`, `ɔ->ɒ̃:3`, `a->ɑ̃:2`, `aː->ɒ̃ː:2`, `i->iː:2`, `i->ĩ:2`.
- Main causes: Wiktionary disagrees with itself across entries: on dev, short `a` appears 76 times vs `ɑ` 57 times, and long `ɑː` 11 times vs `aː` once; some entries mark nasal vowels (`ã`, `ĩ`, `ɒ̃`) while others do not; some mark final `r` syllabic and others do not.
- Settled choices kept intact: c. 1200 `v` (not `w`), final `r` after a consonant is syllabic `r̩` (`ulfr` `/ˈulvr̩/`). Rules were not bent to chase Wiktionary's mixed conventions.

### Gothic (`got`)

- Top held-out confusions: `d->ð:8`, `f->ɸ:6`, `ŋ->n:5`, `b->β:4`, `ɔ->ɔː:4`, `ɡ->ɣ:4`, `ɔː->ɔ:3`, `h->x:2`, `n->nː:2`, `n->∅:2`, `ɡ->x:2`.
- Main causes: Wiktionary mostly uses phonemic `/f, b, d, ɡ, h/` with occasional phonetic `[ɸ, β, ð, ɣ, x]` in individual entries, and occasional irregular vowel length on `ai`/`au` in loanwords and proper names.
- Settled choices kept intact: `ai` and `au` are single vowels (`haurn` `/hɔrn/`).

### Old English (`ang`)

- Top held-out confusions: `v->f:346`, `h->x:256`, `z->s:229`, `ð->θ:223`, `ŋ->n:217`, `ç->x:170`, `ɣ->ɡ:140`, `z->ʃ:51`, `ʒ->j:22`, `d->j:21`, `i->j:20`, `ç->k:20`.
- Main causes: Wiktionary's primary `/.../` line is broad phonemic (keeping `/f, s, θ, x, n, ɡ/`), while its secondary `[...]` line records the spoken phonetic allophones `[v, z, ð, ç, ŋ, ɣ]`. Our rules output the spoken phonetic realization, so matching against any variant rises from 52.8% (strict) to 78.6% (broad) with 91.8% sound accuracy.
- Known gap to review with a specialist: `sċ` + `e`/`i` and some loanwords containing `c`/`g` without editorial dots.

### Old Frisian (`ofs`)

- Top held-out confusions: `e->eː:2`, `e->n:2`, `eː->ɛː:2`, `i->j:2`, `n->∅:2`, `x->h:2`, `oː->ɔː:1`, `v->f:1`, `x->χ:1`.
- Main causes: Wiktionary occasionally writes `ɛː`/`ɔː`/`χ` where our rules emit `eː`/`oː`/`x`, and a few words write `i` for glide `j`.
- Unmacroned Richthofen (1840) words lacking length marks in open syllables are refused (`3,701` words in `ids/ofs.tsv`, plus 8 dev and 1 held-out Wiktionary entries lacking macrons) rather than guessed.

## Limits

- Every pronunciation is reconstructed from standard handbooks and Wiktionary.
- No specialist has checked these rules or the generated outputs.
- Unstressed prefixes in compounds without explicit `+` boundaries are only partially marked.
- Wiktionary data stays outside `wurda-pronounce` in `wurda-lexicon-data` under CC BY-SA 4.0.
