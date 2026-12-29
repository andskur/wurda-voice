//! Four-stage deterministic pronunciation engine:
//! Segment (via `wurda-alphabet`) -> Sound rules -> Syllables -> Stress.

use unicode_normalization::UnicodeNormalization;
use wurda_alphabet::{
    Alphabet, AlphabetError, Boundary, FeatureSet, PhonologyUnitKind, SegmentLength, SoundClass,
    Span, YesNo,
};

use crate::error::PronounceError;
use crate::model::{
    ContextBoundary, ContextPattern, DefaultIpaEntry, InputSubstitution, LanguagePronounceFile,
    SegmentPattern, SoundRule, SoundRuleAction, WordGuard,
};
use crate::pronouncer::{
    PronounceOptions, PronounceStage, PronounceTraceStep, PronouncedWord, PronunciationLabel,
    StressLevel, Syllable, UndecidedWord, WordPronunciation,
};
use crate::rulepack::split_clusters;

#[derive(Debug, Clone)]
enum WorkItem {
    Unit(WorkSegment),
    Boundary(Boundary),
}

#[derive(Debug, Clone)]
struct WorkSegment {
    sound: String,
    ipa: String,
    original: String,
    class: SoundClass,
    features: FeatureSet,
    syllabic: bool,
    diphthong: bool,
    span: Span,
}

impl WorkSegment {
    fn is_voiced(&self) -> bool {
        self.class == SoundClass::Vowel || self.features.voice == Some(YesNo::Yes)
    }

    fn is_nucleus(&self) -> bool {
        self.class == SoundClass::Vowel || self.syllabic
    }
}

#[derive(Debug, Clone)]
struct SyllPart {
    ipa: String,
    is_nucleus: bool,
    sound: String,
    features: FeatureSet,
    span: Span,
}

