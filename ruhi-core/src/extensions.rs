//! Declarative Four-Layer Extension Bundle Loader (`manifest.toml`)
//!
//! Implements Track 2D (P2-4) for RuhI's declarative multi-language and keyboard
//! extension architecture defined in `docs/EXTENSION_ARCHITECTURE_SPEC.md`:
//! - Layer 1: `keymap.toml` (Keystroke-to-unit transducer / FSM rules)
//! - Layer 2: `lexicon.tsv` & `morphology.toml` (Lexicon & inflection pack)
//! - Layer 3: `phonetics.toml` (Declarative phonological approximation profile)
//! - Layer 4: `patterns.jsonl` (Contextual syntax & autocorrect patterns)

use crate::engine::EngineResponse;
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt;
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::str::FromStr;
use std::sync::{Arc, OnceLock, RwLock};

/// Unified Finite State Machine archetypes supported by RuhI extensions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum FsmArchetype {
    /// Syllabic combinator FSM (e.g., Bopomofo, Pinyin, Hangul Jamo, Romaji-to-Kana).
    SyllabicCombinator,
    /// Shape-based code-table FSM (e.g., Cangjie, Array30, Four-Corner, Wubi).
    CodeTableShape,
    /// Tokenizing lexeme FSM for alphabetic/Latin/Cyrillic languages with identifier passthrough.
    TokenizingLexeme,
}

impl FsmArchetype {
    /// Parses a string representation into an `FsmArchetype`.
    ///
    /// Accepts canonical `snake_case`, `kebab-case`, and `PascalCase` forms.
    pub fn from_str(s: &str) -> Result<Self, ExtensionError> {
        let normalized = s.trim().to_ascii_lowercase().replace('-', "_");
        match normalized.as_str() {
            "syllabic_combinator" | "syllabiccombinator" => Ok(Self::SyllabicCombinator),
            "code_table_shape" | "codetableshape" => Ok(Self::CodeTableShape),
            "tokenizing_lexeme" | "tokenizinglexeme" => Ok(Self::TokenizingLexeme),
            _ => Err(ExtensionError::InvalidArchetype {
                value: s.trim().to_string(),
            }),
        }
    }

    /// Returns the canonical `snake_case` identifier for this archetype.
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::SyllabicCombinator => "syllabic_combinator",
            Self::CodeTableShape => "code_table_shape",
            Self::TokenizingLexeme => "tokenizing_lexeme",
        }
    }
}

impl FromStr for FsmArchetype {
    type Err = ExtensionError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        FsmArchetype::from_str(s)
    }
}

impl fmt::Display for FsmArchetype {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Errors produced while parsing, validating, or loading an extension bundle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExtensionError {
    Io {
        path: PathBuf,
        message: String,
    },
    TomlParse {
        line: usize,
        message: String,
    },
    MissingRequiredField {
        field: String,
    },
    InvalidFieldValue {
        field: String,
        value: String,
        reason: String,
    },
    InvalidArchetype {
        value: String,
    },
    PathTraversal {
        field: String,
        declared_path: String,
    },
    MissingAsset {
        field: String,
        path: PathBuf,
    },
}

impl fmt::Display for ExtensionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io { path, message } => {
                write!(f, "I/O error at '{}': {}", path.display(), message)
            }
            Self::TomlParse { line, message } => {
                write!(f, "TOML parse error at line {}: {}", line, message)
            }
            Self::MissingRequiredField { field } => {
                write!(f, "missing required manifest field '{}'", field)
            }
            Self::InvalidFieldValue {
                field,
                value,
                reason,
            } => write!(
                f,
                "invalid value '{}' for field '{}': {}",
                value, field, reason
            ),
            Self::InvalidArchetype { value } => {
                write!(
                    f,
                    "invalid FSM archetype '{}'; expected one of: syllabic_combinator, code_table_shape, tokenizing_lexeme",
                    value
                )
            }
            Self::PathTraversal {
                field,
                declared_path,
            } => write!(
                f,
                "unsafe path traversal rejected for '{}' ('{}')",
                field, declared_path
            ),
            Self::MissingAsset { field, path } => {
                write!(
                    f,
                    "declared asset '{}' does not exist at '{}'",
                    field,
                    path.display()
                )
            }
        }
    }
}

impl std::error::Error for ExtensionError {}

/// Severity level for non-fatal or structured bundle diagnostics.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ExtensionValidationSeverity {
    Warning,
    Error,
}

/// Structured validation finding associated with an extension bundle.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExtensionValidationError {
    pub severity: ExtensionValidationSeverity,
    pub field: String,
    pub message: String,
    pub path: Option<PathBuf>,
}

/// Aggregated diagnostics collected during bundle validation.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExtensionDiagnostics {
    pub warnings: Vec<ExtensionValidationError>,
    pub errors: Vec<ExtensionValidationError>,
    pub notes: Vec<String>,
}

impl ExtensionDiagnostics {
    pub fn is_clean(&self) -> bool {
        self.warnings.is_empty() && self.errors.is_empty()
    }

    pub fn has_warnings(&self) -> bool {
        !self.warnings.is_empty()
    }

    pub fn has_errors(&self) -> bool {
        !self.errors.is_empty()
    }
}

/// Typed scalar/array value parsed from the zero-dependency TOML subset.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum TomlValue {
    String(String),
    Integer(i64),
    Boolean(bool),
    Array(Vec<String>),
}

impl TomlValue {
    fn type_name(&self) -> &'static str {
        match self {
            Self::String(_) => "string",
            Self::Integer(_) => "integer",
            Self::Boolean(_) => "boolean",
            Self::Array(_) => "array",
        }
    }

    fn as_str(&self) -> Option<&str> {
        match self {
            Self::String(s) => Some(s.as_str()),
            _ => None,
        }
    }

    fn as_bool(&self) -> Option<bool> {
        match self {
            Self::Boolean(b) => Some(*b),
            _ => None,
        }
    }

    fn as_i64(&self) -> Option<i64> {
        match self {
            Self::Integer(i) => Some(*i),
            _ => None,
        }
    }

    fn as_string_array(&self) -> Option<&[String]> {
        match self {
            Self::Array(arr) => Some(arr.as_slice()),
            _ => None,
        }
    }
}

/// Optional UI presentation hints declared under `[ui]` in `manifest.toml`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UiHints {
    pub indicator: Option<String>,
    pub display_name: Option<String>,
    pub capslock_switch: Option<String>,
    pub extra: BTreeMap<String, TomlValue>,
}

/// Optional FSM configuration hints declared under `[fsm]` in `manifest.toml`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FsmHints {
    pub max_buffer_len: Option<usize>,
    pub tab_prefix_completion: Option<bool>,
    pub passthrough_identifiers: Option<bool>,
    pub extra: BTreeMap<String, TomlValue>,
}

/// Parsed representation of `manifest.toml` for a 4-layer declarative RuhI extension.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExtensionManifest {
    pub id: String,
    pub name: String,
    pub version: String,
    /// BCP-47 language tag (populated from `language_code` or `bcp47`).
    pub language_code: String,
    pub archetype: FsmArchetype,
    pub author: Option<String>,
    pub description: Option<String>,
    pub license: Option<String>,
    pub min_core_version: Option<String>,
    pub tags: Vec<String>,
    /// Layer 1: Keystroke-to-unit transducer (`keymap.toml`).
    pub keymap: Option<String>,
    /// Layer 2: Normalized lexicon TSV (`lexicon.tsv`).
    pub lexicon: Option<String>,
    /// Layer 2: Inflection & contraction rules (`morphology.toml`).
    pub morphology: Option<String>,
    /// Layer 3: Declarative phonological approximation profile (`phonetics.toml`).
    pub phonetics: Option<String>,
    /// Layer 4: Contextual syntax patterns & autocorrect whitelist (`patterns.jsonl`).
    pub patterns: Option<String>,
    pub ui: UiHints,
    pub fsm: FsmHints,
}

impl ExtensionManifest {
    /// Returns the BCP-47 language code for this extension.
    pub fn bcp47(&self) -> &str {
        &self.language_code
    }

    /// Returns all five four-layer asset declarations as `(field_name, Option<&str>)`.
    pub fn declared_assets(&self) -> [(&'static str, Option<&str>); 5] {
        [
            ("keymap", self.keymap.as_deref()),
            ("lexicon", self.lexicon.as_deref()),
            ("morphology", self.morphology.as_deref()),
            ("phonetics", self.phonetics.as_deref()),
            ("patterns", self.patterns.as_deref()),
        ]
    }
}

/// Resolved filesystem paths inside `bundle_dir` for declared assets.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResolvedExtensionAssets {
    pub keymap: Option<PathBuf>,
    pub lexicon: Option<PathBuf>,
    pub morphology: Option<PathBuf>,
    pub phonetics: Option<PathBuf>,
    pub patterns: Option<PathBuf>,
}

/// Loaded and validated extension bundle ready for runtime registration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadedExtensionBundle {
    pub manifest: ExtensionManifest,
    pub bundle_dir: PathBuf,
    pub manifest_path: PathBuf,
    pub assets: ResolvedExtensionAssets,
    pub diagnostics: ExtensionDiagnostics,
}

#[derive(Debug, Clone)]
struct ParsedEntry {
    section: String,
    key: String,
    value: TomlValue,
    line: usize,
}

/// Parses a `manifest.toml` source string using a zero-dependency TOML subset parser.
///
/// Supports `[sections]`, `#` comments (full-line and inline), double-quoted and
/// single-quoted strings, single-line and multi-line string arrays `["a", "b"]`,
/// booleans, and integers, returning line-numbered errors on malformed syntax.
pub fn parse_manifest_toml(src: &str) -> Result<ExtensionManifest, ExtensionError> {
    let entries = parse_toml_entries(src)?;

    let mut id: Option<String> = None;
    let mut name: Option<String> = None;
    let mut version: Option<String> = None;
    let mut language_code: Option<String> = None;
    let mut bcp47: Option<String> = None;
    let mut archetype_raw: Option<String> = None;
    let mut author: Option<String> = None;
    let mut description: Option<String> = None;
    let mut license: Option<String> = None;
    let mut min_core_version: Option<String> = None;
    let mut tags: Vec<String> = Vec::new();

    let mut keymap: Option<String> = None;
    let mut lexicon: Option<String> = None;
    let mut morphology: Option<String> = None;
    let mut phonetics: Option<String> = None;
    let mut patterns: Option<String> = None;

    let mut ui = UiHints::default();
    let mut fsm = FsmHints::default();

    for entry in entries {
        let sec = entry.section.as_str();
        let key = entry.key.as_str();

        match sec {
            "" | "extension" | "package" | "manifest" => match key {
                "id" => id = Some(expect_non_empty_string("id", &entry.value)?),
                "name" => name = Some(expect_non_empty_string("name", &entry.value)?),
                "version" => version = Some(expect_non_empty_string("version", &entry.value)?),
                "language_code" => {
                    language_code = Some(expect_non_empty_string("language_code", &entry.value)?)
                }
                "bcp47" => bcp47 = Some(expect_non_empty_string("bcp47", &entry.value)?),
                "archetype" => {
                    archetype_raw = Some(expect_non_empty_string("archetype", &entry.value)?)
                }
                "author" => author = Some(expect_string("author", &entry.value)?),
                "description" => description = Some(expect_string("description", &entry.value)?),
                "license" => license = Some(expect_string("license", &entry.value)?),
                "min_core_version" => {
                    min_core_version = Some(expect_string("min_core_version", &entry.value)?)
                }
                "tags" => tags = expect_string_array("tags", &entry.value)?,
                "keymap" => set_layer_field(&mut keymap, "keymap", &entry.value, entry.line)?,
                "lexicon" => set_layer_field(&mut lexicon, "lexicon", &entry.value, entry.line)?,
                "morphology" => {
                    set_layer_field(&mut morphology, "morphology", &entry.value, entry.line)?
                }
                "phonetics" => {
                    set_layer_field(&mut phonetics, "phonetics", &entry.value, entry.line)?
                }
                "patterns" => set_layer_field(&mut patterns, "patterns", &entry.value, entry.line)?,
                _ => {
                    return Err(ExtensionError::TomlParse {
                        line: entry.line,
                        message: format!("unknown manifest key '{}' in section [{}]", key, sec),
                    });
                }
            },
            "layers" | "files" => match key {
                "keymap" => set_layer_field(&mut keymap, "keymap", &entry.value, entry.line)?,
                "lexicon" => set_layer_field(&mut lexicon, "lexicon", &entry.value, entry.line)?,
                "morphology" => {
                    set_layer_field(&mut morphology, "morphology", &entry.value, entry.line)?
                }
                "phonetics" => {
                    set_layer_field(&mut phonetics, "phonetics", &entry.value, entry.line)?
                }
                "patterns" => set_layer_field(&mut patterns, "patterns", &entry.value, entry.line)?,
                _ => {
                    return Err(ExtensionError::TomlParse {
                        line: entry.line,
                        message: format!("unknown layer key '{}' in [{}]", key, sec),
                    });
                }
            },
            "ui" => match key {
                "indicator" => ui.indicator = Some(expect_string("ui.indicator", &entry.value)?),
                "display_name" => {
                    ui.display_name = Some(expect_string("ui.display_name", &entry.value)?)
                }
                "capslock_switch" => {
                    ui.capslock_switch = Some(expect_string("ui.capslock_switch", &entry.value)?)
                }
                _ => {
                    ui.extra.insert(key.to_string(), entry.value);
                }
            },
            "fsm" => match key {
                "max_buffer_len" => {
                    let raw = expect_integer("fsm.max_buffer_len", &entry.value)?;
                    if raw <= 0 {
                        return Err(ExtensionError::InvalidFieldValue {
                            field: "fsm.max_buffer_len".to_string(),
                            value: raw.to_string(),
                            reason: "must be a positive integer".to_string(),
                        });
                    }
                    fsm.max_buffer_len = Some(raw as usize);
                }
                "tab_prefix_completion" => {
                    fsm.tab_prefix_completion =
                        Some(expect_bool("fsm.tab_prefix_completion", &entry.value)?);
                }
                "passthrough_identifiers" => {
                    fsm.passthrough_identifiers =
                        Some(expect_bool("fsm.passthrough_identifiers", &entry.value)?);
                }
                _ => {
                    fsm.extra.insert(key.to_string(), entry.value);
                }
            },
            other => {
                return Err(ExtensionError::TomlParse {
                    line: entry.line,
                    message: format!("unsupported section '[{}]'", other),
                });
            }
        }
    }

    let id = id.ok_or_else(|| ExtensionError::MissingRequiredField {
        field: "id".to_string(),
    })?;
    validate_extension_id(&id)?;

    let name = name.ok_or_else(|| ExtensionError::MissingRequiredField {
        field: "name".to_string(),
    })?;
    let version = version.ok_or_else(|| ExtensionError::MissingRequiredField {
        field: "version".to_string(),
    })?;

    let resolved_lang = match (language_code, bcp47) {
        (Some(lc), Some(b)) => {
            if !lc.eq_ignore_ascii_case(&b) {
                return Err(ExtensionError::InvalidFieldValue {
                    field: "bcp47".to_string(),
                    value: b,
                    reason: format!("conflicts with language_code '{}'", lc),
                });
            }
            lc
        }
        (Some(lc), None) => lc,
        (None, Some(b)) => b,
        (None, None) => {
            return Err(ExtensionError::MissingRequiredField {
                field: "language_code".to_string(),
            });
        }
    };

    let archetype_str = archetype_raw.ok_or_else(|| ExtensionError::MissingRequiredField {
        field: "archetype".to_string(),
    })?;
    let archetype = FsmArchetype::from_str(&archetype_str)?;

    Ok(ExtensionManifest {
        id,
        name,
        version,
        language_code: resolved_lang,
        archetype,
        author,
        description,
        license,
        min_core_version,
        tags,
        keymap,
        lexicon,
        morphology,
        phonetics,
        patterns,
        ui,
        fsm,
    })
}

