# Pronunciation evaluation report

Every pronunciation in `wurda-pronounce` is **reconstructed**. No recordings of Proto-Germanic, Old Norse, Gothic, Old English, or Old Frisian exist, and **no specialist has checked these outputs**.

## Method

- Source files: the pinned `2026-10-01` (Proto-Germanic) and `2026-10-30` (Old Norse, Gothic, Old English, Old Frisian) English Wiktionary extracts exported to `data/pronunciation-<lang>.json` in `wurda-lexicon-data` (CC BY-SA 4.0).
- Split: each Wiktionary IPA entry is assigned deterministically by `SHA-256(entry.id)[0] % 5 == 0` to either **held-out** (about 20%) or **dev** (about 80%).
- Held-out entries were never inspected while writing or adjusting the rules.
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
| `ofs` (Old Frisian) | 9,034 | 194 | 31.3% | 5,131 | 3,702 | 7 |

Note: `non` active IDs include 25,733 Zoëga entries; `ang` active IDs include 16,251 Clark Hall entries; `ofs` active IDs include 6,337 Richthofen (1840) entries and 2,078 family-tree entries. All 3,702 `ofs` refusals come from rule `ofs.unmarked-vowel-length`: "vowel length is not marked in this spelling" (one more compound word than before now refuses after scoping `word_guard` per compound element).

## Agreement with Wiktionary (dev vs held-out)

| Language | Trial target | Dev n | Dev strict (primary / any) | Dev broad (any) | Dev coarse (any) | Dev sound | Held-out n | Held-out strict (primary / any) | Held-out broad (any) | Held-out coarse (any) | Held-out sound |
| --- | --- | ---: | --- | --- | --- | --- | ---: | --- | --- | --- | --- |
| `gem-pro` | 93% strict | 3,863 | 91.8% / 91.8% | 92.0% | 93.9% | 98.6% | 1,031 | 90.9% / 90.9% | 91.2% | 93.1% | 98.4% |
| `non` | 85% (coarse) | 271 | 38.7% / 41.3% | 41.7% | 81.2% | 78.3% | 85 | 34.1% / 35.3% | 35.3% | 77.6% | 77.8% |
| `got` | 83% (coarse) | 789 | 77.3% / 83.8% | 84.0% | 84.0% | 95.9% | 193 | 73.6% / 79.8% | 80.3% | 80.3% | 95.4% |
| `ang` | (first run) | 13,003 | 39.2% / 53.3% | 80.5% | 80.5% | 92.2% | 3,296 | 40.2% / 54.7% | 81.2% | 81.2% | 92.3% |
| `ofs` | (first run) | 145 | 75.2% / 75.2% | 80.0% | 91.0% | 92.9% | 40 | 70.0% / 70.0% | 75.0% | 82.5% | 89.9% |

Dev and held-out track closely across every language, with no signs of overfitting. Old English held-out broad (`any`) rose from 78.6% to 81.2% after fixing `ġe-` prefix boundary inference and `æ` / `sċ` handling.

## Sound-by-sound breakdown and analysis of misses

### Proto-Germanic (`gem-pro`)

- Top held-out confusions (`rule -> Wiktionary`): `ð->d:15`, `ɑ->a:15`, `β->b:10`, `n->∅:9`, `w->u:7`, `ɛː->eː:5`, `ɸ->f:4`, `ʷ->w:4`, `d->ð:3`, `u->ũː:3`, `ɑ->ɑ̃ː:3`, `∅->ʷ:3`.
- Main causes: Wiktionary mixes `ɑ` and `a` on the same vowel, occasionally omits fricative allophones `β`/`ð` after liquids or consonants, and writes some `ē₁` forms as `eː` instead of `ɛː`.
- Settled choices kept intact: initial `g` is soft `/ɣ/`, `f` is bilabial `/ɸ/` (`*wulfaz` `/ˈwul.ɸɑz/`).