pub(crate) fn pronounce_single_word(
    alphabet: &Alphabet,
    lang: &LanguagePronounceFile,
    word: &str,
    trimmed: &str,
    base_offset: usize,
    options: &PronounceOptions,
) -> Result<WordPronunciation, PronounceError> {
    let (seg_input, char_map) = apply_input_substitutions(
        word,
        trimmed,
        base_offset,
        &lang.defaults.input_substitutions,
    );

    let segmented = alphabet
        .segment(&lang.phonology_profile, &seg_input, true)
        .map_err(|err| match err {
            AlphabetError::UnmappedInput { character, span } => PronounceError::UnmappedInput {
                character,
                span: map_span_back(span, &char_map, base_offset),
            },
            other => PronounceError::from(other),
        })?;
    let normalised = segmented.normalised_text.clone();
    let mut trace = Vec::new();
    let mut default_traces = Vec::new();

    let mut items = Vec::with_capacity(segmented.units.len());
    for unit in segmented.units {
        let orig_span = map_span_back(unit.span, &char_map, base_offset);
        match unit.kind {
            PhonologyUnitKind::Boundary(b) => {
                if b == Boundary::Word {
                    return Err(PronounceError::Alphabet(
                        "unexpected word boundary inside single word".to_owned(),
                    ));
                }
                items.push(WorkItem::Boundary(b));
            }
            PhonologyUnitKind::Sound {
                id,
                class,
                features,
            } => {
                let raw_slice = word.get(orig_span.start..orig_span.end).unwrap_or("");
                let original = raw_slice.nfc().collect::<String>().to_lowercase();
                let (ipa, matched_entry, alphabet_ipa) =
                    default_segment_ipa(alphabet, lang, &id, &features);
                if let Some(entry) = matched_entry
                    && ipa != alphabet_ipa
                {
                    default_traces.push(PronounceTraceStep {
                        stage: PronounceStage::Segment,
                        rule: format!("{}.default.{}", lang.language, entry.sound),
                        note: entry.note.clone(),
                        before: alphabet_ipa,
                        after: ipa.clone(),
                        span: orig_span,
                        sources: entry.sources.clone(),
                    });
                }
                items.push(WorkItem::Unit(WorkSegment {
                    sound: id,
                    ipa,
                    original,
                    class,
                    features,
                    syllabic: false,
                    diphthong: false,
                    span: orig_span,
                }));
            }
        }
    }

    if !items.iter().any(|item| matches!(item, WorkItem::Unit(_))) {
        return Err(PronounceError::EmptyInput);
    }

    let full_span = Span::new(base_offset, base_offset + trimmed.len());
    trace.push(PronounceTraceStep {
        stage: PronounceStage::Segment,
        rule: format!("{}.segment", lang.language),
        note: format!("sounds from {normalised}"),
        before: trimmed.to_owned(),
        after: format_items_ipa(&items),
        span: full_span,
        sources: lang.sources.clone(),
    });
    trace.extend(default_traces);

    // Infer morpheme boundaries for unstressed prefixes with `only_with_boundary = false`
    // before Stage 1 so rules like consonant voicing do not cross prefix boundaries.
    apply_inferred_prefix_boundaries(&mut items, lang, options);

    // Stage 1: ordered contextual sound and refusal rules.
    for rule in &lang.sound_rule {
        if rule.only_when_undotted == Some(true) && !options.undotted_orthography {
            continue;
        }
        if let Some(undecided) = apply_sound_rule(&mut items, rule, lang, word, &mut trace) {
            return Ok(WordPronunciation::Undecided(undecided));
        }
    }

    // Stage 2: syllabic consonant rules.
    for srule in &lang.syllables.syllabic_consonants {
        let mut idx = 0usize;
        while idx < items.len() {
            let matched = match &items[idx] {
                WorkItem::Unit(seg) => {
                    match_segment_pattern(seg, &srule.r#match, &[], None)
                        && match_left_context(&items, idx, &srule.left)
                        && match_right_context(&items, idx + 1, &srule.right)
                }
                WorkItem::Boundary(_) => false,
            };
            if matched && let WorkItem::Unit(seg) = &mut items[idx] {
                let before = seg.ipa.clone();
                let span = seg.span;
                seg.ipa = srule.ipa.clone();
                seg.syllabic = true;
                trace.push(PronounceTraceStep {
                    stage: PronounceStage::Syllable,
                    rule: srule.id.clone(),
                    note: srule.note.clone(),
                    before,
                    after: seg.ipa.clone(),
                    span,
                    sources: srule.sources.clone(),
                });
            }
            idx += 1;
        }
    }

    // Split into compound elements at `+` boundaries and syllabify each element.
    let elements = split_into_elements(&items);
    let mut syllables: Vec<(Syllable, usize, bool)> = Vec::new();
    // tuple: (Syllable, element_idx, is_first_in_element)
    let mut element_spans: Vec<Span> = Vec::new();
    let mut element_texts: Vec<String> = Vec::new();

    for (elem_idx, elem_items) in elements.iter().enumerate() {
        if elem_items.is_empty() {
            continue;
        }
        let elem_span = Span::new(
            elem_items.first().map_or(base_offset, |s| s.span.start),
            elem_items.last().map_or(base_offset, |s| s.span.end),
        );
        let elem_text: String = elem_items.iter().map(|s| s.original.as_str()).collect();
        element_spans.push(elem_span);
        element_texts.push(elem_text);

        let elem_sylls = syllabify_element(elem_items, lang);
        for (syll_idx, syll) in elem_sylls.into_iter().enumerate() {
            syllables.push((syll, elem_idx, syll_idx == 0));
        }
    }

    if syllables.len() > 1 {
        let after = syllables
            .iter()
            .map(|(s, _, _)| s.ipa.as_str())
            .collect::<Vec<_>>()
            .join(".");
        trace.push(PronounceTraceStep {
            stage: PronounceStage::Syllable,
            rule: format!("{}.syllables.split", lang.language),
            note: "syllables split by maximal onset".to_owned(),
            before: format_items_ipa(&items),
            after,
            span: full_span,
            sources: lang.syllables.sources.clone(),
        });
    }

    // Stage 3: stress assignment.
    let total_syllables = syllables.len();
    if total_syllables > 0 {
        let mut primary_idx = 0usize;
        let first_elem_text = element_texts.first().map(String::as_str).unwrap_or("");
        let has_compound_boundary = elements.len() > 1;
        let full_orig_text: String = element_texts.concat();

        // Advance past one or more consecutive leading unstressed prefixes (e.g. miþ+ga+swiltan).
        if has_compound_boundary {
            let mut elem_cursor = 0usize;
            let mut syll_cursor = 0usize;
            while elem_cursor + 1 < elements.len() {
                let cur_text = element_texts
                    .get(elem_cursor)
                    .map(String::as_str)
                    .unwrap_or("");
                let cur_syll_count = syllables
                    .iter()
                    .filter(|(_, e, _)| *e == elem_cursor)
                    .count();
                let remaining_sylls = total_syllables.saturating_sub(syll_cursor + cur_syll_count);

                let matched_rule = lang.stress.unstressed_prefixes.iter().find(|prule| {
                    if prule.keep_stressed {
                        return false;
                    }
                    if !prule.word_classes.is_empty()
                        && !options
                            .word_class
                            .is_some_and(|wc| prule.word_classes.contains(&wc))
                    {
                        return false;
                    }
                    let prefix_lower = prule.prefix.nfc().collect::<String>().to_lowercase();
                    if prule
                        .exclude_words
                        .iter()
                        .any(|w| w.nfc().collect::<String>().to_lowercase() == full_orig_text)
                    {
                        return false;
                    }
                    cur_text == prefix_lower
                        && remaining_sylls >= usize::from(prule.min_remaining_syllables)
                });

                let Some(prule) = matched_rule else {
                    break;
                };

                syll_cursor += cur_syll_count;
                elem_cursor += 1;
                if syll_cursor < total_syllables {
                    primary_idx = syll_cursor;
                    trace.push(PronounceTraceStep {
                        stage: PronounceStage::Stress,
                        rule: prule.id.clone(),
                        note: prule.note.clone(),
                        before: full_orig_text.clone(),
                        after: syllables[primary_idx].0.ipa.clone(),
                        span: syllables[primary_idx].0.span,
                        sources: prule.sources.clone(),
                    });
                } else {
                    break;
                }
            }
        }

        let primary_from_prefix = primary_idx != 0;
        syllables[primary_idx].0.stress = StressLevel::Primary;
        if !primary_from_prefix && (total_syllables > 1 || lang.stress.mark_monosyllable) {
            trace.push(PronounceTraceStep {
                stage: PronounceStage::Stress,
                rule: format!("{}.stress.initial", lang.language),
                note: lang.stress.default_note.clone(),
                before: syllables[primary_idx].0.ipa.clone(),
                after: format!("ˈ{}", syllables[primary_idx].0.ipa),
                span: syllables[primary_idx].0.span,
                sources: lang.stress.sources.clone(),
            });
        }

        let suppress_secondary_after_first = !primary_from_prefix
            && lang
                .stress
                .no_secondary_after_prefixes
                .iter()
                .any(|p| p.nfc().collect::<String>().to_lowercase() == first_elem_text);

        if lang.stress.mark_secondary_in_compounds && elements.len() > 1 {
            for (idx, (syll, elem_idx, first_in_elem)) in syllables.iter_mut().enumerate() {
                if *elem_idx > 0
                    && *first_in_elem
                    && idx != primary_idx
                    && syll.stress == StressLevel::Unstressed
                {
                    if suppress_secondary_after_first && *elem_idx == 1 {
                        continue;
                    }
                    let etext = element_texts
                        .get(*elem_idx)
                        .map(String::as_str)
                        .unwrap_or("");
                    let is_inner_unstressed_prefix =
                        lang.stress.unstressed_prefixes.iter().any(|prule| {
                            !prule.keep_stressed
                                && prule.word_classes.is_empty()
                                && prule.prefix.nfc().collect::<String>().to_lowercase() == etext
                        });
                    if is_inner_unstressed_prefix {
                        continue;
                    }
                    syll.stress = StressLevel::Secondary;
                    trace.push(PronounceTraceStep {
                        stage: PronounceStage::Stress,
                        rule: format!("{}.stress.compound", lang.language),
                        note: lang.stress.compound_note.clone(),
                        before: syll.ipa.clone(),
                        after: format!("ˌ{}", syll.ipa),
                        span: syll.span,
                        sources: lang.stress.compound_sources.clone(),
                    });
                }
            }
        }
    }

    let final_syllables: Vec<Syllable> = syllables.into_iter().map(|(s, _, _)| s).collect();
    let ipa = format_syllables(
        &final_syllables,
        lang.syllables.mark_boundaries,
        lang.stress.mark_monosyllable,
    );

    Ok(WordPronunciation::Pronounced(PronouncedWord {
        input: word.to_owned(),
        language: lang.language.clone(),
        ipa,
        label: PronunciationLabel::Reconstructed,
        syllables: final_syllables,
        trace,
    }))
}

fn default_segment_ipa<'a>(
    alphabet: &Alphabet,
    lang: &'a LanguagePronounceFile,
    sound_id: &str,
    features: &FeatureSet,
) -> (String, Option<&'a DefaultIpaEntry>, String) {
    let length = features.length;
    let nasal = features.nasal;

    let base_alphabet = alphabet
        .sounds()
        .iter()
        .find(|s| s.id == sound_id)
        .map(|s| s.ipa.as_str())
        .unwrap_or(sound_id);
    let alphabet_ipa = apply_marks(base_alphabet, nasal == Some(YesNo::Yes), length, lang);

    let best = lang
        .defaults
        .default_ipa
        .iter()
        .filter(|e| {
            e.sound == sound_id
                && (e.length.is_none() || e.length == length)
                && (e.nasal.is_none() || e.nasal == nasal)
        })
        .max_by_key(|e| (e.length.is_some() as u8) + (e.nasal.is_some() as u8));

    let out = if let Some(entry) = best {
        apply_marks(
            &entry.ipa,
            entry.nasal.is_none() && nasal == Some(YesNo::Yes),
            if entry.length.is_none() { length } else { None },
            lang,
        )
    } else {
        alphabet_ipa.clone()
    };

    (out, best, alphabet_ipa)
}

