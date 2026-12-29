//! Authoring tools: TOML parsing, JSON Schema validation, and rule pack compilation.

use std::fmt;
use std::fs;
use std::path::Path;

use jsonschema::{ValidationError, error::ValidationErrorKind};
use serde::Deserialize;
use wurda_alphabet::{
    FeatureSet, Manner, Place, SegmentLength, SoundClass, VowelBackness, VowelHeight, YesNo,
};

use crate::error::PronounceError;
use crate::model::{
    ContextBoundary, ContextPattern, DefaultIpaEntry, DefaultsConfig, InputSubstitution,
    LanguagePronounceFile, PackMetadataFile, ReplacementSegment, RulePackPayload, SegmentPattern,
    SoundRule, SoundRuleAction, SourcesFile, StressConfig, SyllabicConsonantRule, SyllablesConfig,
    UnstressedPrefixRule, WordGuard,
};
use crate::rulepack::{encode_rule_pack, validate_payload, validate_payload_against_alphabet};

const SCHEMA_PACK: &str = include_str!("../../schemas/pack.schema.json");
const SCHEMA_SOURCES: &str = include_str!("../../schemas/sources.schema.json");
const SCHEMA_LANGUAGE: &str = include_str!("../../schemas/language.schema.json");

/// Kind of pronunciation authoring data file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileKind {
    /// Built-in pack metadata (`pack.toml`).
    Pack,
    /// Sources registry (`sources.toml`).
    Sources,
    /// Per-language pronunciation rules (`languages/<lang>.toml`).
    Language,
}

impl FileKind {
    fn schema_str(self) -> &'static str {
        match self {
            Self::Pack => SCHEMA_PACK,
            Self::Sources => SCHEMA_SOURCES,
            Self::Language => SCHEMA_LANGUAGE,
        }
    }
}

/// Classification of an authoring or compilation failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuthoringErrorKind {
    /// Input failed TOML syntax or typed deserialization.
    TomlParse,
    /// Input failed JSON Schema validation.
    SchemaValidation,
    /// Input failed structural integrity checks.
    Integrity,
    /// Reading authoring inputs from disk failed.
    Io,
    /// Encoding the compiled rule pack failed.
    RulePack,
}

/// Error returned by schema validation, TOML loading, or rule pack compilation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthoringError {
    /// Category of the failure.
    pub kind: AuthoringErrorKind,
    /// Input file name where the failure occurred.
    pub file: String,
    /// Offending field or JSON pointer path.
    pub field: String,
    /// Human-readable error message.
    pub message: String,
}

impl AuthoringError {
    fn new(
        kind: AuthoringErrorKind,
        file: impl Into<String>,
        field: impl Into<String>,
        message: impl Into<String>,
    ) -> Self {
        Self {
            kind,
            file: file.into(),
            field: field.into(),
            message: message.into(),
        }
    }
}

impl fmt::Display for AuthoringError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}: {}", self.file, self.field, self.message)
    }
}

impl std::error::Error for AuthoringError {}

impl From<PronounceError> for AuthoringError {
    fn from(err: PronounceError) -> Self {
        Self::new(
            AuthoringErrorKind::RulePack,
            "rule_pack",
            "pack",
            err.to_string(),
        )
    }
}

/// Parses and validates `pack.toml` against `schemas/pack.schema.json`.
pub fn parse_pack(file: &str, toml_src: &str) -> Result<PackMetadataFile, AuthoringError> {
    parse_and_validate(FileKind::Pack, file, toml_src)
}

/// Parses and validates `sources.toml` against `schemas/sources.schema.json`.
pub fn parse_sources(file: &str, toml_src: &str) -> Result<SourcesFile, AuthoringError> {
    parse_and_validate(FileKind::Sources, file, toml_src)
}

/// Parses and validates a language rule TOML file against `schemas/language.schema.json`.
pub fn parse_language(file: &str, toml_src: &str) -> Result<LanguagePronounceFile, AuthoringError> {
    let raw: TomlLanguageFile = parse_and_validate(FileKind::Language, file, toml_src)?;
    Ok(raw.into_canonical())
}