### Old Norse (`non`)

- Top held-out confusions: `a->ɑ:12`, `ɔ->ɒ:8`, `v->w:7`, `r̩->r:6`, `i->ɪ:5`, `e->ɛ:4`, `v->f:4`, `ɔ->ɒ̃:3`, `a->ɑ̃:2`, `aː->ɒ̃ː:2`, `i->iː:2`, `i->ĩ:2`.
- Main causes: Wiktionary disagrees with itself across entries: short `a` vs `ɑ`, occasional nasal vowels (`ã`, `ĩ`, `ɒ̃`), `v` vs `w`, and inconsistent syllabic ticks on final `r`.
- Settled choices kept intact: c. 1200 `v` (not `w`), final `r` after a consonant is syllabic `r̩` (`ulfr` `/ˈulvr̩/`). Rules were not bent to chase Wiktionary's mixed conventions.

### Gothic (`got`)

- Top held-out confusions: `ɣ->ɡ:8`, `β->b:8`, `f->ɸ:6`, `ð->d:5`, `ŋ->n:5`, `ɔ->ɔː:4`, `ɔː->ɔ:3`, `d->ð:2`, `h->x:2`, `n->nː:2`, `n->∅:2`, `ɡ->x:2`.
- Main causes: Wiktionary's primary `/.../` line is often phonemic (`/b, d, ɡ, f, h/`) while its secondary `[...]` line shows the intervocalic fricative allophones `[β, ð, ɣ]`. Our rules now emit phonetic `[β, ð, ɣ]` between vowels, so `any`-variant agreement stays high (83.8% dev, 79.8% held-out; 95.4% sound accuracy) while primary strict agreement drops slightly.
- Settled choices kept intact: `ai` and `au` are single vowels following Braune and Heidermanns (2004) (`haurn` `/hɔrn/`, plain `ai`/`au` long `/ɛː/`/`/ɔː/`, accented `aí`/`aú` and breaking short `/ɛ/`/`/ɔ/`).

### Old English (`ang`)

- Top held-out confusions: `v->f:334`, `h->x:256`, `ŋ->n:217`, `ð->θ:216`, `z->s:206`, `ç->x:146`, `ɣ->ɡ:137`, `ʒ->j:22`, `d->j:21`, `i->j:20`, `ç->k:20`, `y->e:14`.
- Main causes: Wiktionary's primary `/.../` line is broad phonemic (keeping `/f, s, θ, x, n, ɡ/`), while its secondary `[...]` line records spoken phonetic allophones `[v, z, ð, ç, ŋ, ɣ]`. Matching against any variant gives 80.5% (dev) and 81.2% (held-out) broad agreement with 92.3% sound accuracy.
- Known gap to review with a specialist: `sċ` + `e`/`i` and some loanwords containing `c`/`g` without editorial dots.

### Old Frisian (`ofs`)

- Top held-out confusions: `e->eː:2`, `e->n:2`, `eː->ɛː:2`, `i->j:2`, `n->∅:2`, `x->h:2`, `oː->ɔː:1`, `v->f:1`, `x->χ:1`.
- Main causes: Wiktionary occasionally writes `ɛː`/`ɔː`/`χ` where our rules emit `eː`/`oː`/`x`, and a few words write `i` for glide `j`.
- Unmacroned Richthofen (1840) words lacking length marks in open syllables are refused (`3,702` words in `ids/ofs.tsv`, plus 8 dev and 1 held-out Wiktionary entries lacking macrons) rather than guessed.

## Limits

- Every pronunciation is reconstructed from standard handbooks and Wiktionary.
- No specialist has checked these rules or the generated outputs.
- Unstressed prefixes in compounds without explicit `+` boundaries are only partially marked (except Old English `ġe-` where safe morpheme boundaries are inferred).
- Wiktionary data stays outside `wurda-pronounce` in `wurda-lexicon-data` under CC BY-SA 4.0.