fn apply_marks(
    base: &str,
    add_nasal: bool,
    length: Option<SegmentLength>,
    lang: &LanguagePronounceFile,
) -> String {
    let mut out = base.to_owned();
    if add_nasal && let Some(mark) = &lang.defaults.nasal_mark {
        if let Some(pos) = out.find('ː') {
            out.insert_str(pos, mark);
        } else {
            out.push_str(mark);
        }
    }
    match length {
        Some(SegmentLength::Long) => {
            if let Some(mark) = &lang.defaults.length_long_mark {
                out.push_str(mark);
            }
        }
        Some(SegmentLength::Overlong) => {
            if let Some(mark) = &lang.defaults.length_overlong_mark {
                out.push_str(mark);
            }
        }
        Some(SegmentLength::Short) | None => {}
    }
    out
}

fn apply_input_substitutions(
    word: &str,
    trimmed: &str,
    base_offset: usize,
    subs: &[InputSubstitution],
) -> (String, Vec<(usize, usize, usize, usize)>) {
    if subs.is_empty() {
        return (trimmed.to_owned(), Vec::new());
    }

    let clusters = split_clusters(trimmed, base_offset);
    let prepared: Vec<(Vec<String>, Vec<String>)> = subs
        .iter()
        .map(|s| {
            let from_clusters: Vec<String> = split_clusters(&s.from, 0)
                .into_iter()
                .map(|(nfc_lower, _, _)| nfc_lower)
                .collect();
            let to_clusters: Vec<String> = split_clusters(&s.to, 0)
                .into_iter()
                .map(|(nfc_lower, _, _)| nfc_lower)
                .collect();
            (from_clusters, to_clusters)
        })
        .collect();

    let mut seg_input = String::with_capacity(trimmed.len());
    let mut char_map = Vec::with_capacity(clusters.len());
    let mut idx = 0usize;

    while idx < clusters.len() {
        let mut matched: Option<(usize, &[String])> = None;
        for (from_clusters, to_clusters) in &prepared {
            let k = from_clusters.len();
            if k > 0
                && idx + k <= clusters.len()
                && from_clusters
                    .iter()
                    .zip(&clusters[idx..idx + k])
                    .all(|(f, (c, _, _))| f == c)
                && matched.is_none_or(|(best_k, _)| k > best_k)
            {
                matched = Some((k, to_clusters.as_slice()));
            }
        }

        if let Some((k, to_clusters)) = matched {
            for (j, cl) in to_clusters.iter().enumerate() {
                let seg_start = seg_input.len();
                seg_input.push_str(cl);
                let seg_end = seg_input.len();
                let src_idx = idx + j.min(k - 1);
                let (_, orig_start, orig_end) = clusters[src_idx];
                char_map.push((seg_start, seg_end, orig_start, orig_end));
            }
            idx += k;
        } else {
            let (_, orig_start, orig_end) = clusters[idx];
            let seg_start = seg_input.len();
            if let Some(slice) = word.get(orig_start..orig_end) {
                seg_input.push_str(slice);
            }
            let seg_end = seg_input.len();
            char_map.push((seg_start, seg_end, orig_start, orig_end));
            idx += 1;
        }
    }

    (seg_input, char_map)
}