/// Loads and validates a declarative extension bundle from `bundle_dir`.
///
/// Validates `manifest.toml`, rejects any path traversal (`..`, rooted paths,
/// drive prefixes, or symlink escapes outside `bundle_dir`), verifies all declared
/// asset files exist as regular files, and populates structured diagnostics.
pub fn load_extension_bundle(bundle_dir: &Path) -> Result<LoadedExtensionBundle, ExtensionError> {
    if !bundle_dir.exists() {
        return Err(ExtensionError::Io {
            path: bundle_dir.to_path_buf(),
            message: "bundle directory does not exist".to_string(),
        });
    }
    if !bundle_dir.is_dir() {
        return Err(ExtensionError::Io {
            path: bundle_dir.to_path_buf(),
            message: "bundle path is not a directory".to_string(),
        });
    }

    let manifest_path = bundle_dir.join("manifest.toml");
    let raw_manifest = fs::read_to_string(&manifest_path).map_err(|e| ExtensionError::Io {
        path: manifest_path.clone(),
        message: e.to_string(),
    })?;

    let manifest = parse_manifest_toml(&raw_manifest)?;
    let canonical_bundle = bundle_dir.canonicalize().ok();

    let mut assets = ResolvedExtensionAssets::default();
    let mut diagnostics = ExtensionDiagnostics::default();

    let resolve_layer = |field: &str,
                         declared: Option<&str>|
     -> Result<Option<PathBuf>, ExtensionError> {
        let Some(rel_str) = declared else {
            return Ok(None);
        };
        let resolved =
            resolve_safe_bundle_path(bundle_dir, canonical_bundle.as_deref(), field, rel_str)?;
        if !resolved.exists() || !resolved.is_file() {
            return Err(ExtensionError::MissingAsset {
                field: field.to_string(),
                path: resolved,
            });
        }
        Ok(Some(resolved))
    };

    assets.keymap = resolve_layer("keymap", manifest.keymap.as_deref())?;
    assets.lexicon = resolve_layer("lexicon", manifest.lexicon.as_deref())?;
    assets.morphology = resolve_layer("morphology", manifest.morphology.as_deref())?;
    assets.phonetics = resolve_layer("phonetics", manifest.phonetics.as_deref())?;
    assets.patterns = resolve_layer("patterns", manifest.patterns.as_deref())?;

    if assets.keymap.is_none() {
        diagnostics.warnings.push(ExtensionValidationError {
            severity: ExtensionValidationSeverity::Warning,
            field: "keymap".to_string(),
            message: "Layer 1 'keymap' is not declared in manifest.toml".to_string(),
            path: None,
        });
    }
    if assets.lexicon.is_none()
        && assets.morphology.is_none()
        && assets.phonetics.is_none()
        && assets.patterns.is_none()
    {
        diagnostics.warnings.push(ExtensionValidationError {
            severity: ExtensionValidationSeverity::Warning,
            field: "layers".to_string(),
            message: "no Layer 2–4 linguistic data assets are declared".to_string(),
            path: None,
        });
    }

    Ok(LoadedExtensionBundle {
        manifest,
        bundle_dir: bundle_dir.to_path_buf(),
        manifest_path,
        assets,
        diagnostics,
    })
}

/// Discovers and loads extension bundles across one or more `extensions/` root directories.
///
/// Roots are scanned in slice order; missing or non-directory roots are skipped without error.
/// Within each root, immediate subdirectories (excluding `.`-prefixed hidden folders and
/// regular files such as `README.md`) are visited in deterministic lexicographical order by
/// directory name.
pub fn discover_extensions(
    search_roots: &[&Path],
) -> Vec<Result<LoadedExtensionBundle, (PathBuf, ExtensionError)>> {
    let mut results = Vec::new();

    for root in search_roots {
        if !root.exists() || !root.is_dir() {
            continue;
        }

        let read_dir = match fs::read_dir(root) {
            Ok(rd) => rd,
            Err(err) => {
                results.push(Err((
                    root.to_path_buf(),
                    ExtensionError::Io {
                        path: root.to_path_buf(),
                        message: err.to_string(),
                    },
                )));
                continue;
            }
        };

        let mut subdirs: Vec<(String, PathBuf)> = Vec::new();
        for entry_res in read_dir {
            match entry_res {
                Ok(entry) => {
                    let path = entry.path();
                    if !path.is_dir() {
                        continue;
                    }
                    let dir_name = entry.file_name().to_string_lossy().into_owned();
                    if dir_name.starts_with('.') {
                        continue;
                    }
                    subdirs.push((dir_name, path));
                }
                Err(err) => {
                    results.push(Err((
                        root.to_path_buf(),
                        ExtensionError::Io {
                            path: root.to_path_buf(),
                            message: err.to_string(),
                        },
                    )));
                }
            }
        }

        subdirs.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));

        for (_name, subdir) in subdirs {
            match load_extension_bundle(&subdir) {
                Ok(bundle) => results.push(Ok(bundle)),
                Err(err) => results.push(Err((subdir, err))),
            }
        }
    }

    results
}

fn validate_extension_id(id: &str) -> Result<(), ExtensionError> {
    if id.contains("..")
        || id.contains('/')
        || id.contains('\\')
        || !id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.')
    {
        return Err(ExtensionError::InvalidFieldValue {
            field: "id".to_string(),
            value: id.to_string(),
            reason: "must contain only ASCII alphanumerics, '-', '_', or '.' without '..'"
                .to_string(),
        });
    }
    Ok(())
}

fn resolve_safe_bundle_path(
    bundle_dir: &Path,
    canonical_bundle: Option<&Path>,
    field: &str,
    declared_rel: &str,
) -> Result<PathBuf, ExtensionError> {
    let trimmed = declared_rel.trim();
    if trimmed.is_empty() {
        return Err(ExtensionError::InvalidFieldValue {
            field: field.to_string(),
            value: declared_rel.to_string(),
            reason: "asset path must not be empty".to_string(),
        });
    }

    // Reject Windows-style drive letters or leading separators regardless of host OS.
    if trimmed.starts_with('/') || trimmed.starts_with('\\') {
        return Err(ExtensionError::PathTraversal {
            field: field.to_string(),
            declared_path: declared_rel.to_string(),
        });
    }
    let bytes = trimmed.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        return Err(ExtensionError::PathTraversal {
            field: field.to_string(),
            declared_path: declared_rel.to_string(),
        });
    }

    let normalized_for_split = trimmed.replace('\\', "/");
    if normalized_for_split.split('/').any(|seg| seg == "..") {
        return Err(ExtensionError::PathTraversal {
            field: field.to_string(),
            declared_path: declared_rel.to_string(),
        });
    }

    let rel_path = Path::new(trimmed);
    for comp in rel_path.components() {
        match comp {
            Component::Normal(_) | Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(ExtensionError::PathTraversal {
                    field: field.to_string(),
                    declared_path: declared_rel.to_string(),
                });
            }
        }
    }

    let joined = bundle_dir.join(rel_path);
    if let (Some(base_canon), Ok(target_canon)) = (canonical_bundle, joined.canonicalize()) {
        if !target_canon.starts_with(base_canon) {
            return Err(ExtensionError::PathTraversal {
                field: field.to_string(),
                declared_path: declared_rel.to_string(),
            });
        }
    }

    Ok(joined)
}

fn set_layer_field(
    slot: &mut Option<String>,
    field: &str,
    value: &TomlValue,
    line: usize,
) -> Result<(), ExtensionError> {
    if slot.is_some() {
        return Err(ExtensionError::TomlParse {
            line,
            message: format!("duplicate layer declaration '{}'", field),
        });
    }
    *slot = Some(expect_non_empty_string(field, value)?);
    Ok(())
}

fn expect_string(field: &str, value: &TomlValue) -> Result<String, ExtensionError> {
    value
        .as_str()
        .map(ToString::to_string)
        .ok_or_else(|| ExtensionError::InvalidFieldValue {
            field: field.to_string(),
            value: value.type_name().to_string(),
            reason: "expected a string".to_string(),
        })
}

fn expect_non_empty_string(field: &str, value: &TomlValue) -> Result<String, ExtensionError> {
    let s = expect_string(field, value)?;
    if s.trim().is_empty() {
        return Err(ExtensionError::InvalidFieldValue {
            field: field.to_string(),
            value: s,
            reason: "must not be empty".to_string(),
        });
    }
    Ok(s)
}

fn expect_bool(field: &str, value: &TomlValue) -> Result<bool, ExtensionError> {
    value.as_bool().ok_or_else(|| ExtensionError::InvalidFieldValue {
        field: field.to_string(),
        value: value.type_name().to_string(),
        reason: "expected a boolean (true/false)".to_string(),
    })
}

fn expect_integer(field: &str, value: &TomlValue) -> Result<i64, ExtensionError> {
    value.as_i64().ok_or_else(|| ExtensionError::InvalidFieldValue {
        field: field.to_string(),
        value: value.type_name().to_string(),
        reason: "expected an integer".to_string(),
    })
}

fn expect_string_array(field: &str, value: &TomlValue) -> Result<Vec<String>, ExtensionError> {
    value
        .as_string_array()
        .map(|s| s.to_vec())
        .ok_or_else(|| ExtensionError::InvalidFieldValue {
            field: field.to_string(),
            value: value.type_name().to_string(),
            reason: "expected an array of strings".to_string(),
        })
}

// ---------------------------------------------------------------------------
// Zero-dependency TOML subset parser
// ---------------------------------------------------------------------------

fn parse_toml_entries(src: &str) -> Result<Vec<ParsedEntry>, ExtensionError> {
    let cleaned = src.strip_prefix('\u{FEFF}').unwrap_or(src);
    let lines: Vec<&str> = cleaned.lines().collect();

    let mut entries = Vec::new();
    let mut seen_keys: BTreeSet<(String, String)> = BTreeSet::new();
    let mut current_section = String::new();
    let mut idx = 0usize;

    while idx < lines.len() {
        let line_no = idx + 1;
        let line_no_comment = strip_inline_comment(lines[idx]);
        let trimmed = line_no_comment.trim();

        if trimmed.is_empty() {
            idx += 1;
            continue;
        }

        if trimmed.starts_with('[') {
            if trimmed.starts_with("[[") || !trimmed.ends_with(']') {
                return Err(ExtensionError::TomlParse {
                    line: line_no,
                    message: format!("malformed section header '{}'", trimmed),
                });
            }
            let sec_name = trimmed[1..trimmed.len() - 1].trim();
            if sec_name.is_empty()
                || !sec_name
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == '.')
            {
                return Err(ExtensionError::TomlParse {
                    line: line_no,
                    message: format!("invalid section name '{}'", sec_name),
                });
            }
            current_section = sec_name.to_string();
            idx += 1;
            continue;
        }

        let Some(eq_pos) = find_unquoted_equals(lines[idx]) else {
            return Err(ExtensionError::TomlParse {
                line: line_no,
                message: format!("expected 'key = value' assignment, got '{}'", trimmed),
            });
        };

        let raw_key = lines[idx][..eq_pos].trim();
        let key = if raw_key.starts_with('"') && raw_key.ends_with('"') && raw_key.len() >= 2 {
            let (parsed, rest) = parse_double_quoted_string(raw_key, line_no)?;
            if !rest.trim().is_empty() || parsed.is_empty() {
                return Err(ExtensionError::TomlParse {
                    line: line_no,
                    message: format!("invalid key name '{}'", raw_key),
                });
            }
            parsed
        } else if raw_key.starts_with('\'') && raw_key.ends_with('\'') && raw_key.len() >= 2 {
            let (parsed, rest) = parse_single_quoted_string(raw_key, line_no)?;
            if !rest.trim().is_empty() || parsed.is_empty() {
                return Err(ExtensionError::TomlParse {
                    line: line_no,
                    message: format!("invalid key name '{}'", raw_key),
                });
            }
            parsed
        } else {
            if raw_key.is_empty()
                || !raw_key
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
            {
                return Err(ExtensionError::TomlParse {
                    line: line_no,
                    message: format!("invalid key name '{}'", raw_key),
                });
            }
            raw_key.to_string()
        };

        if !seen_keys.insert((current_section.clone(), key.clone())) {
            return Err(ExtensionError::TomlParse {
                line: line_no,
                message: format!("duplicate key '{}' in section [{}]", key, current_section),
            });
        }

        let after_eq = strip_inline_comment(&lines[idx][eq_pos + 1..]).trim();
        let value = if after_eq.starts_with('[') && !array_is_balanced(after_eq) {
            let mut combined = String::from(after_eq);
            let start_line = line_no;
            let mut closed = false;
            while idx + 1 < lines.len() {
                idx += 1;
                let next_part = strip_inline_comment(lines[idx]).trim();
                if next_part.is_empty() {
                    continue;
                }
                combined.push(' ');
                combined.push_str(next_part);
                if array_is_balanced(&combined) {
                    closed = true;
                    break;
                }
            }
            if !closed {
                return Err(ExtensionError::TomlParse {
                    line: start_line,
                    message: "unterminated array literal".to_string(),
                });
            }
            parse_toml_value(&combined, start_line)?
        } else {
            parse_toml_value(after_eq, line_no)?
        };

        entries.push(ParsedEntry {
            section: current_section.clone(),
            key,
            value,
            line: line_no,
        });

        idx += 1;
    }

    Ok(entries)
}

