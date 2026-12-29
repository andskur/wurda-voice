//! Canonical data models for pronunciation sources, language rules, and rule packs.
//!
//! All types avoid `#[serde(untagged)]` and unbounded recursion so `postcard`
//! binary serialization stays deterministic and lossless.

use serde::{Deserialize, Serialize};
use wurda_alphabet::{
    FeatureSet, Manner, Place, SegmentLength, SoundClass, VowelBackness, VowelHeight, YesNo,
};

/// Expected file format version for TOML data files.
pub const DATA_FORMAT_VERSION: u32 = 1;

/// Broad word class passed by callers to disambiguate prefix stress.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WordClass {
    /// Noun or proper name.
    Noun,
    /// Verb.
    Verb,
    /// Adjective.
    Adjective,
    /// Adverb.
    Adverb,
    /// Any other or unspecified word class.
    Other,
}

/// Parsed `pack.toml` metadata file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackMetadataFile {
    /// File format version (must be 1).
    pub format_version: u32,
    /// Date-plus-counter content version (for example `2026.12.1`).
    pub content_version: String,
}

/// Bibliographic or corpus source entry from `sources.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceDef {
    /// Stable source key cited by rules and language files.
    pub id: String,
    /// Work title.
    pub title: String,
    /// Optional author list.
    #[serde(default)]
    pub authors: Vec<String>,
    /// Optional publication year.
    #[serde(default)]
    pub year: Option<u32>,
    /// Optional publisher name.
    #[serde(default)]
    pub publisher: Option<String>,
    /// Optional URL.
    #[serde(default)]
    pub url: Option<String>,
    /// Full formatted citation string.
    pub reference: String,
    /// Optional clarifying note.
    #[serde(default)]
    pub note: Option<String>,
}

/// Parsed `sources.toml` file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourcesFile {
    /// File format version (must be 1).
    pub format_version: u32,
    /// Registered source entries.
    pub source: Vec<SourceDef>,
}

/// Boundary token matched in left or right rule contexts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ContextBoundary {
    /// Word boundary (`#`).
    #[serde(rename = "#")]
    Word,
    /// Compound element boundary (`+`).
    #[serde(rename = "+")]
    Element,
}

/// Default IPA override for a shared inventory sound.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DefaultIpaEntry {
    /// Sound identifier from `wurda-alphabet`.
    pub sound: String,
    /// Optional length qualifier.
    #[serde(default)]
    pub length: Option<SegmentLength>,
    /// Optional nasality qualifier.
    #[serde(default)]
    pub nasal: Option<YesNo>,
    /// Base IPA string emitted for matching segments.
    pub ipa: String,
    /// Plain-English explanation.
    pub note: String,
    /// Registered source IDs supporting this value.
    pub sources: Vec<String>,
}

/// Pre-segmentation character substitution declared by a language file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InputSubstitution {
    /// Source substring matched in lowercased NFC input.
    pub from: String,
    /// Replacement string passed to `wurda-alphabet` (same character count as `from`).
    pub to: String,
    /// Plain-English explanation.
    pub note: String,
    /// Registered source IDs supporting this substitution.
    pub sources: Vec<String>,
}

/// Default rendering settings for a language file.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct DefaultsConfig {
    /// Mark appended for long vowels and consonants (for example `"ː"`).
    #[serde(default)]
    pub length_long_mark: Option<String>,
    /// Mark appended for overlong vowels (for example `"ːː"`).
    #[serde(default)]
    pub length_overlong_mark: Option<String>,
    /// Combining mark appended for nasal vowels (for example `"\u{0303}"`).
    #[serde(default)]
    pub nasal_mark: Option<String>,
    /// Per-sound base IPA overrides.
    #[serde(default)]
    pub default_ipa: Vec<DefaultIpaEntry>,
    /// Optional pre-segmentation substitutions preserving original input spans and slices.
    #[serde(default)]
    pub input_substitutions: Vec<InputSubstitution>,
}