fn map_span_back(
    seg_span: Span,
    char_map: &[(usize, usize, usize, usize)],
    base_offset: usize,
) -> Span {
    if char_map.is_empty() {
        return Span::new(seg_span.start + base_offset, seg_span.end + base_offset);
    }
    let start = char_map
        .iter()
        .find(|&&(_, seg_end, _, _)| seg_end > seg_span.start)
        .map_or(seg_span.start + base_offset, |&(_, _, orig_start, _)| {
            orig_start
        });
    let end = char_map
        .iter()
        .rev()
        .find(|&&(seg_start, _, _, _)| seg_start < seg_span.end)
        .map_or(seg_span.end + base_offset, |&(_, _, _, orig_end)| orig_end);
    Span::new(start, end.max(start))
}

fn apply_inferred_prefix_boundaries(
    items: &mut Vec<WorkItem>,
    lang: &LanguagePronounceFile,
    options: &PronounceOptions,
) {
    let full_orig: String = items
        .iter()
        .filter_map(|it| match it {
            WorkItem::Unit(seg) => Some(seg.original.as_str()),
            WorkItem::Boundary(_) => None,
        })
        .collect();

    // Scan element start positions from left to right; inner compound elements
    // (e.g. norþ+ġemǣre -> norþ+ġe+mǣre) also split unstressed inferred prefixes.
    let mut elem_start = 0usize;
    while elem_start < items.len() {
        let is_first_elem = elem_start == 0;
        let mut elem_end = elem_start;
        while elem_end < items.len() && !matches!(items[elem_end], WorkItem::Boundary(_)) {
            elem_end += 1;
        }
        let elem_orig: String = items[elem_start..elem_end]
            .iter()
            .filter_map(|it| match it {
                WorkItem::Unit(seg) => Some(seg.original.as_str()),
                WorkItem::Boundary(_) => None,
            })
            .collect();

        let mut inserted_at = None;
        for prule in &lang.stress.unstressed_prefixes {
            if prule.only_with_boundary {
                continue;
            }
            if !is_first_elem && (prule.keep_stressed || !prule.word_classes.is_empty()) {
                continue;
            }
            if !prule.word_classes.is_empty()
                && !options
                    .word_class
                    .is_some_and(|wc| prule.word_classes.contains(&wc))
            {
                continue;
            }
            let prefix_lower = prule.prefix.nfc().collect::<String>().to_lowercase();
            if prule.exclude_words.iter().any(|w| {
                let wl = w.nfc().collect::<String>().to_lowercase();
                wl == full_orig || wl == elem_orig
            }) {
                continue;
            }

            let mut acc = String::new();
            let mut end_idx = None;
            for (offset, item) in items[elem_start..elem_end].iter().enumerate() {
                match item {
                    WorkItem::Boundary(_) => break,
                    WorkItem::Unit(seg) => {
                        acc.push_str(&seg.original);
                        if acc == prefix_lower {
                            end_idx = Some(elem_start + offset + 1);
                            break;
                        }
                        if !prefix_lower.starts_with(&acc) {
                            break;
                        }
                    }
                }
            }
            let Some(end_idx) = end_idx else {
                continue;
            };
            if end_idx >= elem_end {
                continue;
            }

            let remaining_vowels = items[end_idx..elem_end]
                .iter()
                .filter(|it| matches!(it, WorkItem::Unit(seg) if seg.class == SoundClass::Vowel))
                .count();
            if remaining_vowels < usize::from(prule.min_remaining_syllables) {
                continue;
            }

            let last_prefix_sound = match &items[end_idx - 1] {
                WorkItem::Unit(seg) => seg.sound.as_str(),
                WorkItem::Boundary(_) => "",
            };
            let safe_boundary = match &items[end_idx] {
                WorkItem::Unit(seg) if seg.class == SoundClass::Vowel => {
                    let forms_diphthong = seg.features.length != Some(SegmentLength::Long)
                        && ((last_prefix_sound == "e" && matches!(seg.sound.as_str(), "a" | "o"))
                            || (last_prefix_sound == "i" && seg.sound == "e"));
                    !forms_diphthong
                }
                WorkItem::Unit(_) => {
                    let mut cluster = Vec::new();
                    for it in &items[end_idx..elem_end] {
                        match it {
                            WorkItem::Unit(seg) if seg.class == SoundClass::Consonant => {
                                cluster.push(seg);
                            }
                            _ => break,
                        }
                    }
                    if cluster.len() == 1 {
                        cluster[0].features.length != Some(SegmentLength::Long)
                    } else if cluster.len() >= 2 {
                        lang.syllables.allowed_onsets.iter().any(|pat| {
                            pat.len() == cluster.len()
                                && pat.iter().zip(cluster.iter()).all(|(p, seg)| {
                                    let base_ipa = strip_length_mark(&seg.ipa);
                                    p == &seg.sound || p == &seg.ipa || p == base_ipa
                                })
                        })
                    } else {
                        false
                    }
                }
                WorkItem::Boundary(_) => false,
            };

            if safe_boundary {
                items.insert(end_idx, WorkItem::Boundary(Boundary::Element));
                inserted_at = Some(end_idx + 1);
                break;
            }
        }

        if let Some(next_start) = inserted_at {
            elem_start = next_start;
        } else {
            elem_start = elem_end + 1;
        }
    }
}