fn find_unquoted_equals(line: &str) -> Option<usize> {
    let mut in_double = false;
    let mut in_single = false;
    let mut escaped = false;
    for (i, ch) in line.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        if in_double {
            if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_double = false;
            }
        } else if in_single {
            if ch == '\'' {
                in_single = false;
            }
        } else {
            match ch {
                '#' => return None,
                '"' => in_double = true,
                '\'' => in_single = true,
                '=' => return Some(i),
                _ => {}
            }
        }
    }
    None
}

fn strip_inline_comment(s: &str) -> &str {
    let mut in_double = false;
    let mut in_single = false;
    let mut escaped = false;
    for (i, ch) in s.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        if in_double {
            if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_double = false;
            }
        } else if in_single {
            if ch == '\'' {
                in_single = false;
            }
        } else {
            match ch {
                '"' => in_double = true,
                '\'' => in_single = true,
                '#' => return &s[..i],
                _ => {}
            }
        }
    }
    s
}

fn array_is_balanced(s: &str) -> bool {
    let mut depth = 0i32;
    let mut in_double = false;
    let mut in_single = false;
    let mut escaped = false;
    for ch in s.chars() {
        if escaped {
            escaped = false;
            continue;
        }
        if in_double {
            if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_double = false;
            }
        } else if in_single {
            if ch == '\'' {
                in_single = false;
            }
        } else {
            match ch {
                '"' => in_double = true,
                '\'' => in_single = true,
                '[' => depth += 1,
                ']' => depth -= 1,
                _ => {}
            }
        }
    }
    depth == 0
}

fn parse_toml_value(raw: &str, line: usize) -> Result<TomlValue, ExtensionError> {
    let s = raw.trim();
    if s.is_empty() {
        return Err(ExtensionError::TomlParse {
            line,
            message: "missing value after '='".to_string(),
        });
    }

    if s.starts_with('"') {
        let (parsed, rest) = parse_double_quoted_string(s, line)?;
        if !rest.trim().is_empty() {
            return Err(ExtensionError::TomlParse {
                line,
                message: format!("unexpected trailing characters '{}' after string", rest.trim()),
            });
        }
        return Ok(TomlValue::String(parsed));
    }

    if s.starts_with('\'') {
        let (parsed, rest) = parse_single_quoted_string(s, line)?;
        if !rest.trim().is_empty() {
            return Err(ExtensionError::TomlParse {
                line,
                message: format!("unexpected trailing characters '{}' after string", rest.trim()),
            });
        }
        return Ok(TomlValue::String(parsed));
    }

    if s.starts_with('[') {
        let arr = parse_string_array(s, line)?;
        return Ok(TomlValue::Array(arr));
    }

    if s == "true" {
        return Ok(TomlValue::Boolean(true));
    }
    if s == "false" {
        return Ok(TomlValue::Boolean(false));
    }

    if let Some(int_val) = parse_toml_integer(s) {
        return Ok(TomlValue::Integer(int_val));
    }

    Err(ExtensionError::TomlParse {
        line,
        message: format!("invalid or unsupported TOML value '{}'", s),
    })
}

fn parse_double_quoted_string(s: &str, line: usize) -> Result<(String, &str), ExtensionError> {
    let mut chars = s.char_indices();
    match chars.next() {
        Some((_, '"')) => {}
        _ => {
            return Err(ExtensionError::TomlParse {
                line,
                message: "expected opening '\"'".to_string(),
            })
        }
    }

    let mut out = String::new();
    while let Some((idx, ch)) = chars.next() {
        match ch {
            '"' => return Ok((out, &s[idx + 1..])),
            '\\' => {
                let Some((_, esc)) = chars.next() else {
                    return Err(ExtensionError::TomlParse {
                        line,
                        message: "unterminated escape sequence in string".to_string(),
                    });
                };
                match esc {
                    '"' => out.push('"'),
                    '\\' => out.push('\\'),
                    'n' => out.push('\n'),
                    'r' => out.push('\r'),
                    't' => out.push('\t'),
                    'b' => out.push('\u{0008}'),
                    'f' => out.push('\u{000C}'),
                    'u' => {
                        let mut hex = String::with_capacity(4);
                        for _ in 0..4 {
                            let Some((_, h)) = chars.next() else {
                                return Err(ExtensionError::TomlParse {
                                    line,
                                    message: "incomplete \\uXXXX unicode escape".to_string(),
                                });
                            };
                            hex.push(h);
                        }
                        let code =
                            u32::from_str_radix(&hex, 16).map_err(|_| ExtensionError::TomlParse {
                                line,
                                message: format!("invalid hex in \\u{} escape", hex),
                            })?;
                        let decoded =
                            char::from_u32(code).ok_or_else(|| ExtensionError::TomlParse {
                                line,
                                message: format!("invalid unicode scalar U+{:04X}", code),
                            })?;
                        out.push(decoded);
                    }
                    other => {
                        return Err(ExtensionError::TomlParse {
                            line,
                            message: format!("unsupported escape sequence '\\{}'", other),
                        });
                    }
                }
            }
            other => out.push(other),
        }
    }

    Err(ExtensionError::TomlParse {
        line,
        message: "unterminated double-quoted string".to_string(),
    })
}

fn parse_single_quoted_string(s: &str, line: usize) -> Result<(String, &str), ExtensionError> {
    let rest_after_open = s.strip_prefix('\'').ok_or_else(|| ExtensionError::TomlParse {
        line,
        message: "expected opening '''".to_string(),
    })?;
    if let Some(end_idx) = rest_after_open.find('\'') {
        let content = &rest_after_open[..end_idx];
        let trailing = &rest_after_open[end_idx + 1..];
        Ok((content.to_string(), trailing))
    } else {
        Err(ExtensionError::TomlParse {
            line,
            message: "unterminated single-quoted string".to_string(),
        })
    }
}

fn parse_string_array(s: &str, line: usize) -> Result<Vec<String>, ExtensionError> {
    if !s.starts_with('[') || !s.ends_with(']') {
        return Err(ExtensionError::TomlParse {
            line,
            message: "unterminated array literal".to_string(),
        });
    }

    let mut inner = s[1..s.len() - 1].trim();
    let mut items = Vec::new();

    while !inner.is_empty() {
        let (item, rest) = if inner.starts_with('"') {
            parse_double_quoted_string(inner, line)?
        } else if inner.starts_with('\'') {
            parse_single_quoted_string(inner, line)?
        } else {
            return Err(ExtensionError::TomlParse {
                line,
                message: format!("expected quoted string inside array near '{}'", inner),
            });
        };
        items.push(item);

        let after_item = rest.trim_start();
        if after_item.is_empty() {
            break;
        }
        if let Some(after_comma) = after_item.strip_prefix(',') {
            inner = after_comma.trim_start();
        } else {
            return Err(ExtensionError::TomlParse {
                line,
                message: format!("expected ',' between array elements near '{}'", after_item),
            });
        }
    }

    Ok(items)
}

fn parse_toml_integer(s: &str) -> Option<i64> {
    if s.is_empty() || s.starts_with('_') || s.ends_with('_') || s.contains("__") {
        return None;
    }
    let cleaned = s.replace('_', "");
    cleaned.parse::<i64>().ok()
}

// ---------------------------------------------------------------------------
// Runtime Extension Compilation, FSM Execution & Side-Table Host Registry
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExtensionModeInfo {
    pub id: String,
    pub name: String,
    pub version: String,
    pub language_code: String,
    pub archetype: FsmArchetype,
    pub indicator: String,
    pub display_name: String,
    pub capslock_switch: Option<String>,
    pub bundle_dir: PathBuf,
}

#[derive(Debug, Clone, Default)]
pub struct ExtensionKeymap {
    pub keys: HashMap<char, char>,
    pub sequences: Vec<(String, String)>,
    pub tones: HashMap<char, String>,
    pub table: HashMap<String, Vec<String>>,
}

#[derive(Debug, Clone, Default)]
pub struct ExtensionLexicon {
    pub shape_exact: HashMap<String, Vec<(String, f64)>>,
    pub word_entries: Vec<(String, String, f64)>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ExtensionPatternEntry {
    pub from: String,
    pub to: String,
    pub score: f64,
}

#[derive(Debug, Clone)]
pub struct CompiledExtension {
    pub bundle: LoadedExtensionBundle,
    pub mode_info: ExtensionModeInfo,
    pub keymap: ExtensionKeymap,
    pub lexicon: ExtensionLexicon,
    pub patterns: Vec<ExtensionPatternEntry>,
}

#[derive(Debug, Clone, Default)]
struct ExtensionRuntimeSession {
    raw_buffer: String,
    composed: String,
    candidates: Vec<String>,
    candidate_idx: usize,
    popup_active: bool,
}

impl ExtensionRuntimeSession {
    fn clear(&mut self) {
        self.raw_buffer.clear();
        self.composed.clear();
        self.candidates.clear();
        self.candidate_idx = 0;
        self.popup_active = false;
    }

    fn build_response(&self, _mode_id: &str, action: &str, committed: &str) -> EngineResponse {
        let mode_str = if self.popup_active && !self.candidates.is_empty() {
            "candidates".to_string()
        } else {
            "normal".to_string()
        };
        let active_candidate = if !self.candidates.is_empty() {
            self.candidates
                .get(self.candidate_idx)
                .cloned()
                .unwrap_or_else(|| self.composed.clone())
        } else {
            self.composed.clone()
        };
        EngineResponse {
            action: action.to_string(),
            mode: mode_str,
            preedit: self.composed.clone(),
            composed: self.composed.clone(),
            candidates: self.candidates.clone(),
            active_candidate,
            candidate_idx: self.candidate_idx,
            cursor_pos: self.composed.chars().count(),
            q_press_count: 0,
            committed_chunk: committed.to_string(),
        }
    }
}

#[derive(Debug, Default)]
struct ExtensionHostState {
    mounted: HashMap<String, Arc<CompiledExtension>>,
    mount_order: Vec<String>,
    sessions: HashMap<String, ExtensionRuntimeSession>,
    initialized_data_dir: Option<PathBuf>,
}

static COMPILED_DIR_CACHE: OnceLock<RwLock<HashMap<PathBuf, Vec<Arc<CompiledExtension>>>>> =
    OnceLock::new();
static ENGINE_RUNTIMES: OnceLock<RwLock<HashMap<usize, ExtensionHostState>>> = OnceLock::new();

fn compiled_dir_cache() -> &'static RwLock<HashMap<PathBuf, Vec<Arc<CompiledExtension>>>> {
    COMPILED_DIR_CACHE.get_or_init(|| RwLock::new(HashMap::new()))
}

fn engine_runtimes() -> &'static RwLock<HashMap<usize, ExtensionHostState>> {
    ENGINE_RUNTIMES.get_or_init(|| RwLock::new(HashMap::new()))
}

fn normalize_ext_mode_id(mode_id: &str) -> String {
    mode_id.trim().to_ascii_lowercase()
}

pub fn compile_extension_bundle(
    bundle: &LoadedExtensionBundle,
) -> Result<CompiledExtension, ExtensionError> {
    let manifest = &bundle.manifest;
    let id = normalize_ext_mode_id(&manifest.id);
    let indicator = manifest
        .ui
        .indicator
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
        .unwrap_or_else(|| {
            manifest
                .id
                .chars()
                .take(2)
                .collect::<String>()
                .to_ascii_uppercase()
        });
    let display_name = manifest
        .ui
        .display_name
        .clone()
        .unwrap_or_else(|| manifest.name.clone());

    let mode_info = ExtensionModeInfo {
        id,
        name: manifest.name.clone(),
        version: manifest.version.clone(),
        language_code: manifest.language_code.clone(),
        archetype: manifest.archetype,
        indicator,
        display_name,
        capslock_switch: manifest.ui.capslock_switch.clone(),
        bundle_dir: bundle.bundle_dir.clone(),
    };

    let keymap = compile_keymap(bundle.assets.keymap.as_deref())?;
    let lexicon = compile_lexicon(bundle.assets.lexicon.as_deref(), manifest.archetype)?;
    let patterns = compile_patterns(bundle.assets.patterns.as_deref())?;

    Ok(CompiledExtension {
        bundle: bundle.clone(),
        mode_info,
        keymap,
        lexicon,
        patterns,
    })
}

fn compile_keymap(path: Option<&Path>) -> Result<ExtensionKeymap, ExtensionError> {
    let mut km = ExtensionKeymap::default();
    let Some(path) = path else {
        return Ok(km);
    };

    let raw = fs::read_to_string(path).map_err(|e| ExtensionError::Io {
        path: path.to_path_buf(),
        message: e.to_string(),
    })?;
    let entries = parse_toml_entries(&raw)?;

    for entry in entries {
        let sec = entry.section.as_str();
        match sec {
            "keys" | "mappings" => {
                if let Some(val) = entry.value.as_str() {
                    if entry.key.chars().count() == 1 && val.chars().count() == 1 {
                        if let (Some(k), Some(v)) = (entry.key.chars().next(), val.chars().next()) {
                            km.keys.insert(k, v);
                        }
                    }
                }
            }
            "sequences" | "rules" => {
                if let Some(val) = entry.value.as_str() {
                    if !entry.key.is_empty() {
                        km.sequences.push((entry.key.to_ascii_lowercase(), val.to_string()));
                    }
                }
            }
            "tones" => {
                if let Some(val) = entry.value.as_str() {
                    if entry.key.chars().count() == 1 {
                        if let Some(k) = entry.key.chars().next() {
                            km.tones
                                .insert(k.to_ascii_lowercase(), val.trim().to_ascii_lowercase());
                        }
                    }
                }
            }
            "table" => {
                let code = entry.key.to_ascii_lowercase();
                if let Some(arr) = entry.value.as_string_array() {
                    let list = km.table.entry(code).or_default();
                    for item in arr {
                        if !item.is_empty() && !list.contains(item) {
                            list.push(item.clone());
                        }
                    }
                } else if let Some(s) = entry.value.as_str() {
                    if !s.is_empty() {
                        let list = km.table.entry(code).or_default();
                        if !list.iter().any(|x| x == s) {
                            list.push(s.to_string());
                        }
                    }
                }
            }
            _ => {}
        }
    }

    km.sequences.sort_by(|a, b| {
        b.0.chars()
            .count()
            .cmp(&a.0.chars().count())
            .then_with(|| a.0.cmp(&b.0))
    });

    Ok(km)
}