/// Compiles `data_dir` (`sources.toml` and `languages/*.toml`) into a `WURDAVP\0` binary rule pack.
pub fn compile_rule_pack_from_dir(
    data_dir: &Path,
    content_version: &str,
) -> Result<Vec<u8>, AuthoringError> {
    let sources_path = data_dir.join("sources.toml");
    let sources_src = fs::read_to_string(&sources_path).map_err(|err| {
        AuthoringError::new(
            AuthoringErrorKind::Io,
            "sources.toml",
            "file",
            err.to_string(),
        )
    })?;
    let sources_file = parse_sources("sources.toml", &sources_src)?;

    let langs_dir = data_dir.join("languages");
    let mut entries = fs::read_dir(&langs_dir)
        .map_err(|err| {
            AuthoringError::new(AuthoringErrorKind::Io, "languages", "dir", err.to_string())
        })?
        .filter_map(|res| res.ok().map(|e| e.path()))
        .filter(|path| path.is_file() && path.extension().and_then(|s| s.to_str()) == Some("toml"))
        .collect::<Vec<_>>();
    entries.sort();

    let mut languages = Vec::with_capacity(entries.len());
    for path in entries {
        let name = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("language.toml")
            .to_owned();
        let src = fs::read_to_string(&path).map_err(|err| {
            AuthoringError::new(
                AuthoringErrorKind::Io,
                name.clone(),
                "file",
                err.to_string(),
            )
        })?;
        languages.push(parse_language(&name, &src)?);
    }
    languages.sort_by(|a, b| a.language.cmp(&b.language));

    let payload = RulePackPayload {
        sources: sources_file.source,
        languages,
    };
    validate_payload(&payload)?;
    validate_payload_against_alphabet(&payload, wurda_alphabet::Alphabet::builtin()).map_err(
        |err| {
            AuthoringError::new(
                AuthoringErrorKind::Integrity,
                "rule_pack",
                "alphabet",
                err.to_string(),
            )
        },
    )?;
    Ok(encode_rule_pack(content_version, &payload)?)
}

fn parse_and_validate<T: for<'de> Deserialize<'de>>(
    kind: FileKind,
    file_name: &str,
    toml_src: &str,
) -> Result<T, AuthoringError> {
    let toml_val: toml::Value = toml::from_str(toml_src).map_err(|err| {
        AuthoringError::new(
            AuthoringErrorKind::TomlParse,
            file_name,
            "toml",
            err.message().to_string(),
        )
    })?;
    let json_val = serde_json::to_value(&toml_val).map_err(|err| {
        AuthoringError::new(
            AuthoringErrorKind::TomlParse,
            file_name,
            "toml",
            err.to_string(),
        )
    })?;

    let schema_val: serde_json::Value = serde_json::from_str(kind.schema_str()).map_err(|err| {
        AuthoringError::new(
            AuthoringErrorKind::SchemaValidation,
            file_name,
            "<schema>",
            format!("internal schema parse error: {err}"),
        )
    })?;
    let compiled = jsonschema::draft202012::new(&schema_val).map_err(|err| {
        AuthoringError::new(
            AuthoringErrorKind::SchemaValidation,
            file_name,
            "<schema>",
            format!("internal schema compile error: {err}"),
        )
    })?;

    if let Err(err) = compiled.validate(&json_val) {
        let field = format_error_field(&err);
        return Err(AuthoringError::new(
            AuthoringErrorKind::SchemaValidation,
            file_name,
            field,
            err.to_string(),
        ));
    }

    serde_json::from_value(json_val).map_err(|err| {
        AuthoringError::new(
            AuthoringErrorKind::TomlParse,
            file_name,
            "deserialize",
            err.to_string(),
        )
    })
}