fn enclosing_element_text(items: &[WorkItem], pos: usize) -> String {
    let mut start = pos;
    while start > 0 && !matches!(items[start - 1], WorkItem::Boundary(Boundary::Element)) {
        start -= 1;
    }
    let mut end = pos;
    while end < items.len() && !matches!(items[end], WorkItem::Boundary(Boundary::Element)) {
        end += 1;
    }
    let mut out = String::new();
    for item in &items[start..end] {
        if let WorkItem::Unit(seg) = item {
            out.push_str(&seg.original);
        }
    }
    out
}

fn word_guard_passes(guard: &WordGuard, elem_text: &str) -> bool {
    if !guard.lacks_any_char.is_empty()
        && guard.lacks_any_char.iter().any(|ch| {
            let needle = ch.nfc().collect::<String>().to_lowercase();
            elem_text.contains(needle.as_str())
        })
    {
        return false;
    }
    if !guard.has_any_char.is_empty()
        && !guard.has_any_char.iter().any(|ch| {
            let needle = ch.nfc().collect::<String>().to_lowercase();
            elem_text.contains(needle.as_str())
        })
    {
        return false;
    }
    true
}

fn apply_sound_rule(
    items: &mut Vec<WorkItem>,
    rule: &SoundRule,
    lang: &LanguagePronounceFile,
    word: &str,
    trace: &mut Vec<PronounceTraceStep>,
) -> Option<UndecidedWord> {
    let match_len = rule.r#match.len();
    let mut idx = 0usize;

    while idx + match_len <= items.len() {
        let mut matched_segs = Vec::with_capacity(match_len);
        let mut ok = true;
        for offset in 0..match_len {
            match &items[idx + offset] {
                WorkItem::Unit(seg) => {
                    let is_first_v = is_first_vowel_in_element(items, idx + offset);
                    if !match_segment_pattern(
                        seg,
                        &rule.r#match[offset],
                        &matched_segs,
                        Some(is_first_v),
                    ) {
                        ok = false;
                        break;
                    }
                    matched_segs.push(seg.clone());
                }
                WorkItem::Boundary(_) => {
                    ok = false;
                    break;
                }
            }
        }

        if ok
            && match_left_context(items, idx, &rule.left)
            && match_right_context(items, idx + match_len, &rule.right)
            && rule
                .word_guard
                .as_ref()
                .is_none_or(|guard| word_guard_passes(guard, &enclosing_element_text(items, idx)))
        {
            let before = matched_segs
                .iter()
                .map(|s| s.ipa.as_str())
                .collect::<String>();
            let union_span = Span::new(
                matched_segs[0].span.start,
                matched_segs[matched_segs.len() - 1].span.end,
            );

            match &rule.action {
                SoundRuleAction::SetIpa {
                    ipa,
                    features,
                    syllabic,
                } => {
                    if let WorkItem::Unit(seg) = &mut items[idx] {
                        seg.ipa = ipa.clone();
                        if let Some(ov) = features {
                            apply_feature_overrides(&mut seg.features, ov);
                        }
                        if let Some(syl) = syllabic {
                            seg.syllabic = *syl;
                        }
                    }
                    trace.push(PronounceTraceStep {
                        stage: PronounceStage::Sound,
                        rule: rule.id.clone(),
                        note: rule.note.clone(),
                        before,
                        after: ipa.clone(),
                        span: union_span,
                        sources: rule.sources.clone(),
                    });
                    idx += 1;
                }
                SoundRuleAction::Merge {
                    sound,
                    ipa,
                    class,
                    features,
                    syllabic,
                    diphthong,
                } => {
                    let mut merged_features = matched_segs[0].features.clone();
                    if let Some(ov) = features {
                        apply_feature_overrides(&mut merged_features, ov);
                    }
                    let merged_sound = sound.clone().unwrap_or_else(|| {
                        matched_segs
                            .iter()
                            .map(|s| s.sound.as_str())
                            .collect::<Vec<_>>()
                            .join("+")
                    });
                    let merged = WorkItem::Unit(WorkSegment {
                        sound: merged_sound,
                        ipa: ipa.clone(),
                        original: matched_segs
                            .iter()
                            .map(|s| s.original.as_str())
                            .collect::<String>(),
                        class: class.unwrap_or(matched_segs[0].class),
                        features: merged_features,
                        syllabic: syllabic.unwrap_or(false),
                        diphthong: diphthong.unwrap_or(false),
                        span: union_span,
                    });
                    items.splice(idx..idx + match_len, std::iter::once(merged));
                    trace.push(PronounceTraceStep {
                        stage: PronounceStage::Sound,
                        rule: rule.id.clone(),
                        note: rule.note.clone(),
                        before,
                        after: ipa.clone(),
                        span: union_span,
                        sources: rule.sources.clone(),
                    });
                    idx += 1;
                }
                SoundRuleAction::Replace { segments } => {
                    let orig = matched_segs
                        .iter()
                        .map(|s| s.original.as_str())
                        .collect::<String>();
                    let replacement: Vec<WorkItem> = segments
                        .iter()
                        .map(|r| {
                            WorkItem::Unit(WorkSegment {
                                sound: r.sound.clone(),
                                ipa: r.ipa.clone(),
                                original: orig.clone(),
                                class: r.class,
                                features: r.features.clone().unwrap_or_default(),
                                syllabic: r.syllabic.unwrap_or(false),
                                diphthong: r.diphthong.unwrap_or(false),
                                span: union_span,
                            })
                        })
                        .collect();
                    let after = segments.iter().map(|s| s.ipa.as_str()).collect::<String>();
                    let step_len = replacement.len().max(1);
                    items.splice(idx..idx + match_len, replacement);
                    trace.push(PronounceTraceStep {
                        stage: PronounceStage::Sound,
                        rule: rule.id.clone(),
                        note: rule.note.clone(),
                        before,
                        after,
                        span: union_span,
                        sources: rule.sources.clone(),
                    });
                    idx += step_len;
                }
                SoundRuleAction::Delete(_) => {
                    items.drain(idx..idx + match_len);
                    trace.push(PronounceTraceStep {
                        stage: PronounceStage::Sound,
                        rule: rule.id.clone(),
                        note: rule.note.clone(),
                        before,
                        after: String::new(),
                        span: union_span,
                        sources: rule.sources.clone(),
                    });
                }
                SoundRuleAction::Refuse { reason } => {
                    trace.push(PronounceTraceStep {
                        stage: PronounceStage::Refuse,
                        rule: rule.id.clone(),
                        note: reason.clone(),
                        before,
                        after: String::new(),
                        span: union_span,
                        sources: rule.sources.clone(),
                    });
                    return Some(UndecidedWord {
                        input: word.to_owned(),
                        language: lang.language.clone(),
                        rule: rule.id.clone(),
                        reason: reason.clone(),
                        span: Some(union_span),
                        sources: rule.sources.clone(),
                        trace: std::mem::take(trace),
                    });
                }
            }
        } else {
            idx += 1;
        }
    }

    None
}