fn compile_lexicon(
    path: Option<&Path>,
    archetype: FsmArchetype,
) -> Result<ExtensionLexicon, ExtensionError> {
    let mut lex = ExtensionLexicon::default();
    let Some(path) = path else {
        return Ok(lex);
    };

    let raw = fs::read_to_string(path).map_err(|e| ExtensionError::Io {
        path: path.to_path_buf(),
        message: e.to_string(),
    })?;
    let cleaned = raw.strip_prefix('\u{FEFF}').unwrap_or(&raw);

    let mut shape_dedup: HashMap<String, HashMap<String, f64>> = HashMap::new();
    let mut word_dedup: HashMap<String, f64> = HashMap::new();

    for line in cleaned.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with("//") {
            continue;
        }
        let cols: Vec<&str> = trimmed.split('\t').collect();
        if archetype == FsmArchetype::CodeTableShape {
            if cols.len() < 2 {
                continue;
            }
            let code = cols[0].trim().to_ascii_lowercase();
            let surface = cols[1].trim();
            if code.is_empty()
                || surface.is_empty()
                || (code == "code" && surface.eq_ignore_ascii_case("char"))
            {
                continue;
            }
            let weight = if cols.len() >= 3 {
                match cols[2].trim().parse::<f64>() {
                    Ok(w) if w.is_finite() => w,
                    _ => continue,
                }
            } else {
                1.0
            };
            let entry = shape_dedup.entry(code).or_default();
            entry
                .entry(surface.to_string())
                .and_modify(|prev| {
                    if weight > *prev {
                        *prev = weight;
                    }
                })
                .or_insert(weight);
        } else {
            let surface = cols[0].trim();
            if surface.is_empty() {
                continue;
            }
            if (surface.eq_ignore_ascii_case("word") || surface.eq_ignore_ascii_case("surface"))
                && cols
                    .get(1)
                    .map(|c| {
                        let t = c.trim();
                        t.eq_ignore_ascii_case("freq") || t.eq_ignore_ascii_case("frequency")
                    })
                    .unwrap_or(false)
            {
                continue;
            }
            let weight = if cols.len() >= 3 {
                cols[2]
                    .trim()
                    .parse::<f64>()
                    .ok()
                    .filter(|w| w.is_finite())
                    .or_else(|| {
                        cols[1]
                            .trim()
                            .parse::<f64>()
                            .ok()
                            .filter(|w| w.is_finite())
                    })
                    .unwrap_or(1.0)
            } else if cols.len() == 2 {
                cols[1]
                    .trim()
                    .parse::<f64>()
                    .ok()
                    .filter(|w| w.is_finite())
                    .unwrap_or(1.0)
            } else {
                1.0
            };
            word_dedup
                .entry(surface.to_string())
                .and_modify(|prev| {
                    if weight > *prev {
                        *prev = weight;
                    }
                })
                .or_insert(weight);
        }
    }

    for (code, surfaces) in shape_dedup {
        let mut items: Vec<(String, f64)> = surfaces.into_iter().collect();
        items.sort_by(|a, b| {
            b.1.partial_cmp(&a.1)
                .unwrap_or(Ordering::Equal)
                .then_with(|| a.0.cmp(&b.0))
        });
        lex.shape_exact.insert(code, items);
    }

    lex.word_entries = word_dedup
        .into_iter()
        .map(|(surface, weight)| {
            let folded = ascii_fold_lower(&surface);
            (surface, folded, weight)
        })
        .collect();
    lex.word_entries.sort_by(|a, b| {
        b.2.partial_cmp(&a.2)
            .unwrap_or(Ordering::Equal)
            .then_with(|| a.0.cmp(&b.0))
    });

    Ok(lex)
}

fn compile_patterns(path: Option<&Path>) -> Result<Vec<ExtensionPatternEntry>, ExtensionError> {
    let mut patterns = Vec::new();
    let Some(path) = path else {
        return Ok(patterns);
    };

    let raw = fs::read_to_string(path).map_err(|e| ExtensionError::Io {
        path: path.to_path_buf(),
        message: e.to_string(),
    })?;
    let cleaned = raw.strip_prefix('\u{FEFF}').unwrap_or(&raw);

    for line in cleaned.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with("//") {
            continue;
        }
        if let Ok(entry) = serde_json::from_str::<ExtensionPatternEntry>(trimmed) {
            if entry.score.is_finite()
                && entry.score.abs() <= 35.0
                && !entry.from.trim().is_empty()
                && !entry.to.trim().is_empty()
            {
                patterns.push(entry);
            }
        }
    }

    Ok(patterns)
}

// ---------------------------------------------------------------------------
// Vietnamese Telex & Generic Diacritic / Identifier Helpers
// ---------------------------------------------------------------------------

const VIETNAMESE_TONE_TABLE: [(char, [char; 5]); 24] = [
    ('a', ['á', 'à', 'ả', 'ã', 'ạ']),
    ('A', ['Á', 'À', 'Ả', 'Ã', 'Ạ']),
    ('ă', ['ắ', 'ằ', 'ẳ', 'ẵ', 'ặ']),
    ('Ă', ['Ắ', 'Ằ', 'Ẳ', 'Ẵ', 'Ặ']),
    ('â', ['ấ', 'ầ', 'ẩ', 'ẫ', 'ậ']),
    ('Â', ['Ấ', 'Ầ', 'Ẩ', 'Ẫ', 'Ậ']),
    ('e', ['é', 'è', 'ẻ', 'ẽ', 'ẹ']),
    ('E', ['É', 'È', 'Ẻ', 'Ẽ', 'Ẹ']),
    ('ê', ['ế', 'ề', 'ể', 'ễ', 'ệ']),
    ('Ê', ['Ế', 'Ề', 'Ể', 'Ễ', 'Ệ']),
    ('i', ['í', 'ì', 'ỉ', 'ĩ', 'ị']),
    ('I', ['Í', 'Ì', 'Ỉ', 'Ĩ', 'Ị']),
    ('o', ['ó', 'ò', 'ỏ', 'õ', 'ọ']),
    ('O', ['Ó', 'Ò', 'Ỏ', 'Õ', 'Ọ']),
    ('ô', ['ố', 'ồ', 'ổ', 'ỗ', 'ộ']),
    ('Ô', ['Ố', 'Ồ', 'Ổ', 'Ỗ', 'Ộ']),
    ('ơ', ['ớ', 'ờ', 'ở', 'ỡ', 'ợ']),
    ('Ơ', ['Ớ', 'Ờ', 'Ở', 'Ỡ', 'Ợ']),
    ('u', ['ú', 'ù', 'ủ', 'ũ', 'ụ']),
    ('U', ['Ú', 'Ù', 'Ủ', 'Ũ', 'Ụ']),
    ('ư', ['ứ', 'ừ', 'ử', 'ữ', 'ự']),
    ('Ư', ['Ứ', 'Ừ', 'Ử', 'Ữ', 'Ự']),
    ('y', ['ý', 'ỳ', 'ỷ', 'ỹ', 'ỵ']),
    ('Y', ['Ý', 'Ỳ', 'Ỷ', 'Ỹ', 'Ỵ']),
];

fn decompose_vietnamese_vowel(ch: char) -> Option<(char, Option<usize>)> {
    for &(base, forms) in &VIETNAMESE_TONE_TABLE {
        if ch == base {
            return Some((base, None));
        }
        for (idx, &form) in forms.iter().enumerate() {
            if ch == form {
                return Some((base, Some(idx)));
            }
        }
    }
    None
}

fn is_modified_vietnamese_base(base: char) -> bool {
    matches!(
        base,
        'ă' | 'Ă' | 'â' | 'Â' | 'ê' | 'Ê' | 'ô' | 'Ô' | 'ơ' | 'Ơ' | 'ư' | 'Ư'
    )
}

fn parse_tone_index(tone_name: &str) -> Option<Option<usize>> {
    match tone_name.trim().to_ascii_lowercase().as_str() {
        "acute" | "sac" | "1" => Some(Some(0)),
        "grave" | "huyen" | "2" => Some(Some(1)),
        "hook" | "hoi" | "3" => Some(Some(2)),
        "tilde" | "nga" | "4" => Some(Some(3)),
        "dot" | "nang" | "5" => Some(Some(4)),
        "clear" | "flat" | "level" | "none" | "remove" | "0" => Some(None),
        _ => None,
    }
}

pub fn apply_tone_to_composed(composed: &str, tone_name: &str) -> Option<String> {
    let target_tone = parse_tone_index(tone_name)?;
    let word_start = composed
        .rfind(char::is_whitespace)
        .map(|i| i + composed[i..].chars().next().map(char::len_utf8).unwrap_or(1))
        .unwrap_or(0);
    let word = &composed[word_start..];
    if word.is_empty() {
        return None;
    }

    let chars: Vec<(usize, char)> = word.char_indices().collect();
    let mut start_idx = 0usize;

    // Handle Vietnamese `qu-` and `gi-` initial clusters when followed by another vowel.
    if chars.len() >= 3
        && chars[0].1.eq_ignore_ascii_case(&'q')
        && chars[1].1.eq_ignore_ascii_case(&'u')
        && decompose_vietnamese_vowel(chars[2].1).is_some()
    {
        start_idx = 2;
    } else if chars.len() >= 3
        && chars[0].1.eq_ignore_ascii_case(&'g')
        && chars[1].1.eq_ignore_ascii_case(&'i')
        && decompose_vietnamese_vowel(chars[2].1).is_some()
    {
        start_idx = 2;
    }

    let mut vowels: Vec<(usize, char, char, Option<usize>)> = Vec::new();
    let mut first_vowel_pos: Option<usize> = None;
    let mut last_vowel_pos: Option<usize> = None;

    for (idx, &(byte_pos, ch)) in chars.iter().enumerate().skip(start_idx) {
        if let Some((base, existing_tone)) = decompose_vietnamese_vowel(ch) {
            if first_vowel_pos.is_none() {
                first_vowel_pos = Some(idx);
            }
            last_vowel_pos = Some(idx);
            vowels.push((byte_pos, ch, base, existing_tone));
        } else if first_vowel_pos.is_some() {
            break;
        }
    }

    if vowels.is_empty() {
        return None;
    }

    let has_coda = last_vowel_pos
        .map(|last_idx| last_idx + 1 < chars.len())
        .unwrap_or(false);

    let chosen_v_idx = if vowels.len() == 1 {
        0
    } else if let Some(mod_idx) = vowels
        .iter()
        .rposition(|v| is_modified_vietnamese_base(v.2))
    {
        mod_idx
    } else if vowels.len() >= 3 {
        1
    } else {
        // Two plain vowels (e.g., ia, ua, oa, oe, uy, ai, ao, au, ay, oi, ui...)
        let b0 = vowels[0].2.to_ascii_lowercase();
        let b1 = vowels[1].2.to_ascii_lowercase();
        if (b0 == 'u' && b1 == 'y') || (has_coda && matches!((b0, b1), ('i', 'a') | ('u', 'a') | ('o', 'a') | ('o', 'e'))) {
            1
        } else {
            0
        }
    };

    let (rel_byte_pos, orig_ch, base, existing_tone) = vowels[chosen_v_idx];
    if existing_tone == target_tone {
        return Some(composed.to_string());
    }

    let replacement = match target_tone {
        Some(t_idx) => VIETNAMESE_TONE_TABLE
            .iter()
            .find(|&&(b, _)| b == base)
            .map(|&(_, forms)| forms[t_idx])?,
        None => base,
    };

    let abs_start = word_start + rel_byte_pos;
    let abs_end = abs_start + orig_ch.len_utf8();
    let mut out = String::with_capacity(composed.len() + 2);
    out.push_str(&composed[..abs_start]);
    out.push(replacement);
    out.push_str(&composed[abs_end..]);
    Some(out)
}

fn apply_sequence_rules(composed: &mut String, sequences: &[(String, String)]) -> bool {
    if composed.is_empty() || sequences.is_empty() {
        return false;
    }
    let chars: Vec<(usize, char)> = composed.char_indices().collect();
    for (trigger, target) in sequences {
        let trig_len = trigger.chars().count();
        if trig_len == 0 || chars.len() < trig_len {
            continue;
        }
        let start_byte = chars[chars.len() - trig_len].0;
        let tail = &composed[start_byte..];
        if tail.to_lowercase() == *trigger {
            let first_upper = tail
                .chars()
                .next()
                .map(|c| c.is_uppercase())
                .unwrap_or(false);
            let replacement = if first_upper {
                let mut t_chars = target.chars();
                if let Some(first) = t_chars.next() {
                    let mut s: String = first.to_uppercase().collect();
                    s.extend(t_chars);
                    s
                } else {
                    target.clone()
                }
            } else {
                target.clone()
            };
            if tail != replacement {
                composed.replace_range(start_byte.., &replacement);
                return true;
            }
        }
    }
    false
}

pub fn is_identifier_like(tok: &str, passthrough_enabled: bool) -> bool {
    if !passthrough_enabled || tok.is_empty() {
        return false;
    }
    if tok.contains('_')
        || tok.contains('/')
        || tok.contains('\\')
        || tok.contains(':')
        || tok.contains('@')
    {
        return true;
    }
    if tok.char_indices().any(|(i, c)| {
        c == '.'
            && i > 0
            && tok[..i]
                .chars()
                .last()
                .map(|p| p.is_ascii_alphanumeric())
                .unwrap_or(false)
            && tok[i + 1..]
                .chars()
                .next()
                .map(|n| n.is_ascii_alphanumeric())
                .unwrap_or(false)
    }) {
        return true;
    }
    tok.chars().skip(1).any(|c| c.is_ascii_uppercase())
}