/// Match pattern for a single working segment in Stage 1 or Stage 2.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct SegmentPattern {
    /// One or more allowed sound identifiers.
    #[serde(default)]
    pub sound: Vec<String>,
    /// Disallowed sound identifiers.
    #[serde(default)]
    pub not_sound: Vec<String>,
    /// One or more allowed current IPA strings.
    #[serde(default)]
    pub ipa: Vec<String>,
    /// One or more allowed lowercased NFC original input slices.
    #[serde(default)]
    pub original: Vec<String>,
    /// Disallowed lowercased NFC original input slices.
    #[serde(default)]
    pub not_original: Vec<String>,
    /// Required broad class (`vowel` or `consonant`).
    #[serde(default)]
    pub class: Option<SoundClass>,
    /// Required vowel height.
    #[serde(default)]
    pub height: Option<VowelHeight>,
    /// Required vowel backness.
    #[serde(default)]
    pub backness: Option<VowelBackness>,
    /// Required vowel rounding.
    #[serde(default)]
    pub round: Option<YesNo>,
    /// Required segment length.
    #[serde(default)]
    pub length: Option<SegmentLength>,
    /// Required vowel nasality.
    #[serde(default)]
    pub nasal: Option<YesNo>,
    /// Required consonant place.
    #[serde(default)]
    pub place: Option<Place>,
    /// Required consonant manner.
    #[serde(default)]
    pub manner: Option<Manner>,
    /// Required consonant voicing.
    #[serde(default)]
    pub voice: Option<YesNo>,
    /// True if segment is a vowel or a voiced consonant.
    #[serde(default)]
    pub voiced: Option<bool>,
    /// Required syllabic flag.
    #[serde(default)]
    pub syllabic: Option<bool>,
    /// Required diphthong flag.
    #[serde(default)]
    pub diphthong: Option<bool>,
    /// When `true`, matches only the first vowel unit in its enclosing compound element.
    #[serde(default)]
    pub first_vowel_in_element: Option<bool>,
    /// Require same sound ID as an earlier index in `match`.
    #[serde(default)]
    pub same_as: Option<u8>,
}

/// Context pattern for left or right neighbouring units or boundaries.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ContextPattern {
    /// Match a word (`#`) or compound element (`+`) boundary.
    #[serde(default)]
    pub boundary: Option<ContextBoundary>,
    /// When `true`, match only a non-boundary segment.
    #[serde(default)]
    pub not_boundary: Option<bool>,
    /// Embedded segment constraints when matching a segment.
    pub segment: SegmentPattern,
}

/// Word-level guard controlling when a sound rule may fire.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct WordGuard {
    /// Rule fires only if the normalised word contains none of these substrings.
    #[serde(default)]
    pub lacks_any_char: Vec<String>,
    /// Rule fires only if the normalised word contains at least one of these substrings.
    #[serde(default)]
    pub has_any_char: Vec<String>,
}

/// Segment emitted by a `Replace` sound rule action.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReplacementSegment {
    /// Sound identifier assigned to the replacement segment.
    pub sound: String,
    /// IPA string assigned to the replacement segment.
    pub ipa: String,
    /// Broad articulatory class.
    pub class: SoundClass,
    /// Optional feature overrides.
    #[serde(default)]
    pub features: Option<FeatureSet>,
    /// Optional syllabic flag.
    #[serde(default)]
    pub syllabic: Option<bool>,
    /// Optional diphthong flag.
    #[serde(default)]
    pub diphthong: Option<bool>,
}

/// Action performed when a Stage 1 sound rule matches.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SoundRuleAction {
    /// Update IPA (and optionally features or syllabic flag) of a single matched segment.
    SetIpa {
        /// New IPA string.
        ipa: String,
        /// Optional feature overrides.
        #[serde(default)]
        features: Option<FeatureSet>,
        /// Optional syllabic flag override.
        #[serde(default)]
        syllabic: Option<bool>,
    },
    /// Merge two or three matched segments into one segment covering the union span.
    Merge {
        /// Optional sound identifier for the merged segment (defaults to joined input IDs).
        #[serde(default)]
        sound: Option<String>,
        /// Merged IPA string.
        ipa: String,
        /// Optional class override (defaults to first matched segment's class).
        #[serde(default)]
        class: Option<SoundClass>,
        /// Optional feature overrides.
        #[serde(default)]
        features: Option<FeatureSet>,
        /// Optional syllabic flag override.
        #[serde(default)]
        syllabic: Option<bool>,
        /// Whether the merged segment represents a diphthong.
        #[serde(default)]
        diphthong: Option<bool>,
    },
    /// Replace matched segment(s) with zero or more replacement segments.
    Replace {
        /// Replacement segment list.
        segments: Vec<ReplacementSegment>,
    },
    /// Delete the matched segment(s).
    Delete(bool),
    /// Refuse to pronounce the word and explain why.
    Refuse {
        /// Plain-English explanation returned to callers.
        reason: String,
    },
}

/// Ordered Stage 1 contextual sound or refusal rule.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SoundRule {
    /// Unique rule identifier within the language file.
    pub id: String,
    /// Plain short English explanation recorded in the trace.
    pub note: String,
    /// Registered source IDs supporting this rule.
    pub sources: Vec<String>,
    /// One to three consecutive segments to match.
    pub r#match: Vec<SegmentPattern>,
    /// Optional left context immediately preceding the match.
    #[serde(default)]
    pub left: Vec<ContextPattern>,
    /// Optional right context immediately following the match.
    #[serde(default)]
    pub right: Vec<ContextPattern>,
    /// Optional word-level guard.
    #[serde(default)]
    pub word_guard: Option<WordGuard>,
    /// When `true`, rule fires only when caller flags the input as undotted orthography.
    #[serde(default)]
    pub only_when_undotted: Option<bool>,
    /// Transformation or refusal action.
    pub action: SoundRuleAction,
}