fn is_first_vowel_in_element(items: &[WorkItem], pos: usize) -> bool {
    let mut i = pos;
    while i > 0 {
        i -= 1;
        match &items[i] {
            WorkItem::Boundary(Boundary::Element) => break,
            WorkItem::Unit(seg) if seg.class == SoundClass::Vowel => return false,
            _ => {}
        }
    }
    matches!(items.get(pos), Some(WorkItem::Unit(seg)) if seg.class == SoundClass::Vowel)
}

fn match_segment_pattern(
    seg: &WorkSegment,
    pat: &SegmentPattern,
    prev: &[WorkSegment],
    first_vowel_in_element: Option<bool>,
) -> bool {
    if !pat.sound.is_empty() && !pat.sound.iter().any(|s| s == &seg.sound) {
        return false;
    }
    if pat.not_sound.iter().any(|s| s == &seg.sound) {
        return false;
    }
    if !pat.ipa.is_empty() && !pat.ipa.iter().any(|s| s == &seg.ipa) {
        return false;
    }
    if !pat.original.is_empty() && !pat.original.iter().any(|s| s == &seg.original) {
        return false;
    }
    if pat.not_original.iter().any(|s| s == &seg.original) {
        return false;
    }
    if let Some(c) = pat.class
        && seg.class != c
    {
        return false;
    }
    if let Some(h) = pat.height
        && seg.features.height != Some(h)
    {
        return false;
    }
    if let Some(b) = pat.backness
        && seg.features.backness != Some(b)
    {
        return false;
    }
    if let Some(r) = pat.round
        && seg.features.round != Some(r)
    {
        return false;
    }
    if let Some(l) = pat.length
        && seg.features.length != Some(l)
    {
        return false;
    }
    if let Some(n) = pat.nasal
        && seg.features.nasal != Some(n)
    {
        return false;
    }
    if let Some(p) = pat.place
        && seg.features.place != Some(p)
    {
        return false;
    }
    if let Some(m) = pat.manner
        && seg.features.manner != Some(m)
    {
        return false;
    }
    if let Some(v) = pat.voice
        && seg.features.voice != Some(v)
    {
        return false;
    }
    if let Some(voiced) = pat.voiced
        && seg.is_voiced() != voiced
    {
        return false;
    }
    if let Some(syl) = pat.syllabic
        && seg.syllabic != syl
    {
        return false;
    }
    if let Some(diph) = pat.diphthong
        && seg.diphthong != diph
    {
        return false;
    }
    if let Some(first_v) = pat.first_vowel_in_element
        && first_vowel_in_element != Some(first_v)
    {
        return false;
    }
    if let Some(ref_idx) = pat.same_as {
        let Some(target) = prev.get(usize::from(ref_idx)) else {
            return false;
        };
        if seg.sound != target.sound {
            return false;
        }
    }
    true
}