pub fn ascii_fold_lower(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '\u{0300}'..='\u{036F}' => {}
            'a' | 'A' | 'á' | 'Á' | 'à' | 'À' | 'ả' | 'Ả' | 'ã' | 'Ã' | 'ạ' | 'Ạ' | 'ă'
            | 'Ă' | 'ắ' | 'Ắ' | 'ằ' | 'Ằ' | 'ẳ' | 'Ẳ' | 'ẵ' | 'Ẵ' | 'ặ' | 'Ặ' | 'â' | 'Â'
            | 'ấ' | 'Ấ' | 'ầ' | 'Ầ' | 'ẩ' | 'Ẩ' | 'ẫ' | 'Ẫ' | 'ậ' | 'Ậ' | 'ä' | 'Ä' | 'å'
            | 'Å' | 'ā' | 'Ā' | 'ą' | 'Ą' => out.push('a'),
            'e' | 'E' | 'é' | 'É' | 'è' | 'È' | 'ẻ' | 'Ẻ' | 'ẽ' | 'Ẽ' | 'ẹ' | 'Ẹ' | 'ê'
            | 'Ê' | 'ế' | 'Ế' | 'ề' | 'Ề' | 'ể' | 'Ể' | 'ễ' | 'Ễ' | 'ệ' | 'Ệ' | 'ë' | 'Ë'
            | 'ē' | 'Ē' | 'ė' | 'Ė' | 'ę' | 'Ę' => out.push('e'),
            'i' | 'I' | 'í' | 'Í' | 'ì' | 'Ì' | 'ỉ' | 'Ỉ' | 'ĩ' | 'Ĩ' | 'ị' | 'Ị' | 'î'
            | 'Î' | 'ï' | 'Ï' | 'ī' | 'Ī' | 'į' | 'Į' => out.push('i'),
            'o' | 'O' | 'ó' | 'Ó' | 'ò' | 'Ò' | 'ỏ' | 'Ỏ' | 'õ' | 'Õ' | 'ọ' | 'Ọ' | 'ô'
            | 'Ô' | 'ố' | 'Ố' | 'ồ' | 'Ồ' | 'ổ' | 'Ổ' | 'ỗ' | 'Ỗ' | 'ộ' | 'Ộ' | 'ơ' | 'Ơ'
            | 'ớ' | 'Ớ' | 'ờ' | 'Ờ' | 'ở' | 'Ở' | 'ỡ' | 'Ỡ' | 'ợ' | 'Ợ' | 'ö' | 'Ö' | 'ø'
            | 'Ø' | 'ō' | 'Ō' | 'ő' | 'Ő' => out.push('o'),
            'u' | 'U' | 'ú' | 'Ú' | 'ù' | 'Ù' | 'ủ' | 'Ủ' | 'ũ' | 'Ũ' | 'ụ' | 'Ụ' | 'ư'
            | 'Ư' | 'ứ' | 'Ứ' | 'ừ' | 'Ừ' | 'ử' | 'Ử' | 'ữ' | 'Ữ' | 'ự' | 'Ự' | 'û' | 'Û'
            | 'ü' | 'Ü' | 'ū' | 'Ū' | 'ů' | 'Ů' | 'ű' | 'Ű' | 'ų' | 'Ų' => out.push('u'),
            'y' | 'Y' | 'ý' | 'Ý' | 'ỳ' | 'Ỳ' | 'ỷ' | 'Ỷ' | 'ỹ' | 'Ỹ' | 'ỵ' | 'Ỵ' | 'ÿ'
            | 'Ÿ' => out.push('y'),
            'đ' | 'Đ' | 'ð' | 'Ð' => out.push('d'),
            'ç' | 'Ç' | 'ć' | 'Ć' | 'č' | 'Č' => out.push('c'),
            'ñ' | 'Ñ' | 'ń' | 'Ń' | 'ň' | 'Ň' => out.push('n'),
            'ł' | 'Ł' => out.push('l'),
            'ś' | 'Ś' | 'š' | 'Š' | 'ş' | 'Ş' => out.push('s'),
            'ž' | 'Ž' | 'ź' | 'Ź' | 'ż' | 'Ż' => out.push('z'),
            'ř' | 'Ř' => out.push('r'),
            'ť' | 'Ť' => out.push('t'),
            'œ' | 'Œ' => out.push_str("oe"),
            'æ' | 'Æ' => out.push_str("ae"),
            'ß' => out.push_str("ss"),
            other => {
                for lc in other.to_lowercase() {
                    out.push(lc);
                }
            }
        }
    }
    out
}

pub fn lookup_prefix_candidates(ext: &CompiledExtension, token: &str) -> Vec<String> {
    let folded = ascii_fold_lower(token.trim());
    if folded.is_empty() {
        return Vec::new();
    }
    let token_lower = token.trim().to_lowercase();
    let mut cands = Vec::new();
    // Prioritize surface prefix matches first (preserving diacritics), then folded prefix matches.
    for (surface, _, _) in &ext.lexicon.word_entries {
        if surface.to_lowercase().starts_with(&token_lower) && !cands.contains(surface) {
            cands.push(surface.clone());
            if cands.len() >= 12 {
                return cands;
            }
        }
    }
    for (surface, word_folded, _) in &ext.lexicon.word_entries {
        if word_folded.starts_with(&folded) && !cands.contains(surface) {
            cands.push(surface.clone());
            if cands.len() >= 12 {
                break;
            }
        }
    }
    cands
}

pub fn lookup_pattern_rescue(ext: &CompiledExtension, token: &str) -> Vec<String> {
    let trimmed = token.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    let folded = ascii_fold_lower(trimmed);
    let mut matched_patterns: Vec<&ExtensionPatternEntry> = ext
        .patterns
        .iter()
        .filter(|p| p.from.eq_ignore_ascii_case(trimmed) || ascii_fold_lower(&p.from) == folded)
        .collect();
    matched_patterns.sort_by(|a, b| {
        b.score
            .partial_cmp(&a.score)
            .unwrap_or(Ordering::Equal)
            .then_with(|| a.to.cmp(&b.to))
    });

    let mut cands = Vec::new();
    for p in matched_patterns {
        if !cands.contains(&p.to) {
            cands.push(p.to.clone());
            if cands.len() >= 12 {
                return cands;
            }
        }
    }
    for (surface, word_folded, _) in &ext.lexicon.word_entries {
        if word_folded == &folded && !cands.contains(surface) {
            cands.push(surface.clone());
            if cands.len() >= 12 {
                return cands;
            }
        }
    }
    for pref in lookup_prefix_candidates(ext, trimmed) {
        if !cands.contains(&pref) {
            cands.push(pref);
            if cands.len() >= 12 {
                break;
            }
        }
    }
    cands
}

fn lookup_down_lexeme_candidates(ext: &CompiledExtension, token: &str) -> Vec<String> {
    let trimmed = token.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    let folded = ascii_fold_lower(trimmed);
    let mut cands = Vec::new();
    for (surface, word_folded, _) in &ext.lexicon.word_entries {
        if word_folded == &folded && surface != trimmed && !cands.contains(surface) {
            cands.push(surface.clone());
            if cands.len() >= 12 {
                return cands;
            }
        }
    }
    for pref in lookup_prefix_candidates(ext, trimmed) {
        if !cands.contains(&pref) {
            cands.push(pref);
            if cands.len() >= 12 {
                break;
            }
        }
    }
    cands
}

fn lookup_shape_exact(ext: &CompiledExtension, code: &str) -> Vec<String> {
    let key = code.to_ascii_lowercase();
    if let Some(entries) = ext.lexicon.shape_exact.get(&key) {
        if !entries.is_empty() {
            return entries.iter().map(|(s, _)| s.clone()).collect();
        }
    }
    if let Some(entries) = ext.keymap.table.get(&key) {
        return entries.clone();
    }
    Vec::new()
}