fn format_error_field(err: &ValidationError<'_>) -> String {
    let mut parts: Vec<String> = err
        .instance_path()
        .as_str()
        .split('/')
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect();

    match err.kind() {
        ValidationErrorKind::Required { property } => {
            if let Some(name) = property.as_str() {
                parts.push(name.to_owned());
            }
        }
        ValidationErrorKind::AdditionalProperties { unexpected } => {
            if let Some(first) = unexpected.first() {
                parts.push(first.clone());
            }
        }
        _ => {}
    }

    if parts.is_empty() {
        "<root>".to_owned()
    } else {
        parts.join(".")
    }
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum StringOrVec {
    One(String),
    Many(Vec<String>),
}

impl StringOrVec {
    fn into_vec(self) -> Vec<String> {
        match self {
            Self::One(s) => vec![s],
            Self::Many(v) => v,
        }
    }
}

#[derive(Debug, Default, Deserialize)]
struct TomlSegmentPattern {
    #[serde(default)]
    sound: Option<StringOrVec>,
    #[serde(default)]
    not_sound: Vec<String>,
    #[serde(default)]
    ipa: Option<StringOrVec>,
    #[serde(default)]
    original: Option<StringOrVec>,
    #[serde(default)]
    not_original: Vec<String>,
    #[serde(default)]
    class: Option<SoundClass>,
    #[serde(default)]
    height: Option<VowelHeight>,
    #[serde(default)]
    backness: Option<VowelBackness>,
    #[serde(default)]
    round: Option<YesNo>,
    #[serde(default)]
    length: Option<SegmentLength>,
    #[serde(default)]
    nasal: Option<YesNo>,
    #[serde(default)]
    place: Option<Place>,
    #[serde(default)]
    manner: Option<Manner>,
    #[serde(default)]
    voice: Option<YesNo>,
    #[serde(default)]
    voiced: Option<bool>,
    #[serde(default)]
    syllabic: Option<bool>,
    #[serde(default)]
    diphthong: Option<bool>,
    #[serde(default)]
    first_vowel_in_element: Option<bool>,
    #[serde(default)]
    same_as: Option<u8>,
}

impl TomlSegmentPattern {
    fn into_canonical(self) -> SegmentPattern {
        SegmentPattern {
            sound: self.sound.map_or_else(Vec::new, StringOrVec::into_vec),
            not_sound: self.not_sound,
            ipa: self.ipa.map_or_else(Vec::new, StringOrVec::into_vec),
            original: self.original.map_or_else(Vec::new, StringOrVec::into_vec),
            not_original: self.not_original,
            class: self.class,
            height: self.height,
            backness: self.backness,
            round: self.round,
            length: self.length,
            nasal: self.nasal,
            place: self.place,
            manner: self.manner,
            voice: self.voice,
            voiced: self.voiced,
            syllabic: self.syllabic,
            diphthong: self.diphthong,
            first_vowel_in_element: self.first_vowel_in_element,
            same_as: self.same_as,
        }
    }
}

#[derive(Debug, Default, Deserialize)]
struct TomlContextPattern {
    #[serde(default)]
    boundary: Option<ContextBoundary>,
    #[serde(default)]
    not_boundary: Option<bool>,
    #[serde(flatten)]
    segment: TomlSegmentPattern,
}

impl TomlContextPattern {
    fn into_canonical(self) -> ContextPattern {
        ContextPattern {
            boundary: self.boundary,
            not_boundary: self.not_boundary,
            segment: self.segment.into_canonical(),
        }
    }
}

#[derive(Debug, Deserialize)]
struct TomlSoundRule {
    id: String,
    note: String,
    sources: Vec<String>,
    r#match: Vec<TomlSegmentPattern>,
    #[serde(default)]
    left: Vec<TomlContextPattern>,
    #[serde(default)]
    right: Vec<TomlContextPattern>,
    #[serde(default)]
    word_guard: Option<WordGuard>,
    #[serde(default)]
    only_when_undotted: Option<bool>,
    action: TomlSoundRuleAction,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
enum TomlSoundRuleAction {
    SetIpa {
        ipa: String,
        #[serde(default)]
        features: Option<FeatureSet>,
        #[serde(default)]
        syllabic: Option<bool>,
    },
    Merge {
        #[serde(default)]
        sound: Option<String>,
        ipa: String,
        #[serde(default)]
        class: Option<SoundClass>,
        #[serde(default)]
        features: Option<FeatureSet>,
        #[serde(default)]
        syllabic: Option<bool>,
        #[serde(default)]
        diphthong: Option<bool>,
    },
    Replace {
        segments: Vec<ReplacementSegment>,
    },
    Delete(bool),
    Refuse {
        reason: String,
    },
}

impl TomlSoundRuleAction {
    fn into_canonical(self) -> SoundRuleAction {
        match self {
            Self::SetIpa {
                ipa,
                features,
                syllabic,
            } => SoundRuleAction::SetIpa {
                ipa,
                features,
                syllabic,
            },
            Self::Merge {
                sound,
                ipa,
                class,
                features,
                syllabic,
                diphthong,
            } => SoundRuleAction::Merge {
                sound,
                ipa,
                class,
                features,
                syllabic,
                diphthong,
            },
            Self::Replace { segments } => SoundRuleAction::Replace { segments },
            Self::Delete(flag) => SoundRuleAction::Delete(flag),
            Self::Refuse { reason } => SoundRuleAction::Refuse { reason },
        }
    }
}

#[derive(Debug, Deserialize)]
struct TomlSyllabicConsonantRule {
    id: String,
    note: String,
    sources: Vec<String>,
    r#match: TomlSegmentPattern,
    #[serde(default)]
    left: Vec<TomlContextPattern>,
    #[serde(default)]
    right: Vec<TomlContextPattern>,
    ipa: String,
}

#[derive(Debug, Deserialize)]
struct TomlSyllablesConfig {
    sources: Vec<String>,
    mark_boundaries: bool,
    split_geminates: bool,
    #[serde(default)]
    allowed_onsets: Vec<Vec<String>>,
    #[serde(default)]
    syllabic_consonants: Vec<TomlSyllabicConsonantRule>,
}

#[derive(Debug, Deserialize)]
struct TomlDefaultsConfig {
    #[serde(default)]
    length_long_mark: Option<String>,
    #[serde(default)]
    length_overlong_mark: Option<String>,
    #[serde(default)]
    nasal_mark: Option<String>,
    #[serde(default)]
    default_ipa: Vec<DefaultIpaEntry>,
    #[serde(default)]
    input_substitutions: Vec<InputSubstitution>,
}

#[derive(Debug, Deserialize)]
struct TomlLanguageFile {
    format_version: u32,
    language: String,
    phonology_profile: String,
    version: String,
    period_note: String,
    sources: Vec<String>,
    defaults: TomlDefaultsConfig,
    #[serde(default)]
    sound_rule: Vec<TomlSoundRule>,
    syllables: TomlSyllablesConfig,
    stress: StressConfig,
}

impl TomlLanguageFile {
    fn into_canonical(self) -> LanguagePronounceFile {
        LanguagePronounceFile {
            format_version: self.format_version,
            language: self.language,
            phonology_profile: self.phonology_profile,
            version: self.version,
            period_note: self.period_note,
            sources: self.sources,
            defaults: DefaultsConfig {
                length_long_mark: self.defaults.length_long_mark,
                length_overlong_mark: self.defaults.length_overlong_mark,
                nasal_mark: self.defaults.nasal_mark,
                default_ipa: self.defaults.default_ipa,
                input_substitutions: self.defaults.input_substitutions,
            },
            sound_rule: self
                .sound_rule
                .into_iter()
                .map(|r| SoundRule {
                    id: r.id,
                    note: r.note,
                    sources: r.sources,
                    r#match: r
                        .r#match
                        .into_iter()
                        .map(TomlSegmentPattern::into_canonical)
                        .collect(),
                    left: r
                        .left
                        .into_iter()
                        .map(TomlContextPattern::into_canonical)
                        .collect(),
                    right: r
                        .right
                        .into_iter()
                        .map(TomlContextPattern::into_canonical)
                        .collect(),
                    word_guard: r.word_guard,
                    only_when_undotted: r.only_when_undotted,
                    action: r.action.into_canonical(),
                })
                .collect(),
            syllables: SyllablesConfig {
                sources: self.syllables.sources,
                mark_boundaries: self.syllables.mark_boundaries,
                split_geminates: self.syllables.split_geminates,
                allowed_onsets: self.syllables.allowed_onsets,
                syllabic_consonants: self
                    .syllables
                    .syllabic_consonants
                    .into_iter()
                    .map(|s| SyllabicConsonantRule {
                        id: s.id,
                        note: s.note,
                        sources: s.sources,
                        r#match: s.r#match.into_canonical(),
                        left: s
                            .left
                            .into_iter()
                            .map(TomlContextPattern::into_canonical)
                            .collect(),
                        right: s
                            .right
                            .into_iter()
                            .map(TomlContextPattern::into_canonical)
                            .collect(),
                        ipa: s.ipa,
                    })
                    .collect(),
            },
            stress: StressConfig {
                sources: self.stress.sources,
                default_note: self.stress.default_note,
                mark_monosyllable: self.stress.mark_monosyllable,
                mark_secondary_in_compounds: self.stress.mark_secondary_in_compounds,
                compound_note: self.stress.compound_note,
                compound_sources: self.stress.compound_sources,
                no_secondary_after_prefixes: self.stress.no_secondary_after_prefixes,
                unstressed_prefixes: self
                    .stress
                    .unstressed_prefixes
                    .into_iter()
                    .map(|p| UnstressedPrefixRule {
                        id: p.id,
                        prefix: p.prefix,
                        min_remaining_syllables: p.min_remaining_syllables,
                        only_with_boundary: p.only_with_boundary,
                        exclude_words: p.exclude_words,
                        word_classes: p.word_classes,
                        keep_stressed: p.keep_stressed,
                        note: p.note,
                        sources: p.sources,
                    })
                    .collect(),
            },
        }
    }
}