fn match_left_context(items: &[WorkItem], match_start: usize, left: &[ContextPattern]) -> bool {
    if left.is_empty() {
        return true;
    }
    let mut pos = match_start as isize - 1;
    for pat in left.iter().rev() {
        if pos < 0 {
            if pat.boundary == Some(ContextBoundary::Word) {
                pos -= 1;
                continue;
            }
            return false;
        }
        if !match_context_item(&items[pos as usize], pat) {
            return false;
        }
        pos -= 1;
    }
    true
}

fn match_right_context(items: &[WorkItem], match_end: usize, right: &[ContextPattern]) -> bool {
    if right.is_empty() {
        return true;
    }
    let mut pos = match_end;
    for pat in right {
        if pos >= items.len() {
            if pat.boundary == Some(ContextBoundary::Word) {
                pos += 1;
                continue;
            }
            return false;
        }
        if !match_context_item(&items[pos], pat) {
            return false;
        }
        pos += 1;
    }
    true
}

fn match_context_item(item: &WorkItem, pat: &ContextPattern) -> bool {
    if let Some(cb) = pat.boundary {
        return matches!(
            (cb, item),
            (
                ContextBoundary::Element,
                WorkItem::Boundary(Boundary::Element)
            )
        );
    }
    match item {
        WorkItem::Boundary(_) => {
            if pat.not_boundary == Some(true) {
                return false;
            }
            false
        }
        WorkItem::Unit(seg) => match_segment_pattern(seg, &pat.segment, &[], None),
    }
}

fn apply_feature_overrides(base: &mut FeatureSet, overrides: &FeatureSet) {
    if overrides.height.is_some() {
        base.height = overrides.height;
    }
    if overrides.backness.is_some() {
        base.backness = overrides.backness;
    }
    if overrides.round.is_some() {
        base.round = overrides.round;
    }
    if overrides.length.is_some() {
        base.length = overrides.length;
    }
    if overrides.nasal.is_some() {
        base.nasal = overrides.nasal;
    }
    if overrides.place.is_some() {
        base.place = overrides.place;
    }
    if overrides.manner.is_some() {
        base.manner = overrides.manner;
    }
    if overrides.voice.is_some() {
        base.voice = overrides.voice;
    }
}

fn split_into_elements(items: &[WorkItem]) -> Vec<Vec<WorkSegment>> {
    let mut elements = Vec::new();
    let mut current = Vec::new();
    for item in items {
        match item {
            WorkItem::Boundary(Boundary::Element) => {
                if !current.is_empty() {
                    elements.push(std::mem::take(&mut current));
                }
            }
            WorkItem::Boundary(Boundary::Word) => {}
            WorkItem::Unit(seg) => current.push(seg.clone()),
        }
    }
    if !current.is_empty() {
        elements.push(current);
    }
    elements
}