/// Stage 2 rule marking a consonant as syllabic before syllabification.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyllabicConsonantRule {
    /// Unique rule identifier within the language file.
    pub id: String,
    /// Plain short English explanation recorded in the trace.
    pub note: String,
    /// Registered source IDs supporting this rule.
    pub sources: Vec<String>,
    /// Target consonant segment pattern.
    pub r#match: SegmentPattern,
    /// Optional left context immediately preceding the consonant.
    #[serde(default)]
    pub left: Vec<ContextPattern>,
    /// Optional right context immediately following the consonant.
    #[serde(default)]
    pub right: Vec<ContextPattern>,
    /// Syllabic IPA string (for example `"r̩"`).
    pub ipa: String,
}

/// Stage 2 syllabification configuration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyllablesConfig {
    /// Registered source IDs supporting the syllabification rules.
    pub sources: Vec<String>,
    /// Whether formatted IPA inserts `.` between syllables.
    pub mark_boundaries: bool,
    /// Whether intervocalic long consonants split as `C.C` across a syllable boundary.
    pub split_geminates: bool,
    /// Allowed 2- or 3-consonant onsets (by sound ID or IPA string).
    #[serde(default)]
    pub allowed_onsets: Vec<Vec<String>>,
    /// Ordered syllabic consonant rules run before syllable splitting.
    #[serde(default)]
    pub syllabic_consonants: Vec<SyllabicConsonantRule>,
}

/// Stage 3 rule marking an unstressed prefix so primary stress shifts to the root.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnstressedPrefixRule {
    /// Unique rule identifier within the language file.
    pub id: String,
    /// Normalised spelling prefix (for example `"ga"` or `"be"`).
    pub prefix: String,
    /// Minimum syllables required after the prefix before shifting stress.
    pub min_remaining_syllables: u8,
    /// When `true`, matches only when an explicit `+` element boundary follows the prefix.
    pub only_with_boundary: bool,
    /// Normalised words excluded from this prefix rule.
    #[serde(default)]
    pub exclude_words: Vec<String>,
    /// If non-empty, rule applies only when the caller specifies one of these word classes.
    #[serde(default)]
    pub word_classes: Vec<WordClass>,
    /// When `true`, inserts the prefix boundary to block voicing across `+` while keeping stress on the prefix.
    #[serde(default)]
    pub keep_stressed: bool,
    /// Plain short English explanation recorded in the trace.
    pub note: String,
    /// Registered source IDs supporting this rule.
    pub sources: Vec<String>,
}

/// Stage 3 stress assignment configuration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StressConfig {
    /// Registered source IDs supporting the default stress rule.
    pub sources: Vec<String>,
    /// Plain short English explanation for default initial stress.
    pub default_note: String,
    /// Whether to write `ˈ` on single-syllable words.
    pub mark_monosyllable: bool,
    /// Whether to mark secondary stress `ˌ` on later compound elements (`+`).
    pub mark_secondary_in_compounds: bool,
    /// Plain short English explanation for compound secondary stress.
    pub compound_note: String,
    /// Registered source IDs supporting compound secondary stress.
    pub compound_sources: Vec<String>,
    /// Stressed leading prefixes after which secondary stress `ˌ` is suppressed on the next element.
    #[serde(default)]
    pub no_secondary_after_prefixes: Vec<String>,
    /// Ordered unstressed prefix rules.
    #[serde(default)]
    pub unstressed_prefixes: Vec<UnstressedPrefixRule>,
}

/// Complete pronunciation rule set for one language.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LanguagePronounceFile {
    /// File format version (must be 1).
    pub format_version: u32,
    /// Language code (for example `"gem-pro"`, `"non"`, `"got"`, `"ang"`, `"ofs"`).
    pub language: String,
    /// Phonology profile ID in `wurda-alphabet` (for example `"non.wiktionary"`).
    pub phonology_profile: String,
    /// Rule file semantic version.
    pub version: String,
    /// Short description of the reconstructed period.
    pub period_note: String,
    /// Registered source IDs cited at language level.
    pub sources: Vec<String>,
    /// Default IPA overrides and diacritic marks.
    #[serde(default)]
    pub defaults: DefaultsConfig,
    /// Ordered Stage 1 sound and refusal rules.
    #[serde(default)]
    pub sound_rule: Vec<SoundRule>,
    /// Stage 2 syllable rules.
    pub syllables: SyllablesConfig,
    /// Stage 3 stress rules.
    pub stress: StressConfig,
}

/// Compiled payload stored inside a `WURDAVP\0` binary rule pack.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RulePackPayload {
    /// Registered bibliographic sources.
    pub sources: Vec<SourceDef>,
    /// Per-language pronunciation rule files, sorted by language code.
    pub languages: Vec<LanguagePronounceFile>,
}