fn lookup_shape_prefix(ext: &CompiledExtension, prefix: &str) -> Vec<String> {
    let key_pref = prefix.to_ascii_lowercase();
    if key_pref.is_empty() {
        return Vec::new();
    }
    let mut collected: Vec<(String, f64, bool)> = Vec::new();
    for (code, entries) in &ext.lexicon.shape_exact {
        if code.starts_with(&key_pref) {
            let is_exact = code == &key_pref;
            for (surface, weight) in entries {
                collected.push((surface.clone(), *weight, is_exact));
            }
        }
    }
    for (code, entries) in &ext.keymap.table {
        if code.starts_with(&key_pref) {
            let is_exact = code == &key_pref;
            for surface in entries {
                if !collected.iter().any(|(s, _, _)| s == surface) {
                    collected.push((surface.clone(), 1.0, is_exact));
                }
            }
        }
    }
    collected.sort_by(|a, b| {
        b.1.partial_cmp(&a.1)
            .unwrap_or(Ordering::Equal)
            .then_with(|| b.2.cmp(&a.2))
            .then_with(|| a.0.cmp(&b.0))
    });

    let mut out = Vec::new();
    for (surface, _, _) in collected {
        if !out.contains(&surface) {
            out.push(surface);
            if out.len() >= 18 {
                break;
            }
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Three-Archetype FSM Execution
// ---------------------------------------------------------------------------

fn syllabic_push_char(ext: &CompiledExtension, composed: &mut String, ch: char) {
    let tone_key = ch.to_ascii_lowercase();
    if let Some(tone_name) = ext.keymap.tones.get(&tone_key) {
        if let Some(toned) = apply_tone_to_composed(composed, tone_name) {
            if toned != *composed {
                *composed = toned;
                return;
            }
        }
    }
    let mapped = if ch.is_ascii_uppercase() {
        ext.keymap
            .keys
            .get(&ch.to_ascii_lowercase())
            .map(|c| c.to_ascii_uppercase())
            .unwrap_or(ch)
    } else {
        ext.keymap.keys.get(&ch).copied().unwrap_or(ch)
    };
    composed.push(mapped);
    let _ = apply_sequence_rules(composed, &ext.keymap.sequences);
}

fn replay_syllabic_buffer(ext: &CompiledExtension, raw_buffer: &str) -> String {
    let mut composed = String::new();
    for ch in raw_buffer.chars() {
        syllabic_push_char(ext, &mut composed, ch);
    }
    composed
}

fn step_syllabic_char(
    ext: &CompiledExtension,
    session: &mut ExtensionRuntimeSession,
    ch: char,
) -> EngineResponse {
    let mode_id = &ext.mode_info.id;
    if session.popup_active && ch.is_ascii_digit() && ch != '0' {
        let digit_idx = (ch as usize) - ('1' as usize);
        if digit_idx < session.candidates.len() {
            let chosen = session.candidates[digit_idx].clone();
            session.composed = chosen.clone();
            session.raw_buffer = chosen;
            session.popup_active = false;
            session.candidates.clear();
            session.candidate_idx = 0;
            return session.build_response(mode_id, "update_candidate", "");
        }
    }

    match ch {
        '\x08' => {
            if session.raw_buffer.is_empty() && session.composed.is_empty() {
                return session.build_response(mode_id, "none", "");
            }
            session.popup_active = false;
            session.candidates.clear();
            session.candidate_idx = 0;
            if !session.raw_buffer.is_empty() {
                session.raw_buffer.pop();
                session.composed = replay_syllabic_buffer(ext, &session.raw_buffer);
            } else {
                session.composed.pop();
            }
            session.build_response(mode_id, "update_preedit", "")
        }
        '\x1b' => {
            session.clear();
            session.build_response(mode_id, "update_preedit", "")
        }
        '\n' | '\r' => {
            if session.popup_active && !session.candidates.is_empty() {
                let chosen = session
                    .candidates
                    .get(session.candidate_idx)
                    .cloned()
                    .unwrap_or_else(|| session.composed.clone());
                session.clear();
                return session.build_response(mode_id, "commit_enter", &chosen);
            }
            if session.composed.is_empty() {
                return session.build_response(mode_id, "pass", "");
            }
            let committed = session.composed.clone();
            session.clear();
            session.build_response(mode_id, "commit_enter", &committed)
        }
        ' ' => {
            if session.popup_active && !session.candidates.is_empty() {
                let chosen = session
                    .candidates
                    .get(session.candidate_idx)
                    .cloned()
                    .unwrap_or_else(|| session.composed.clone());
                session.composed = chosen.clone();
                session.raw_buffer = chosen;
                session.popup_active = false;
                session.candidates.clear();
                session.candidate_idx = 0;
                return session.build_response(mode_id, "update_candidate", "");
            }
            if session.composed.is_empty() {
                return session.build_response(mode_id, "pass", " ");
            }
            let committed = format!("{} ", session.composed);
            session.clear();
            session.build_response(mode_id, "commit_space", &committed)
        }
        '\t' => {
            if ext.bundle.manifest.fsm.tab_prefix_completion == Some(false)
                || session.composed.is_empty()
            {
                return session.build_response(mode_id, "none", "");
            }
            let cands = lookup_prefix_candidates(ext, &session.composed);
            session.candidates = cands;
            session.candidate_idx = 0;
            session.popup_active = !session.candidates.is_empty();
            if session.popup_active {
                session.build_response(mode_id, "show_candidate_popup", "")
            } else {
                session.build_response(mode_id, "none", "")
            }
        }
        _ => {
            let max_len = ext.bundle.manifest.fsm.max_buffer_len.unwrap_or(64);
            if session.raw_buffer.chars().count() < max_len {
                session.popup_active = false;
                session.candidates.clear();
                session.candidate_idx = 0;
                session.raw_buffer.push(ch);
                syllabic_push_char(ext, &mut session.composed, ch);
                session.build_response(mode_id, "update_preedit", "")
            } else {
                session.build_response(mode_id, "none", "")
            }
        }
    }
}

fn step_tokenizing_char(
    ext: &CompiledExtension,
    session: &mut ExtensionRuntimeSession,
    ch: char,
) -> EngineResponse {
    let mode_id = &ext.mode_info.id;
    let passthrough = ext.bundle.manifest.fsm.passthrough_identifiers != Some(false);

    if session.popup_active && ch.is_ascii_digit() && ch != '0' {
        let digit_idx = (ch as usize) - ('1' as usize);
        if digit_idx < session.candidates.len() {
            let chosen = session.candidates[digit_idx].clone();
            session.composed = chosen.clone();
            session.raw_buffer = chosen;
            session.popup_active = false;
            session.candidates.clear();
            session.candidate_idx = 0;
            return session.build_response(mode_id, "update_candidate", "");
        }
    }

    match ch {
        '\x08' => {
            if session.composed.is_empty() && session.raw_buffer.is_empty() {
                return session.build_response(mode_id, "none", "");
            }
            session.popup_active = false;
            session.candidates.clear();
            session.candidate_idx = 0;
            session.composed.pop();
            session.raw_buffer.pop();
            session.build_response(mode_id, "update_preedit", "")
        }
        '\x1b' => {
            if session.popup_active {
                session.popup_active = false;
                session.candidates.clear();
                session.candidate_idx = 0;
                return session.build_response(mode_id, "update_preedit", "");
            }
            session.clear();
            session.build_response(mode_id, "update_preedit", "")
        }
        '\n' | '\r' => {
            if is_identifier_like(&session.composed, passthrough) {
                let committed = session.composed.clone();
                session.clear();
                return session.build_response(mode_id, "commit_enter", &committed);
            }
            if session.popup_active && !session.candidates.is_empty() {
                let chosen = session
                    .candidates
                    .get(session.candidate_idx)
                    .cloned()
                    .unwrap_or_else(|| session.composed.clone());
                session.clear();
                return session.build_response(mode_id, "commit_enter", &chosen);
            }
            if session.composed.is_empty() {
                return session.build_response(mode_id, "pass", "");
            }
            let committed = session.composed.clone();
            session.clear();
            session.build_response(mode_id, "commit_enter", &committed)
        }
        ' ' => {
            if is_identifier_like(&session.composed, passthrough) {
                let committed = format!("{} ", session.composed);
                session.clear();
                return session.build_response(mode_id, "commit_space", &committed);
            }
            if session.popup_active && !session.candidates.is_empty() {
                let chosen = session
                    .candidates
                    .get(session.candidate_idx)
                    .cloned()
                    .unwrap_or_else(|| session.composed.clone());
                let committed = format!("{} ", chosen);
                session.clear();
                return session.build_response(mode_id, "commit_space", &committed);
            }
            if session.composed.is_empty() {
                return session.build_response(mode_id, "pass", " ");
            }
            let committed = format!("{} ", session.composed);
            session.clear();
            session.build_response(mode_id, "commit_space", &committed)
        }
        '\t' => {
            if ext.bundle.manifest.fsm.tab_prefix_completion == Some(false)
                || session.composed.is_empty()
            {
                return session.build_response(mode_id, "none", "");
            }
            let cands = lookup_prefix_candidates(ext, &session.composed);
            session.candidates = cands;
            session.candidate_idx = 0;
            session.popup_active = !session.candidates.is_empty();
            if session.popup_active {
                session.build_response(mode_id, "show_candidate_popup", "")
            } else {
                session.build_response(mode_id, "none", "")
            }
        }
        _ => {
            let max_len = ext.bundle.manifest.fsm.max_buffer_len.unwrap_or(64);
            if session.composed.chars().count() < max_len {
                session.popup_active = false;
                session.candidates.clear();
                session.candidate_idx = 0;
                session.raw_buffer.push(ch);
                let mapped = if ch.is_ascii_uppercase() {
                    ext.keymap
                        .keys
                        .get(&ch.to_ascii_lowercase())
                        .map(|c| c.to_ascii_uppercase())
                        .unwrap_or(ch)
                } else {
                    ext.keymap.keys.get(&ch).copied().unwrap_or(ch)
                };
                session.composed.push(mapped);
                if !ext.keymap.sequences.is_empty() {
                    let _ = apply_sequence_rules(&mut session.composed, &ext.keymap.sequences);
                }
                session.build_response(mode_id, "update_preedit", "")
            } else {
                session.build_response(mode_id, "none", "")
            }
        }
    }
}

fn step_shape_char(
    ext: &CompiledExtension,
    session: &mut ExtensionRuntimeSession,
    ch: char,
) -> EngineResponse {
    let mode_id = &ext.mode_info.id;
    let max_len = ext.bundle.manifest.fsm.max_buffer_len.unwrap_or(16);

    if session.popup_active && ch.is_ascii_digit() && ch != '0' {
        let digit_idx = (ch as usize) - ('1' as usize);
        if digit_idx < session.candidates.len() {
            let chosen = session.candidates[digit_idx].clone();
            session.composed = chosen;
            session.candidate_idx = digit_idx;
            session.popup_active = false;
            return session.build_response(mode_id, "update_candidate", "");
        }
    }

    match ch {
        '\x08' => {
            if session.raw_buffer.is_empty() {
                return session.build_response(mode_id, "none", "");
            }
            session.raw_buffer.pop();
            session.popup_active = false;
            session.candidate_idx = 0;
            if session.raw_buffer.is_empty() {
                session.candidates.clear();
                session.composed.clear();
            } else {
                session.candidates = lookup_shape_exact(ext, &session.raw_buffer);
                session.composed = session
                    .candidates
                    .first()
                    .cloned()
                    .unwrap_or_else(|| session.raw_buffer.clone());
            }
            session.build_response(mode_id, "update_preedit", "")
        }
        '\x1b' => {
            session.clear();
            session.build_response(mode_id, "update_preedit", "")
        }
        '\n' | '\r' => {
            if session.raw_buffer.is_empty() && session.composed.is_empty() {
                return session.build_response(mode_id, "pass", "");
            }
            let chosen = session
                .candidates
                .get(session.candidate_idx)
                .cloned()
                .unwrap_or_else(|| session.composed.clone());
            session.clear();
            session.build_response(mode_id, "commit_enter", &chosen)
        }
        ' ' => {
            if session.raw_buffer.is_empty() && session.composed.is_empty() {
                return session.build_response(mode_id, "pass", " ");
            }
            let chosen = session
                .candidates
                .get(session.candidate_idx)
                .cloned()
                .unwrap_or_else(|| session.composed.clone());
            session.clear();
            session.build_response(mode_id, "commit_space", &chosen)
        }
        '\t' => {
            if ext.bundle.manifest.fsm.tab_prefix_completion == Some(false)
                || session.raw_buffer.is_empty()
            {
                return session.build_response(mode_id, "none", "");
            }
            let cands = lookup_shape_prefix(ext, &session.raw_buffer);
            if cands.is_empty() {
                return session.build_response(mode_id, "none", "");
            }
            session.candidates = cands;
            session.candidate_idx = 0;
            session.popup_active = true;
            session.composed = session.candidates[0].clone();
            session.build_response(mode_id, "show_candidate_popup", "")
        }
        _ if ch.is_ascii_alphanumeric() => {
            if session.raw_buffer.chars().count() < max_len {
                session.raw_buffer.push(ch.to_ascii_lowercase());
                session.candidates = lookup_shape_exact(ext, &session.raw_buffer);
                session.candidate_idx = 0;
                session.popup_active = false;
                session.composed = session
                    .candidates
                    .first()
                    .cloned()
                    .unwrap_or_else(|| session.raw_buffer.clone());
                session.build_response(mode_id, "update_preedit", "")
            } else {
                session.build_response(mode_id, "none", "")
            }
        }
        _ => session.build_response(mode_id, "none", ""),
    }
}

fn step_extension_char(
    ext: &CompiledExtension,
    session: &mut ExtensionRuntimeSession,
    ch: char,
) -> EngineResponse {
    match ext.mode_info.archetype {
        FsmArchetype::SyllabicCombinator => step_syllabic_char(ext, session, ch),
        FsmArchetype::TokenizingLexeme => step_tokenizing_char(ext, session, ch),
        FsmArchetype::CodeTableShape => step_shape_char(ext, session, ch),
    }
}

fn step_extension_key_str(
    ext: &CompiledExtension,
    session: &mut ExtensionRuntimeSession,
    key_str: &str,
) -> EngineResponse {
    let mode_id = &ext.mode_info.id;
    match key_str {
        "Down" | "down" => {
            if session.popup_active && !session.candidates.is_empty() {
                session.candidate_idx = (session.candidate_idx + 1) % session.candidates.len();
                if ext.mode_info.archetype == FsmArchetype::CodeTableShape {
                    session.composed = session.candidates[session.candidate_idx].clone();
                }
                return session.build_response(mode_id, "show_candidate_popup", "");
            }
            match ext.mode_info.archetype {
                FsmArchetype::CodeTableShape => {
                    if session.raw_buffer.is_empty() {
                        return session.build_response(mode_id, "none", "");
                    }
                    let exact = lookup_shape_exact(ext, &session.raw_buffer);
                    if exact.is_empty() {
                        return session.build_response(mode_id, "none", "");
                    }
                    session.candidates = exact;
                    session.candidate_idx = 1 % session.candidates.len();
                    session.popup_active = true;
                    session.composed = session.candidates[session.candidate_idx].clone();
                    session.build_response(mode_id, "show_candidate_popup", "")
                }
                FsmArchetype::TokenizingLexeme => {
                    let passthrough = ext.bundle.manifest.fsm.passthrough_identifiers != Some(false);
                    if session.composed.is_empty()
                        || is_identifier_like(&session.composed, passthrough)
                    {
                        return session.build_response(mode_id, "none", "");
                    }
                    let cands = lookup_down_lexeme_candidates(ext, &session.composed);
                    if cands.is_empty() {
                        return session.build_response(mode_id, "none", "");
                    }
                    session.candidates = cands;
                    session.candidate_idx = 0;
                    session.popup_active = true;
                    session.build_response(mode_id, "show_candidate_popup", "")
                }
                FsmArchetype::SyllabicCombinator => {
                    if session.composed.is_empty() {
                        return session.build_response(mode_id, "none", "");
                    }
                    let cands = lookup_down_lexeme_candidates(ext, &session.composed);
                    if cands.is_empty() {
                        return session.build_response(mode_id, "none", "");
                    }
                    session.candidates = cands;
                    session.candidate_idx = 0;
                    session.popup_active = true;
                    session.build_response(mode_id, "show_candidate_popup", "")
                }
            }
        }
        "Up" | "up" => {
            if session.popup_active && !session.candidates.is_empty() {
                session.candidate_idx = if session.candidate_idx == 0 {
                    session.candidates.len() - 1
                } else {
                    session.candidate_idx - 1
                };
                if ext.mode_info.archetype == FsmArchetype::CodeTableShape {
                    session.composed = session.candidates[session.candidate_idx].clone();
                }
                return session.build_response(mode_id, "show_candidate_popup", "");
            }
            match ext.mode_info.archetype {
                FsmArchetype::TokenizingLexeme => {
                    let passthrough = ext.bundle.manifest.fsm.passthrough_identifiers != Some(false);
                    if session.composed.is_empty()
                        || is_identifier_like(&session.composed, passthrough)
                    {
                        return session.build_response(mode_id, "none", "");
                    }
                    let cands = lookup_pattern_rescue(ext, &session.composed);
                    if cands.is_empty() {
                        return session.build_response(mode_id, "none", "");
                    }
                    session.candidates = cands;
                    session.candidate_idx = 0;
                    session.popup_active = true;
                    session.build_response(mode_id, "show_candidate_popup", "")
                }
                FsmArchetype::SyllabicCombinator => {
                    if session.composed.is_empty() {
                        return session.build_response(mode_id, "none", "");
                    }
                    let cands = lookup_pattern_rescue(ext, &session.composed);
                    if cands.is_empty() {
                        return session.build_response(mode_id, "none", "");
                    }
                    session.candidates = cands;
                    session.candidate_idx = 0;
                    session.popup_active = true;
                    session.build_response(mode_id, "show_candidate_popup", "")
                }
                FsmArchetype::CodeTableShape => {
                    if !session.candidates.is_empty() {
                        session.popup_active = true;
                        session.candidate_idx = 0;
                        session.composed = session.candidates[0].clone();
                        session.build_response(mode_id, "show_candidate_popup", "")
                    } else {
                        session.build_response(mode_id, "none", "")
                    }
                }
            }
        }
        "Tab" | "tab" => step_extension_char(ext, session, '\t'),
        "BackSpace" | "backspace" | "\x08" => step_extension_char(ext, session, '\x08'),
        "Escape" | "escape" | "Esc" | "esc" => step_extension_char(ext, session, '\x1b'),
        "Return" | "Enter" | "enter" | "return" | "KP_Enter" => {
            step_extension_char(ext, session, '\n')
        }
        "Space" | "space" => step_extension_char(ext, session, ' '),
        _ => {
            if key_str.chars().count() == 1 {
                step_extension_char(ext, session, key_str.chars().next().unwrap())
            } else {
                session.build_response(mode_id, "none", "")
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Side-Table Runtime Registry API (Zero COM ABI Impact)
// ---------------------------------------------------------------------------

fn empty_none_response() -> EngineResponse {
    EngineResponse {
        action: "none".to_string(),
        mode: "normal".to_string(),
        preedit: String::new(),
        composed: String::new(),
        candidates: Vec::new(),
        active_candidate: String::new(),
        candidate_idx: 0,
        cursor_pos: 0,
        q_press_count: 0,
        committed_chunk: String::new(),
    }
}

pub fn ensure_data_dir_extensions_loaded(engine_key: usize, data_dir: Option<&str>) {
    let Some(dir_str) = data_dir.map(str::trim).filter(|s| !s.is_empty()) else {
        return;
    };
    let ext_root = Path::new(dir_str).join("extensions");
    if !ext_root.exists() || !ext_root.is_dir() {
        return;
    }
    let canon_root = ext_root.canonicalize().unwrap_or_else(|_| ext_root.clone());

    {
        let runtimes = engine_runtimes().read().unwrap_or_else(|p| p.into_inner());
        if let Some(state) = runtimes.get(&engine_key) {
            if state.initialized_data_dir.as_ref() == Some(&canon_root) {
                return;
            }
        }
    }

    let cached_list = {
        let cache = compiled_dir_cache().read().unwrap_or_else(|p| p.into_inner());
        cache.get(&canon_root).cloned()
    };

    let compiled_list = match cached_list {
        Some(list) => list,
        None => {
            let discovered = discover_extensions(&[ext_root.as_path()]);
            let mut compiled = Vec::new();
            for item in discovered {
                if let Ok(bundle) = item {
                    if let Ok(ext) = compile_extension_bundle(&bundle) {
                        compiled.push(Arc::new(ext));
                    }
                }
            }
            let mut cache = compiled_dir_cache().write().unwrap_or_else(|p| p.into_inner());
            cache.insert(canon_root.clone(), compiled.clone());
            compiled
        }
    };

    let mut runtimes = engine_runtimes().write().unwrap_or_else(|p| p.into_inner());
    let state = runtimes.entry(engine_key).or_default();
    if state.initialized_data_dir.as_ref() == Some(&canon_root) {
        return;
    }
    state.initialized_data_dir = Some(canon_root);
    for ext in compiled_list {
        let id = ext.mode_info.id.clone();
        if !state.mounted.contains_key(&id) {
            state.mount_order.push(id.clone());
        }
        state.mounted.insert(id, ext);
    }
}

pub fn mount_bundle(
    engine_key: usize,
    bundle: &LoadedExtensionBundle,
) -> Result<ExtensionModeInfo, ExtensionError> {
    let compiled = Arc::new(compile_extension_bundle(bundle)?);
    let info = compiled.mode_info.clone();
    let id = info.id.clone();

    let mut runtimes = engine_runtimes().write().unwrap_or_else(|p| p.into_inner());
    let state = runtimes.entry(engine_key).or_default();
    if !state.mounted.contains_key(&id) {
        state.mount_order.push(id.clone());
    }
    state.mounted.insert(id.clone(), compiled);
    state.sessions.remove(&id);
    Ok(info)
}

pub fn mount_from_roots(
    engine_key: usize,
    search_roots: &[&Path],
) -> Vec<Result<ExtensionModeInfo, (PathBuf, ExtensionError)>> {
    let discovered = discover_extensions(search_roots);
    let mut results = Vec::with_capacity(discovered.len());
    for item in discovered {
        match item {
            Ok(bundle) => {
                let dir = bundle.bundle_dir.clone();
                match mount_bundle(engine_key, &bundle) {
                    Ok(info) => results.push(Ok(info)),
                    Err(err) => results.push(Err((dir, err))),
                }
            }
            Err((path, err)) => results.push(Err((path, err))),
        }
    }
    results
}

pub fn unmount(engine_key: usize, mode_id: &str) -> bool {
    let norm = normalize_ext_mode_id(mode_id);
    let mut runtimes = engine_runtimes().write().unwrap_or_else(|p| p.into_inner());
    let Some(state) = runtimes.get_mut(&engine_key) else {
        return false;
    };
    let removed = state.mounted.remove(&norm).is_some();
    if removed {
        state.mount_order.retain(|id| id != &norm);
        state.sessions.remove(&norm);
    }
    removed
}

pub fn list_mounted(engine_key: usize, data_dir: Option<&str>) -> Vec<ExtensionModeInfo> {
    ensure_data_dir_extensions_loaded(engine_key, data_dir);
    let runtimes = engine_runtimes().read().unwrap_or_else(|p| p.into_inner());
    let Some(state) = runtimes.get(&engine_key) else {
        return Vec::new();
    };
    state
        .mount_order
        .iter()
        .filter_map(|id| state.mounted.get(id).map(|ext| ext.mode_info.clone()))
        .collect()
}

pub fn is_mounted(engine_key: usize, data_dir: Option<&str>, mode_id: &str) -> bool {
    ensure_data_dir_extensions_loaded(engine_key, data_dir);
    let norm = normalize_ext_mode_id(mode_id);
    let runtimes = engine_runtimes().read().unwrap_or_else(|p| p.into_inner());
    runtimes
        .get(&engine_key)
        .map(|state| state.mounted.contains_key(&norm))
        .unwrap_or(false)
}

pub fn get_badge(engine_key: usize, data_dir: Option<&str>, mode_id: &str) -> Option<String> {
    ensure_data_dir_extensions_loaded(engine_key, data_dir);
    let norm = normalize_ext_mode_id(mode_id);
    let runtimes = engine_runtimes().read().unwrap_or_else(|p| p.into_inner());
    runtimes
        .get(&engine_key)
        .and_then(|state| state.mounted.get(&norm))
        .map(|ext| ext.mode_info.indicator.clone())
}

pub fn reset_active_sessions(engine_key: usize) {
    let mut runtimes = engine_runtimes().write().unwrap_or_else(|p| p.into_inner());
    if let Some(state) = runtimes.get_mut(&engine_key) {
        state.sessions.clear();
    }
}

pub fn clear_engine_runtime(engine_key: usize) {
    let mut runtimes = engine_runtimes().write().unwrap_or_else(|p| p.into_inner());
    runtimes.remove(&engine_key);
}

pub fn process_key(
    engine_key: usize,
    data_dir: Option<&str>,
    mode_id: &str,
    ch: char,
) -> EngineResponse {
    ensure_data_dir_extensions_loaded(engine_key, data_dir);
    let norm = normalize_ext_mode_id(mode_id);
    let ext_opt = {
        let runtimes = engine_runtimes().read().unwrap_or_else(|p| p.into_inner());
        runtimes
            .get(&engine_key)
            .and_then(|state| state.mounted.get(&norm).cloned())
    };
    let Some(ext) = ext_opt else {
        return empty_none_response();
    };
    let mut runtimes = engine_runtimes().write().unwrap_or_else(|p| p.into_inner());
    let state = runtimes.entry(engine_key).or_default();
    let session = state.sessions.entry(norm).or_default();
    step_extension_char(&ext, session, ch)
}

pub fn process_key_str(
    engine_key: usize,
    data_dir: Option<&str>,
    mode_id: &str,
    key_str: &str,
) -> EngineResponse {
    ensure_data_dir_extensions_loaded(engine_key, data_dir);
    let norm = normalize_ext_mode_id(mode_id);
    let ext_opt = {
        let runtimes = engine_runtimes().read().unwrap_or_else(|p| p.into_inner());
        runtimes
            .get(&engine_key)
            .and_then(|state| state.mounted.get(&norm).cloned())
    };
    let Some(ext) = ext_opt else {
        return empty_none_response();
    };
    let mut runtimes = engine_runtimes().write().unwrap_or_else(|p| p.into_inner());
    let state = runtimes.entry(engine_key).or_default();
    let session = state.sessions.entry(norm).or_default();
    step_extension_key_str(&ext, session, key_str)
}

pub fn select_candidate(
    engine_key: usize,
    data_dir: Option<&str>,
    mode_id: &str,
    digit_idx: usize,
) -> Option<String> {
    ensure_data_dir_extensions_loaded(engine_key, data_dir);
    let norm = normalize_ext_mode_id(mode_id);
    let mut runtimes = engine_runtimes().write().unwrap_or_else(|p| p.into_inner());
    let state = runtimes.get_mut(&engine_key)?;
    let archetype = state.mounted.get(&norm)?.mode_info.archetype;
    let session = state.sessions.get_mut(&norm)?;
    if digit_idx >= session.candidates.len() {
        return None;
    }
    let chosen = session.candidates[digit_idx].clone();
    session.composed = chosen.clone();
    if archetype != FsmArchetype::CodeTableShape {
        session.raw_buffer = chosen.clone();
        session.candidates.clear();
        session.candidate_idx = 0;
    } else {
        session.candidate_idx = digit_idx;
    }
    session.popup_active = false;
    Some(chosen)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    struct TempDirGuard {
        path: PathBuf,
    }

    impl TempDirGuard {
        fn new(prefix: &str) -> Self {
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .expect("system time before epoch")
                .as_nanos();
            let path = std::env::temp_dir().join(format!(
                "ruhi_ext_test_{}_{}_{}",
                prefix,
                std::process::id(),
                nanos
            ));
            fs::create_dir_all(&path).expect("create temp dir");
            Self { path }
        }
    }

    impl Drop for TempDirGuard {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    fn write_file(path: &Path, content: &str) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("create parent dir");
        }
        fs::write(path, content).expect("write test file");
    }

    #[test]
    fn parses_all_three_fsm_archetypes_and_full_manifest() {
        let syllabic = r#"
# Syllabic combinator extension manifest
id = "vi-telex"
name = "Tiếng Việt Telex"
version = "0.2.0"
language_code = "vi-VN"
archetype = "syllabic_combinator"
author = "RuhOS Community"
description = "Vietnamese Telex syllabic input bundle"
license = "Apache-2.0"
min_core_version = "0.9.6"
tags = [
  "vietnamese",
  "telex", # inline comment inside multiline array
  "southeast-asia",
]

[layers]
keymap = "keymap.toml"
lexicon = "lexicon.tsv"
morphology = "morphology.toml"
phonetics = "phonetics.toml"
patterns = "patterns.jsonl"

[ui]
indicator = "VI"
display_name = "越語 Telex"
capslock_switch = "none"

[fsm]
max_buffer_len = 32
tab_prefix_completion = true
passthrough_identifiers = false
"#;

        let m1 = parse_manifest_toml(syllabic).expect("parse syllabic manifest");
        assert_eq!(m1.id, "vi-telex");
        assert_eq!(m1.bcp47(), "vi-VN");
        assert_eq!(m1.archetype, FsmArchetype::SyllabicCombinator);
        assert_eq!(m1.archetype.as_str(), "syllabic_combinator");
        assert_eq!(m1.tags, vec!["vietnamese", "telex", "southeast-asia"]);
        assert_eq!(m1.keymap.as_deref(), Some("keymap.toml"));
        assert_eq!(m1.lexicon.as_deref(), Some("lexicon.tsv"));
        assert_eq!(m1.morphology.as_deref(), Some("morphology.toml"));
        assert_eq!(m1.phonetics.as_deref(), Some("phonetics.toml"));
        assert_eq!(m1.patterns.as_deref(), Some("patterns.jsonl"));
        assert_eq!(m1.ui.indicator.as_deref(), Some("VI"));
        assert_eq!(m1.ui.capslock_switch.as_deref(), Some("none"));
        assert_eq!(m1.fsm.max_buffer_len, Some(32));
        assert_eq!(m1.fsm.tab_prefix_completion, Some(true));
        assert_eq!(m1.fsm.passthrough_identifiers, Some(false));

        let code_table = r#"
id = "wubi-98"
name = "五筆 98"
version = "1.0.0"
bcp47 = "zh-Hant"
archetype = "CodeTableShape"
keymap = 'keymap.toml'
"#;
        let m2 = parse_manifest_toml(code_table).expect("parse code table manifest");
        assert_eq!(m2.language_code, "zh-Hant");
        assert_eq!(m2.archetype, FsmArchetype::CodeTableShape);
        assert_eq!(m2.archetype.as_str(), "code_table_shape");
        assert_eq!(m2.keymap.as_deref(), Some("keymap.toml"));

        let tokenizing = r#"
id = "fr-azerty"
name = "Français AZERTY"
version = "0.1.0"
language_code = "fr-FR"
archetype = "tokenizing-lexeme"
"#;
        let m3 = parse_manifest_toml(tokenizing).expect("parse tokenizing manifest");
        assert_eq!(m3.archetype, FsmArchetype::TokenizingLexeme);
        assert_eq!(m3.archetype.as_str(), "tokenizing_lexeme");
    }

    #[test]
    fn rejects_missing_required_fields() {
        let missing_id = r#"
name = "Test"
version = "0.1.0"
language_code = "en-US"
archetype = "tokenizing_lexeme"
"#;
        let err = parse_manifest_toml(missing_id).expect_err("must reject missing id");
        assert_eq!(
            err,
            ExtensionError::MissingRequiredField {
                field: "id".to_string()
            }
        );

        let missing_lang = r#"
id = "test-ext"
name = "Test"
version = "0.1.0"
archetype = "tokenizing_lexeme"
"#;
        let err2 = parse_manifest_toml(missing_lang).expect_err("must reject missing language_code");
        assert_eq!(
            err2,
            ExtensionError::MissingRequiredField {
                field: "language_code".to_string()
            }
        );
    }

    #[test]
    fn rejects_invalid_archetype_and_reports_toml_line_numbers() {
        let bad_archetype = r#"
id = "es-qwerty"
name = "Español"
version = "0.1.0"
language_code = "es-ES"
archetype = "neural_magic"
"#;
        let err = parse_manifest_toml(bad_archetype).expect_err("must reject unknown archetype");
        assert_eq!(
            err,
            ExtensionError::InvalidArchetype {
                value: "neural_magic".to_string()
            }
        );

        let bad_syntax = "id = \"ok\"\nname = \"unterminated\nversion = \"1.0\"";
        let err_syntax = parse_manifest_toml(bad_syntax).expect_err("must report line error");
        match err_syntax {
            ExtensionError::TomlParse { line, .. } => assert_eq!(line, 2),
            other => panic!("expected TomlParse, got {:?}", other),
        }
    }

    #[test]
    fn rejects_path_traversal_and_absolute_paths() {
        let temp = TempDirGuard::new("traversal");
        let bundle = temp.path.join("fr-azerty");
        write_file(
            &bundle.join("manifest.toml"),
            r#"
id = "fr-azerty"
name = "Français AZERTY"
version = "0.1.0"
language_code = "fr-FR"
archetype = "tokenizing_lexeme"
keymap = "../secret.toml"
"#,
        );
        write_file(&temp.path.join("secret.toml"), "secret = true\n");

        let err = load_extension_bundle(&bundle).expect_err("must reject .. traversal");
        assert_eq!(
            err,
            ExtensionError::PathTraversal {
                field: "keymap".to_string(),
                declared_path: "../secret.toml".to_string()
            }
        );

        let nested_escape = temp.path.join("nested-escape");
        write_file(
            &nested_escape.join("manifest.toml"),
            r#"
id = "nested-escape"
name = "Nested Escape"
version = "0.1.0"
language_code = "de-DE"
archetype = "tokenizing_lexeme"
lexicon = "sub/../../secret.toml"
"#,
        );
        let err2 = load_extension_bundle(&nested_escape).expect_err("must reject nested ..");
        assert_eq!(
            err2,
            ExtensionError::PathTraversal {
                field: "lexicon".to_string(),
                declared_path: "sub/../../secret.toml".to_string()
            }
        );
    }

    #[test]
    fn detects_missing_declared_asset_error_and_undeclared_layer_warnings() {
        let temp = TempDirGuard::new("assets");
        let missing_asset_dir = temp.path.join("broken-bundle");
        write_file(
            &missing_asset_dir.join("manifest.toml"),
            r#"
id = "de-qwertz"
name = "Deutsch QWERTZ"
version = "0.1.0"
language_code = "de-DE"
archetype = "tokenizing_lexeme"
keymap = "keymap.toml"
lexicon = "data/lexicon.tsv"
"#,
        );
        write_file(&missing_asset_dir.join("keymap.toml"), "# keymap\n");

        let err = load_extension_bundle(&missing_asset_dir)
            .expect_err("must error when declared lexicon is missing");
        match err {
            ExtensionError::MissingAsset { field, path } => {
                assert_eq!(field, "lexicon");
                assert!(path.ends_with(Path::new("data").join("lexicon.tsv")));
            }
            other => panic!("expected MissingAsset, got {:?}", other),
        }

        // Minimal bundle without any declared layers loads with structured warnings.
        let minimal_dir = temp.path.join("minimal-bundle");
        write_file(
            &minimal_dir.join("manifest.toml"),
            r#"
id = "minimal-test"
name = "Minimal"
version = "0.1.0"
language_code = "en-US"
archetype = "tokenizing_lexeme"
"#,
        );
        let loaded = load_extension_bundle(&minimal_dir).expect("minimal bundle loads");
        assert!(loaded.diagnostics.has_warnings());
        assert_eq!(loaded.diagnostics.warnings.len(), 2);
    }

    #[test]
    fn discovers_extensions_across_multiple_roots_in_deterministic_order() {
        let temp = TempDirGuard::new("discover");
        let missing_root = temp.path.join("does_not_exist");
        let root_a = temp.path.join("root_a");
        let root_b = temp.path.join("root_b");

        // README.md and hidden directory inside root_a must be ignored.
        write_file(&root_a.join("README.md"), "# Extensions\n");
        write_file(&root_a.join(".hidden").join("manifest.toml"), "broken");

        write_file(
            &root_a.join("z-korean").join("manifest.toml"),
            r#"
id = "ko-dubeolsik"
name = "Korean 2-Set"
version = "0.1.0"
language_code = "ko-KR"
archetype = "syllabic_combinator"
keymap = "keymap.toml"
"#,
        );
        write_file(&root_a.join("z-korean").join("keymap.toml"), "# ko\n");

        write_file(
            &root_a.join("a-cangjie").join("manifest.toml"),
            r#"
id = "zh-cangjie5"
name = "倉頡五代"
version = "0.1.0"
language_code = "zh-Hant"
archetype = "code_table_shape"
keymap = "keymap.toml"
"#,
        );
        write_file(&root_a.join("a-cangjie").join("keymap.toml"), "# cj\n");

        write_file(
            &root_b.join("b-french").join("manifest.toml"),
            r#"
id = "fr-azerty"
name = "Français AZERTY"
version = "0.1.0"
language_code = "fr-FR"
archetype = "tokenizing_lexeme"
keymap = "keymap.toml"
"#,
        );
        write_file(&root_b.join("b-french").join("keymap.toml"), "# fr\n");

        // Empty root_empty yields nothing; missing_root yields nothing without error.
        let empty_only = discover_extensions(&[&missing_root]);
        assert!(empty_only.is_empty());

        let discovered = discover_extensions(&[&missing_root, &root_a, &root_b]);
        assert_eq!(discovered.len(), 3);

        let ids: Vec<String> = discovered
            .into_iter()
            .map(|res| res.expect("valid bundle").manifest.id)
            .collect();
        // root_a sorted: a-cangjie, z-korean; then root_b sorted: b-french
        assert_eq!(ids, vec!["zh-cangjie5", "ko-dubeolsik", "fr-azerty"]);
    }

    fn create_three_demo_bundles(root: &Path) {
        // 1. vi-telex (SyllabicCombinator)
        let vi = root.join("vi-telex");
        write_file(
            &vi.join("manifest.toml"),
            r#"
id = "vi-telex"
name = "Tiếng Việt Telex"
version = "0.1.0"
language_code = "vi-VN"
archetype = "syllabic_combinator"
keymap = "keymap.toml"
lexicon = "lexicon.tsv"
patterns = "patterns.jsonl"

[ui]
indicator = "VI"
display_name = "越語 Telex"

[fsm]
max_buffer_len = 32
tab_prefix_completion = true
"#,
        );
        write_file(
            &vi.join("keymap.toml"),
            r#"
[sequences]
dd = "đ"
aa = "â"
ee = "ê"
oo = "ô"
aw = "ă"
ow = "ơ"
uw = "ư"
uow = "ươ"

[tones]
s = "acute"
f = "grave"
r = "hook"
x = "tilde"
j = "dot"
"#,
        );
        write_file(
            &vi.join("lexicon.tsv"),
            "việt\t3000\t95.0\nviệt\t1000\t50.0\nviệt nam\t2000\t90.0\nđi\t2500\t88.0\n",
        );
        write_file(
            &vi.join("patterns.jsonl"),
            "# comment\n// slash comment\n{\"from\": \"viet\", \"to\": \"việt\", \"score\": 18.0}\n{\"from\": \"bad\", \"to\": \"evil\", \"score\": 42.0}\n",
        );

        // 2. fr-azerty (TokenizingLexeme)
        let fr = root.join("fr-azerty");
        write_file(
            &fr.join("manifest.toml"),
            r#"
id = "fr-azerty"
name = "Français AZERTY"
version = "0.1.0"
language_code = "fr-FR"
archetype = "tokenizing_lexeme"
keymap = "keymap.toml"
lexicon = "lexicon.tsv"
patterns = "patterns.jsonl"

[ui]
indicator = "FR"
display_name = "法語 AZERTY"

[fsm]
max_buffer_len = 64
tab_prefix_completion = true
passthrough_identifiers = true
"#,
        );
        write_file(
            &fr.join("keymap.toml"),
            r#"
[keys]
q = "a"
a = "q"
w = "z"
z = "w"
"#,
        );
        write_file(
            &fr.join("lexicon.tsv"),
            "café\t4000\t94.0\ncafétéria\t800\t70.0\nbeaucoup\t5000\t96.0\nbonjour\t4500\t92.0\n",
        );
        write_file(
            &fr.join("patterns.jsonl"),
            "{\"from\": \"boku\", \"to\": \"beaucoup\", \"score\": 24.0}\n{\"from\": \"boku\", \"to\": \"illegal\", \"score\": -36.0}\n",
        );

        // 3. shape-demo (CodeTableShape)
        let shape = root.join("shape-demo");
        write_file(
            &shape.join("manifest.toml"),
            r#"
id = "shape-demo"
name = "示範形碼"
version = "0.1.0"
language_code = "zh-Hant"
archetype = "code_table_shape"
keymap = "keymap.toml"
lexicon = "lexicon.tsv"

[ui]
indicator = "形"
display_name = "示範形碼"

[fsm]
max_buffer_len = 16
tab_prefix_completion = true
"#,
        );
        write_file(
            &shape.join("keymap.toml"),
            r#"
[table]
alt = ["替代字"]
"#,
        );
        write_file(
            &shape.join("lexicon.tsv"),
            "CODE\tCHAR\tWEIGHT\nru\t如\t80.0\nru\t入\t70.0\nruhi\t如喜\t98.0\nruhii\t如喜輸入法\t90.0\n",
        );
    }

    #[test]
    fn compiles_and_executes_three_fsm_archetypes_and_isolates_engines() {
        let temp = TempDirGuard::new("runtime_fsm");
        let ext_root = temp.path.join("extensions");
        create_three_demo_bundles(&ext_root);

        // Verify compile_extension_bundle filters invalid pattern scores and deduplicates lexicon
        let vi_bundle = load_extension_bundle(&ext_root.join("vi-telex")).expect("load vi-telex");
        let vi_compiled = compile_extension_bundle(&vi_bundle).expect("compile vi-telex");
        assert_eq!(vi_compiled.mode_info.indicator, "VI");
        assert_eq!(vi_compiled.mode_info.display_name, "越語 Telex");
        assert_eq!(vi_compiled.patterns.len(), 1);
        assert_eq!(vi_compiled.patterns[0].to, "việt");
        assert_eq!(
            vi_compiled
                .lexicon
                .word_entries
                .iter()
                .filter(|(s, _, _)| s == "việt")
                .count(),
            1
        );

        let key_a: usize = 9_100_001;
        let key_b: usize = 9_100_002;
        clear_engine_runtime(key_a);
        clear_engine_runtime(key_b);

        let mounted_a = mount_from_roots(key_a, &[ext_root.as_path()]);
        assert_eq!(mounted_a.len(), 3);
        assert!(is_mounted(key_a, None, "vi-telex"));
        assert!(is_mounted(key_a, None, "fr-azerty"));
        assert!(is_mounted(key_a, None, "shape-demo"));
        assert!(!is_mounted(key_b, None, "vi-telex"));

        // 1. SyllabicCombinator (vi-telex): vieejt -> việt, BackSpace, Tab, Space
        for ch in "vieejt".chars() {
            let r = process_key(key_a, None, "vi-telex", ch);
            assert_eq!(r.action, "update_preedit");
        }
        let r_bs = process_key(key_a, None, "vi-telex", '\x08');
        assert_eq!(r_bs.composed, "việ");
        let r_tab = process_key(key_a, None, "vi-telex", '\t');
        assert_eq!(r_tab.mode, "candidates");
        assert!(r_tab.candidates.contains(&"việt".to_string()));
        let r_sel = process_key(key_a, None, "vi-telex", '1');
        assert_eq!(r_sel.composed, "việt");
        assert_eq!(r_sel.mode, "normal");
        let r_sp = process_key(key_a, None, "vi-telex", ' ');
        assert_eq!(r_sp.action, "commit_space");
        assert_eq!(r_sp.committed_chunk, "việt ");

        // ddi -> đi, uppercase Dd / Ee, and invalid no-vowel tone key stays literal
        for ch in "ddi".chars() {
            process_key(key_a, None, "vi-telex", ch);
        }
        let r_ddi = process_key(key_a, None, "vi-telex", ' ');
        assert_eq!(r_ddi.committed_chunk, "đi ");

        let _ = process_key(key_a, None, "vi-telex", 'D');
        let r_upper_d = process_key(key_a, None, "vi-telex", 'd');
        assert_eq!(r_upper_d.composed, "Đ");
        process_key(key_a, None, "vi-telex", '\x1b');

        let r_novowel = process_key(key_a, None, "vi-telex", 's');
        assert_eq!(r_novowel.composed, "s");
        process_key(key_a, None, "vi-telex", '\x1b');

        // 2. TokenizingLexeme (fr-azerty): q<->a, w<->z, caf+Down->café, boku+Up->beaucoup, identifiers
        let r_q = process_key(key_a, None, "fr-azerty", 'q');
        assert_eq!(r_q.composed, "a");
        let r_w = process_key(key_a, None, "fr-azerty", 'w');
        assert_eq!(r_w.composed, "az");
        process_key(key_a, None, "fr-azerty", '\x1b');

        for ch in "cqf".chars() {
            process_key(key_a, None, "fr-azerty", ch);
        }
        let r_down = process_key_str(key_a, None, "fr-azerty", "Down");
        assert_eq!(r_down.mode, "candidates");
        assert!(r_down.candidates.contains(&"café".to_string()));
        let r_commit_fr = process_key(key_a, None, "fr-azerty", ' ');
        assert_eq!(r_commit_fr.committed_chunk, "café ");

        for ch in "boku".chars() {
            process_key(key_a, None, "fr-azerty", ch);
        }
        let r_up = process_key_str(key_a, None, "fr-azerty", "Up");
        assert_eq!(r_up.mode, "candidates");
        assert_eq!(r_up.candidates.first().map(String::as_str), Some("beaucoup"));
        let r_esc_popup = process_key(key_a, None, "fr-azerty", '\x1b');
        assert_eq!(r_esc_popup.mode, "normal");
        assert_eq!(r_esc_popup.composed, "boku");
        process_key(key_a, None, "fr-azerty", '\x1b');

        // camelCase & snake_case passthrough (typed via AZERTY physical keys: q->a)
        for ch in "cqmelCqse".chars() {
            process_key(key_a, None, "fr-azerty", ch);
        }
        let r_camel_down = process_key_str(key_a, None, "fr-azerty", "Down");
        assert_eq!(r_camel_down.action, "none");
        let r_camel_sp = process_key(key_a, None, "fr-azerty", ' ');
        assert_eq!(r_camel_sp.committed_chunk, "camelCase ");

        for ch in "snqke_cqse".chars() {
            process_key(key_a, None, "fr-azerty", ch);
        }
        let r_snake_enter = process_key(key_a, None, "fr-azerty", '\n');
        assert_eq!(r_snake_enter.committed_chunk, "snake_case");

        // 3. CodeTableShape (shape-demo): ruhi -> 如喜, ru+Down, ru+Tab, Escape
        for ch in "ruhi".chars() {
            process_key(key_a, None, "shape-demo", ch);
        }
        let r_ruhi = process_key(key_a, None, "shape-demo", ' ');
        assert_eq!(r_ruhi.committed_chunk, "如喜");

        for ch in "ru".chars() {
            process_key(key_a, None, "shape-demo", ch);
        }
        let r_ru_down = process_key_str(key_a, None, "shape-demo", "Down");
        assert_eq!(r_ru_down.mode, "candidates");
        assert_eq!(r_ru_down.candidate_idx, 1);
        assert_eq!(r_ru_down.active_candidate, "入");

        let r_ru_tab = process_key(key_a, None, "shape-demo", '\t');
        assert_eq!(r_ru_tab.mode, "candidates");
        assert!(r_ru_tab.candidates.contains(&"如喜".to_string()));

        let r_ru_esc = process_key(key_a, None, "shape-demo", '\x1b');
        assert_eq!(r_ru_esc.composed, "");
        assert_eq!(r_ru_esc.mode, "normal");

        // 4. Dual-engine isolation & unmount
        let fr_bundle = load_extension_bundle(&ext_root.join("fr-azerty")).expect("load fr");
        mount_bundle(key_b, &fr_bundle).expect("mount fr on B");
        process_key(key_a, None, "fr-azerty", 'b');
        let r_b = process_key(key_b, None, "fr-azerty", 'x');
        assert_eq!(r_b.composed, "x");
        assert!(unmount(key_a, "vi-telex"));
        assert!(!is_mounted(key_a, None, "vi-telex"));

        clear_engine_runtime(key_a);
        clear_engine_runtime(key_b);
        assert!(list_mounted(key_a, None).is_empty());
    }
}