fn syllabify_element(segs: &[WorkSegment], lang: &LanguagePronounceFile) -> Vec<Syllable> {
    let parts: Vec<SyllPart> = segs
        .iter()
        .map(|s| SyllPart {
            ipa: s.ipa.clone(),
            is_nucleus: s.is_nucleus(),
            sound: s.sound.clone(),
            features: s.features.clone(),
            span: s.span,
        })
        .collect();

    let nuclei: Vec<usize> = parts
        .iter()
        .enumerate()
        .filter_map(|(i, p)| p.is_nucleus.then_some(i))
        .collect();

    if nuclei.is_empty() {
        let ipa = parts.iter().map(|p| p.ipa.as_str()).collect::<String>();
        let span = Span::new(parts[0].span.start, parts[parts.len() - 1].span.end);
        return vec![Syllable {
            ipa,
            stress: StressLevel::Unstressed,
            span,
        }];
    }

    let mut out = Vec::with_capacity(nuclei.len());
    let mut pending_onset: Vec<String> = parts[..nuclei[0]].iter().map(|p| p.ipa.clone()).collect();
    let mut syll_start = parts[0].span.start;

    for (n_idx, &nuc_pos) in nuclei.iter().enumerate() {
        let mut syll_ipa = pending_onset.concat();
        syll_ipa.push_str(&parts[nuc_pos].ipa);
        pending_onset.clear();

        if n_idx + 1 < nuclei.len() {
            let next_nuc = nuclei[n_idx + 1];
            let cluster = &parts[(nuc_pos + 1)..next_nuc];

            if cluster.is_empty() {
                let span = Span::new(syll_start, parts[nuc_pos].span.end);
                out.push(Syllable {
                    ipa: syll_ipa,
                    stress: StressLevel::Unstressed,
                    span,
                });
                syll_start = parts[next_nuc].span.start;
            } else if cluster.len() == 1
                && lang.syllables.split_geminates
                && cluster[0].features.length == Some(SegmentLength::Long)
            {
                let single = strip_length_mark(&cluster[0].ipa);
                syll_ipa.push_str(single);
                let span = Span::new(syll_start, cluster[0].span.end);
                out.push(Syllable {
                    ipa: syll_ipa,
                    stress: StressLevel::Unstressed,
                    span,
                });
                pending_onset.push(single.to_owned());
                syll_start = cluster[0].span.start;
            } else {
                let onset_len = choose_onset_len(cluster, &lang.syllables.allowed_onsets);
                let split = cluster.len() - onset_len;
                for coda_seg in &cluster[..split] {
                    syll_ipa.push_str(&coda_seg.ipa);
                }
                let end_span = if split > 0 {
                    cluster[split - 1].span.end
                } else {
                    parts[nuc_pos].span.end
                };
                out.push(Syllable {
                    ipa: syll_ipa,
                    stress: StressLevel::Unstressed,
                    span: Span::new(syll_start, end_span),
                });
                for onset_seg in &cluster[split..] {
                    pending_onset.push(onset_seg.ipa.clone());
                }
                syll_start = if split < cluster.len() {
                    cluster[split].span.start
                } else {
                    parts[next_nuc].span.start
                };
            }
        } else {
            for coda_seg in &parts[(nuc_pos + 1)..] {
                syll_ipa.push_str(&coda_seg.ipa);
            }
            let end_span = parts[parts.len() - 1].span.end;
            out.push(Syllable {
                ipa: syll_ipa,
                stress: StressLevel::Unstressed,
                span: Span::new(syll_start, end_span),
            });
        }
    }

    out
}

fn choose_onset_len(cluster: &[SyllPart], allowed_onsets: &[Vec<String>]) -> usize {
    let max_try = cluster.len().min(3);
    for len in (2..=max_try).rev() {
        let slice = &cluster[(cluster.len() - len)..];
        if allowed_onsets.iter().any(|pat| {
            pat.len() == len
                && pat.iter().zip(slice.iter()).all(|(p, seg)| {
                    let base_ipa = strip_length_mark(&seg.ipa);
                    p == &seg.sound || p == &seg.ipa || p == base_ipa
                })
        }) {
            return len;
        }
    }
    1
}

fn strip_length_mark(ipa: &str) -> &str {
    ipa.trim_end_matches('ː')
}

fn format_items_ipa(items: &[WorkItem]) -> String {
    let mut out = String::new();
    for item in items {
        match item {
            WorkItem::Unit(seg) => out.push_str(&seg.ipa),
            WorkItem::Boundary(Boundary::Element) => out.push('+'),
            WorkItem::Boundary(Boundary::Word) => out.push(' '),
        }
    }
    out
}

fn format_syllables(
    syllables: &[Syllable],
    mark_boundaries: bool,
    mark_monosyllable: bool,
) -> String {
    if syllables.is_empty() {
        return String::new();
    }
    let single = syllables.len() == 1;
    let mut out = String::new();
    for (idx, syll) in syllables.iter().enumerate() {
        match syll.stress {
            StressLevel::Primary => {
                if !single || mark_monosyllable {
                    out.push('ˈ');
                }
            }
            StressLevel::Secondary => {
                out.push('ˌ');
            }
            StressLevel::Unstressed => {
                if idx > 0 && mark_boundaries {
                    out.push('.');
                }
            }
        }
        out.push_str(&syll.ipa);
    }
    out
}
