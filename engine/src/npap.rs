//! NPAP v1 Canonical Encoding and Hashing Module.
//!
//! This module implements the **single source of truth** for all hashing and
//! canonical encoding in Namako v1, per `GOLD_PLAN.md` §7.0.
//!
//! # Hash Contract Version
//!
//! v1 uses: `"namako-v1-json+blake3-256"`
//!
//! # Core Guarantees
//!
//! 1. **String Normalization**: UTF-8, NFC Unicode, `\n` line endings
//! 2. **Canonical JSON**: Sorted keys, no floats, explicit nulls for optionals
//! 3. **BLAKE3-256**: Lowercase hex output (64 chars)

use std::collections::BTreeMap;
use std::error::Error;
use std::fmt::{self, Display, Formatter};

use serde::Serialize;
use serde_json::Value;

use crate::priority::TestPriorityEntry;
use crate::proves::TestProvesEntry;
use unicode_normalization::UnicodeNormalization as _;

/// The v1 hash contract version identifier.
pub const HASH_CONTRACT_VERSION: &str = "namako-v1-json+blake3-256";

/// The v1 NPAP protocol version.
pub const NPAP_VERSION: u32 = 1;

/// The v1 binding ID scheme identifier.
pub const BINDING_ID_SCHEME: &str = "kind+expr_norm|namako-binding-id-v1|blake3-256-lowerhex";

/// The v1 `impl_hash` scheme identifier.
pub const IMPL_HASH_SCHEME: &str = "token-fingerprint-v1|blake3-256-lowerhex";

// ============================================================================
// String Normalization (§7.0.2)
// ============================================================================

/// Normalizes a string per `GOLD_PLAN` §7.0.2:
/// 1. Unicode NFC normalization
/// 2. Newline normalization (`\r\n` and `\r` → `\n`)
///
/// # Examples
///
/// ```
/// use namako_engine::npap::normalize_string;
///
/// assert_eq!(normalize_string("hello\r\nworld"), "hello\nworld");
/// assert_eq!(normalize_string("café"), "café"); // NFC normalized
/// ```
#[must_use]
pub fn normalize_string(s: &str) -> String {
    // First apply NFC normalization
    let nfc: String = s.nfc().collect();

    // Then normalize line endings: \r\n → \n, standalone \r → \n
    normalize_newlines(&nfc)
}

/// Normalizes newlines: `\r\n` → `\n`, standalone `\r` → `\n`
#[must_use]
fn normalize_newlines(s: &str) -> String {
    let mut result = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();

    while let Some(c) = chars.next() {
        if c == '\r' {
            // Convert \r or \r\n to \n
            if chars.peek() == Some(&'\n') {
                chars.next(); // consume the \n
            }
            result.push('\n');
        } else {
            result.push(c);
        }
    }

    result
}

// ============================================================================
// Canonical JSON Encoding (§7.0.3)
// ============================================================================

/// Encodes a serializable value to canonical JSON per `GOLD_PLAN` §7.0.3:
/// - Object keys sorted lexicographically
/// - No trailing commas, no comments
/// - Integers only (no floats)
/// - Optional fields encoded as explicit `null`
///
/// # Errors
///
/// Returns an error if serialization fails (e.g., contains floats).
///
/// # Examples
///
/// ```
/// use namako_engine::npap::canonical_json_encode;
/// use serde_json::json;
///
/// let value = json!({"z": 1, "a": 2, "m": null});
/// let encoded = canonical_json_encode(&value).unwrap();
/// assert_eq!(encoded, r#"{"a":2,"m":null,"z":1}"#);
/// ```
pub fn canonical_json_encode<T: Serialize>(value: &T) -> Result<String, CanonicalJsonError> {
    // First serialize to serde_json::Value to enable sorting
    let json_value = serde_json::to_value(value)
        .map_err(|e| CanonicalJsonError::SerializationFailed(e.to_string()))?;

    // Validate and sort the value
    let canonical = canonicalize_value(json_value)?;

    // Serialize to compact JSON string
    serde_json::to_string(&canonical)
        .map_err(|e| CanonicalJsonError::SerializationFailed(e.to_string()))
}

/// Errors that can occur during canonical JSON encoding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CanonicalJsonError {
    /// Floats are forbidden in hashed objects (§7.0.1)
    FloatForbidden,
    /// Serialization failed
    SerializationFailed(String),
}

impl Display for CanonicalJsonError {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::FloatForbidden => {
                write!(f, "floats are forbidden in hashed objects per NPAP v1")
            }
            Self::SerializationFailed(msg) => {
                write!(f, "canonical JSON serialization failed: {msg}")
            }
        }
    }
}

impl Error for CanonicalJsonError {}

/// Recursively canonicalizes a JSON value:
/// - Sorts object keys
/// - Validates no floats are present
fn canonicalize_value(value: Value) -> Result<Value, CanonicalJsonError> {
    match value {
        Value::Object(map) => {
            // Sort keys and recursively canonicalize values
            let mut sorted: BTreeMap<String, Value> = BTreeMap::new();
            for (k, v) in map {
                sorted.insert(k, canonicalize_value(v)?);
            }
            Ok(Value::Object(sorted.into_iter().collect()))
        }
        Value::Array(arr) => {
            // Preserve array order, recursively canonicalize elements
            let canonical: Result<Vec<Value>, _> =
                arr.into_iter().map(canonicalize_value).collect();
            Ok(Value::Array(canonical?))
        }
        Value::Number(n) => {
            // Reject floats (§7.0.1)
            if n.is_f64() && !n.is_i64() && !n.is_u64() {
                // It's a float that can't be represented as integer
                return Err(CanonicalJsonError::FloatForbidden);
            }
            Ok(Value::Number(n))
        }
        // Null, Bool, String pass through unchanged
        Value::Null | Value::Bool(_) | Value::String(_) => Ok(value),
    }
}

// ============================================================================
// BLAKE3-256 Hashing (§7.0.6)
// ============================================================================

/// Computes BLAKE3-256 hash and returns lowercase hex string (64 chars).
///
/// This is the authoritative hash function for all NPAP v1 operations.
///
/// # Examples
///
/// ```
/// use namako_engine::npap::blake3_256_lowerhex;
///
/// let hash = blake3_256_lowerhex(b"hello");
/// assert_eq!(hash.len(), 64);
/// assert!(hash.chars().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()));
/// ```
#[must_use]
pub fn blake3_256_lowerhex(data: &[u8]) -> String {
    let hash = blake3::hash(data);
    hash.to_hex().to_string()
}

/// Computes BLAKE3-256 hash of a string after normalization.
///
/// Convenience function that normalizes the string first, then hashes.
#[must_use]
pub fn blake3_256_lowerhex_normalized(s: &str) -> String {
    let normalized = normalize_string(s);
    blake3_256_lowerhex(normalized.as_bytes())
}

// ============================================================================
// Binding ID Generation (§4.2.1)
// ============================================================================

/// Generates a binding ID from kind and expression per `GOLD_PLAN` §4.2.1.
///
/// Formula: `blake3_256_lowerhex("namako-binding-id-v1|" + kind + "|" + expr_norm)`
///
/// # Arguments
///
/// * `kind` - The step kind: "Given", "When", or "Then"
/// * `expression` - The cucumber expression string
///
/// # Examples
///
/// ```
/// use namako_engine::npap::generate_binding_id;
///
/// let id = generate_binding_id("Given", "a server is running");
/// assert_eq!(id.len(), 64);
/// ```
#[must_use]
pub fn generate_binding_id(kind: &str, expression: &str) -> String {
    let expr_norm = normalize_string(expression);
    let input = format!("namako-binding-id-v1|{kind}|{expr_norm}");
    blake3_256_lowerhex(input.as_bytes())
}

// ============================================================================
// Feature Fingerprint (§7.3.1)
// ============================================================================

/// Computes the feature fingerprint hash for a collection of feature files.
///
/// Per `GOLD_PLAN` §7.3.1:
/// - Files sorted by relative path (lexicographic)
/// - Each file's content normalized (NFC, newlines)
/// - Result hashed with BLAKE3-256
///
/// # Arguments
///
/// * `files` - Iterator of (`relative_path`, `content`) pairs.
///
/// # Examples
///
/// ```
/// use namako_engine::npap::compute_feature_fingerprint;
///
/// let files = vec![
///     ("specs/features/a.feature", "Feature: A\n"),
///     ("specs/features/b.feature", "Feature: B\n"),
/// ];
/// let hash = compute_feature_fingerprint(files.into_iter());
/// assert_eq!(hash.len(), 64);
/// ```
///
/// # Panics
///
/// Panics if the fingerprint cannot be serialized to canonical JSON.
/// `FileFingerprint` is a closed derived-`Serialize` type with no failure
/// mode, so this indicates a broken internal invariant.
#[must_use]
pub fn compute_feature_fingerprint<'a, I>(files: I) -> String
where
    I: Iterator<Item = (&'a str, &'a str)>,
{
    // Collect and sort by path
    let mut entries: Vec<_> = files.collect();
    entries.sort_by(|a, b| a.0.cmp(b.0));

    // Build the fingerprint structure
    let fingerprint: Vec<FileFingerprint> = entries
        .into_iter()
        .map(|(path, content)| {
            let normalized_content = normalize_string(content);
            let content_hash = blake3_256_lowerhex(normalized_content.as_bytes());
            FileFingerprint {
                path: path.to_owned(),
                content_hash,
            }
        })
        .collect();

    // Serialize to canonical JSON and hash
    let json = match canonical_json_encode(&fingerprint) {
        Ok(json) => json,
        Err(e) => panic!("file fingerprint should always serialize: {e:?}"),
    };
    blake3_256_lowerhex(json.as_bytes())
}

/// Internal structure for feature fingerprint computation.
#[derive(Serialize)]
struct FileFingerprint {
    /// Repo-relative feature file path.
    path: String,
    /// `BLAKE3-256` hex of the normalized file content.
    content_hash: String,
}

// ============================================================================
// Scenario Key Derivation (§6.4.3)
// ============================================================================

/// Derives a scenario key per `GOLD_PLAN` §6.4.3.
///
/// Format: `normalized_relpath:L<line_number>`
///
/// # Arguments
///
/// * `relative_path` - Path from repo root to feature file
/// * `line_number` - 1-based line number where Scenario keyword appears
///
/// # Examples
///
/// ```
/// use namako_engine::npap::derive_scenario_key;
///
/// let key = derive_scenario_key("specs/features/smoke/test.feature", 10);
/// assert_eq!(key, "specs/features/smoke/test.feature:L10");
/// ```
///
/// # Deprecated (v1.5)
///
/// Use `id_tags::derive_scenario_key_from_ids()` instead. Line-based keys are fragile under
/// refactoring and don't survive scenario reordering or file reorganization.
#[deprecated(
    since = "1.5.0",
    note = "Use id_tags::derive_scenario_key_from_ids instead. Line-based keys are fragile under refactoring."
)]
#[must_use]
pub fn derive_scenario_key(relative_path: &str, line_number: u32) -> String {
    let normalized_path = normalize_path(relative_path);
    format!("{normalized_path}:L{line_number}")
}

/// Derives a scenario outline example key per `GOLD_PLAN` §6.4.3.
///
/// Format: `normalized_relpath:L<scenario_line>:E<examples_idx>:R<row_idx>`
///
/// # Arguments
///
/// * `relative_path` - Path from repo root to feature file
/// * `scenario_line` - 1-based line number where Scenario Outline keyword appears
/// * `examples_block_idx` - 0-based index of Examples block
/// * `row_idx` - 0-based index of data row within Examples block
///
/// # Deprecated (v1.5)
///
/// Use `id_tags::derive_scenario_outline_key_from_ids()` instead. Line-based keys are fragile
/// under refactoring and don't survive scenario reordering or file reorganization.
#[deprecated(
    since = "1.5.0",
    note = "Use id_tags::derive_scenario_outline_key_from_ids instead. Line-based keys are fragile under refactoring."
)]
#[must_use]
pub fn derive_scenario_outline_key(
    relative_path: &str,
    scenario_line: u32,
    examples_block_idx: u32,
    row_idx: u32,
) -> String {
    let normalized_path = normalize_path(relative_path);
    format!("{normalized_path}:L{scenario_line}:E{examples_block_idx}:R{row_idx}")
}

/// Normalizes a file path per `GOLD_PLAN` §6.4.3:
/// - Forward slashes only
/// - NFC Unicode normalization
/// - No leading "./" or trailing "/"
#[must_use]
fn normalize_path(path: &str) -> String {
    let mut normalized: String = path.nfc().collect();

    // Convert backslashes to forward slashes
    normalized = normalized.replace('\\', "/");

    // Remove leading "./" segments
    normalized = normalized.trim_start_matches("./").to_owned();

    // Remove trailing "/"
    while normalized.ends_with('/') {
        normalized.pop();
    }

    normalized
}

// ============================================================================
// NPAP v1 Type Definitions (per ARCH_LOCK.md §4)
// ============================================================================

use serde::Deserialize;

/// A custom cucumber expression parameter type (e.g. `{client}` → `[A-Za-z][A-Za-z0-9_]*`).
///
/// These are emitted by adapters that define typed vocabulary parameters beyond the
/// built-in `{int}`, `{string}`, `{word}`, `{float}`. The engine uses them when
/// compiling binding expressions into regexes for resolution.
///
/// Not included in the `step_registry_hash` so that adding a new vocab type does
/// not invalidate existing certification artifacts.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CustomParameterDef {
    /// The parameter name, as it appears inside `{…}` in cucumber expressions.
    pub name: String,
    /// The regex fragment (without anchors) that this parameter matches.
    pub regex: String,
}

/// Semantic Step Registry returned by adapter manifest command.
///
/// Per `GOLD_PLAN` §6.2.1, this is the authoritative list of bindings
/// available in the adapter.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SemanticStepRegistry {
    /// Protocol version (v1 = 1)
    pub npap_version: u32,
    /// Hash contract identifier
    pub hash_contract_version: String,
    /// Binding ID derivation scheme
    pub binding_id_scheme: String,
    /// Impl hash derivation scheme
    pub impl_hash_scheme: String,
    /// Hash of the registry (excluding this field)
    pub step_registry_hash: String,
    /// All registered step bindings, sorted by `binding_id`.
    pub bindings: Vec<SemanticBinding>,
    /// Custom parameter type definitions for expression resolution.
    ///
    /// Not included in `step_registry_hash`. Defaults to empty (built-in params only).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub custom_parameters: Vec<CustomParameterDef>,
    /// Declared test priorities, reported without running any test
    /// (`plan/TEST_PRIORITY.md` rollout step 1).
    ///
    /// Not included in `step_registry_hash`, like `custom_parameters`:
    /// reprioritizing a test does not change step bindings. Defaults to
    /// empty (every test normal).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub test_priorities: Vec<TestPriorityEntry>,
    /// Declared proves claims (Whetstone tool 1, `nydus-lxp`).
    ///
    /// Not included in `step_registry_hash`, like `test_priorities`:
    /// re-claiming a clause does not change step bindings. Defaults to
    /// empty (no test claims any clause).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub test_proves: Vec<TestProvesEntry>,
}

impl SemanticStepRegistry {
    /// Creates a new registry and computes its hash.
    ///
    /// The `bindings` will be sorted by `binding_id` before hashing.
    #[must_use]
    pub fn new(bindings: Vec<SemanticBinding>) -> Self {
        Self::new_with_params(bindings, Vec::new())
    }

    /// Creates a new registry with custom parameter definitions.
    ///
    /// `custom_parameters` are used by the resolution engine to expand
    /// adapter-specific `{param}` types; they are NOT included in the hash.
    ///
    /// # Panics
    ///
    /// Panics if the registry cannot be serialized to canonical JSON.
    /// `RegistryForHashing` is a closed derived-`Serialize` type with no
    /// failure mode, so this indicates a broken internal invariant.
    #[must_use]
    pub fn new_with_params(
        mut bindings: Vec<SemanticBinding>,
        custom_parameters: Vec<CustomParameterDef>,
    ) -> Self {
        // Sort bindings by binding_id for deterministic ordering
        bindings.sort_by(|a, b| a.binding_id.cmp(&b.binding_id));

        // Build a temporary struct for hashing (without step_registry_hash or custom_parameters)
        let for_hashing = RegistryForHashing {
            npap_version: NPAP_VERSION,
            hash_contract_version: HASH_CONTRACT_VERSION.to_owned(),
            binding_id_scheme: BINDING_ID_SCHEME.to_owned(),
            impl_hash_scheme: IMPL_HASH_SCHEME.to_owned(),
            bindings: &bindings,
        };

        let json = match canonical_json_encode(&for_hashing) {
            Ok(json) => json,
            Err(e) => panic!("registry should serialize: {e:?}"),
        };
        let step_registry_hash = blake3_256_lowerhex(json.as_bytes());

        Self {
            npap_version: NPAP_VERSION,
            hash_contract_version: HASH_CONTRACT_VERSION.to_owned(),
            binding_id_scheme: BINDING_ID_SCHEME.to_owned(),
            impl_hash_scheme: IMPL_HASH_SCHEME.to_owned(),
            step_registry_hash,
            bindings,
            custom_parameters,
            test_priorities: Vec::new(),
            test_proves: Vec::new(),
        }
    }
}

/// Helper struct for computing registry hash (excludes `step_registry_hash`, `custom_parameters`, `test_priorities`, and `test_proves`).
#[derive(Serialize)]
struct RegistryForHashing<'a> {
    /// Protocol version echoed from [`NPAP_VERSION`].
    npap_version: u32,
    /// Hash contract echoed from [`HASH_CONTRACT_VERSION`].
    hash_contract_version: String,
    /// Binding ID scheme echoed from [`BINDING_ID_SCHEME`].
    binding_id_scheme: String,
    /// Impl hash scheme echoed from [`IMPL_HASH_SCHEME`].
    impl_hash_scheme: String,
    /// Sorted bindings entering the hash.
    bindings: &'a [SemanticBinding],
}

/// A single step binding in the semantic registry.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SemanticBinding {
    /// Binding ID computed from (kind, expression)
    pub binding_id: String,
    /// Step kind: "Given", "When", or "Then"
    pub kind: String,
    /// The cucumber expression string
    pub expression: String,
    /// Signature metadata
    pub signature: BindingSignature,
    /// Implementation hash for drift detection
    pub impl_hash: String,
    /// Source symbol: stable identifier for the binding implementation.
    ///
    /// Format: `crate::module::function_name` (uses `module_path!()` + function ident).
    /// This is more stable than `file:line:column` for AI navigation and doesn't
    /// introduce refactor-noise into certification identity.
    ///
    /// Per TODO.md §3: Truthful source location for explain output.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_symbol: Option<String>,
}

/// Signature metadata for a binding per `GOLD_PLAN` §4.4.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct BindingSignature {
    /// Number of capture parameters expected
    pub captures_arity: u32,
    /// Whether binding accepts a `DocString`.
    pub accepts_docstring: bool,
    /// Whether binding accepts a `DataTable`.
    pub accepts_datatable: bool,
}

/// Header section for resolved plan per `GOLD_PLAN` §6.4.1.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ResolvedPlanHeader {
    /// Protocol version
    pub npap_version: u32,
    /// Hash contract identifier
    pub hash_contract_version: String,
    /// Hash of feature files
    pub feature_fingerprint_hash: String,
    /// Hash of step registry used for resolution
    pub step_registry_hash: String,
    /// Hash of this resolved plan
    pub resolved_plan_hash: String,
}

/// Resolved Execution Plan produced by `namako lint` per `GOLD_PLAN` §6.4.1.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ResolvedPlan {
    /// Header containing version and hash fields
    pub header: ResolvedPlanHeader,
    /// Resolved scenarios sorted by `scenario_key`.
    pub scenarios: Vec<ResolvedScenario>,
}

impl ResolvedPlan {
    /// Creates a new resolved plan and computes its hash.
    ///
    /// # Panics
    ///
    /// Panics if the plan cannot be serialized to canonical JSON.
    /// `PlanForHashing` is a closed derived-`Serialize` type with no
    /// failure mode, so this indicates a broken internal invariant.
    #[must_use]
    pub fn new(
        feature_fingerprint_hash: String,
        step_registry_hash: String,
        mut scenarios: Vec<ResolvedScenario>,
    ) -> Self {
        // Sort scenarios by scenario_key
        scenarios.sort_by(|a, b| a.scenario_key.cmp(&b.scenario_key));

        // Build temp struct for hashing (matches JSON structure)
        let for_hashing = PlanForHashing {
            header: PlanHeaderForHashing {
                npap_version: NPAP_VERSION,
                hash_contract_version: HASH_CONTRACT_VERSION.to_owned(),
                feature_fingerprint_hash: &feature_fingerprint_hash,
                step_registry_hash: &step_registry_hash,
            },
            scenarios: &scenarios,
        };

        let json = match canonical_json_encode(&for_hashing) {
            Ok(json) => json,
            Err(e) => panic!("plan should serialize: {e:?}"),
        };
        let resolved_plan_hash = blake3_256_lowerhex(json.as_bytes());

        let header = ResolvedPlanHeader {
            npap_version: NPAP_VERSION,
            hash_contract_version: HASH_CONTRACT_VERSION.to_owned(),
            feature_fingerprint_hash,
            step_registry_hash,
            resolved_plan_hash,
        };

        Self { header, scenarios }
    }
}

/// Helper struct for computing plan hash header (excludes `resolved_plan_hash`).
#[derive(Serialize)]
struct PlanHeaderForHashing<'a> {
    /// Protocol version echoed from [`NPAP_VERSION`].
    npap_version: u32,
    /// Hash contract echoed from [`HASH_CONTRACT_VERSION`].
    hash_contract_version: String,
    /// Fingerprint of the resolved feature files.
    feature_fingerprint_hash: &'a str,
    /// Hash of the registry used for resolution.
    step_registry_hash: &'a str,
}

/// Helper struct for computing plan hash.
#[derive(Serialize)]
struct PlanForHashing<'a> {
    /// Plan header entering the hash.
    header: PlanHeaderForHashing<'a>,
    /// Sorted scenarios entering the hash.
    scenarios: &'a [ResolvedScenario],
}

/// A resolved scenario with all steps mapped to bindings.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ResolvedScenario {
    /// Unique scenario identifier
    pub scenario_key: String,
    /// Path to feature file
    pub feature_path: String,
    /// Scenario name
    pub scenario_name: String,
    /// Resolved steps
    pub steps: Vec<PlannedStep>,
}

/// A planned step with binding and captured values per `GOLD_PLAN` §6.4.1.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PlannedStep {
    /// Effective step kind: "Given", "When", "Then" (after And/But resolution).
    pub effective_kind: String,
    /// Original step text from AST.
    pub step_text: String,
    /// Binding ID to dispatch.
    pub binding_id: String,
    /// Captured values from expression matching.
    pub captures: Vec<String>,
    /// `DocString` if present.
    pub docstring: Option<String>,
    /// `DataTable` if present (rows of cells).
    pub datatable: Option<Vec<Vec<String>>>,
    /// Hash of execution payload per `GOLD_PLAN` §6.5.
    pub payload_hash: String,
}

impl PlannedStep {
    /// Creates a new planned step and computes its payload hash per `GOLD_PLAN` §6.5.
    ///
    /// # Panics
    ///
    /// Panics if the payload cannot be serialized to canonical JSON.
    /// `ExecutionPayload` is a closed derived-`Serialize` type with no
    /// failure mode, so this indicates a broken internal invariant.
    #[must_use]
    pub fn new(
        effective_kind: String,
        step_text: String,
        binding_id: String,
        captures: Vec<String>,
        docstring: Option<String>,
        datatable: Option<Vec<Vec<String>>>,
    ) -> Self {
        let payload_hash = execution_payload_hash(
            &effective_kind,
            &step_text,
            &binding_id,
            &captures,
            docstring.as_deref(),
            datatable.as_deref(),
        );

        Self {
            effective_kind,
            step_text,
            binding_id,
            captures,
            docstring,
            datatable,
            payload_hash,
        }
    }
}

/// Execution payload structure for hashing per `GOLD_PLAN` §6.5.
/// All 6 fields are included in the hash for step identity.
#[derive(Serialize)]
struct ExecutionPayload<'a> {
    /// Effective kind after And/But resolution.
    effective_kind: &'a str,
    /// Original step text from AST.
    step_text: &'a str,
    /// Binding ID to dispatch.
    binding_id: &'a str,
    /// Captured parameter values.
    captures: &'a [String],
    /// `DocString` (explicit null if absent).
    docstring: Option<&'a str>,
    /// `DataTable` (explicit null if absent).
    datatable: Option<&'a [Vec<String>]>,
}

/// Computes the execution payload hash per `GOLD_PLAN` §6.5.
///
/// The hash covers the exact values a step carries. The plan and the dispatch boundary
/// ([`crate::evidence`]) both derive step identity through this one function.
///
/// # Panics
///
/// Panics if the payload cannot be serialized to canonical JSON.
/// `ExecutionPayload` is a closed derived-`Serialize` type with no
/// failure mode, so this indicates a broken internal invariant.
#[must_use]
pub fn execution_payload_hash(
    effective_kind: &str,
    step_text: &str,
    binding_id: &str,
    captures: &[String],
    docstring: Option<&str>,
    datatable: Option<&[Vec<String>]>,
) -> String {
    let payload = ExecutionPayload {
        effective_kind,
        step_text,
        binding_id,
        captures,
        docstring,
        datatable,
    };
    let json = match canonical_json_encode(&payload) {
        Ok(json) => json,
        Err(e) => panic!("payload should serialize: {e:?}"),
    };
    blake3_256_lowerhex(json.as_bytes())
}

/// Header section for run report per `GOLD_PLAN` §6.4.2.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RunReportHeader {
    /// Protocol version
    pub npap_version: u32,
    /// Hash contract identifier
    pub hash_contract_version: String,
    /// Echoed from plan
    pub feature_fingerprint_hash: String,
    /// Echoed from plan
    pub step_registry_hash: String,
    /// Echoed from plan
    pub resolved_plan_hash: String,
    /// Hash of this run report
    pub run_report_hash: String,
}

/// Run Report produced by adapter after execution per `GOLD_PLAN` §6.4.2.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RunReport {
    /// Header containing version and hash fields
    pub header: RunReportHeader,
    /// Scenario execution results sorted by `scenario_key`.
    pub scenarios: Vec<ScenarioResult>,
}

impl RunReport {
    /// Creates a new run report and computes its hash.
    ///
    /// # Panics
    ///
    /// Panics if the report cannot be serialized to canonical JSON.
    /// `ReportForHashing` is a closed derived-`Serialize` type with no
    /// failure mode, so this indicates a broken internal invariant.
    #[must_use]
    pub fn new(
        feature_fingerprint_hash: String,
        step_registry_hash: String,
        resolved_plan_hash: String,
        mut scenarios: Vec<ScenarioResult>,
    ) -> Self {
        // Sort scenarios by scenario_key
        scenarios.sort_by(|a, b| a.scenario_key.cmp(&b.scenario_key));

        let for_hashing = ReportForHashing {
            header: ReportHeaderForHashing {
                npap_version: NPAP_VERSION,
                hash_contract_version: HASH_CONTRACT_VERSION.to_owned(),
                feature_fingerprint_hash: &feature_fingerprint_hash,
                step_registry_hash: &step_registry_hash,
                resolved_plan_hash: &resolved_plan_hash,
            },
            scenarios: &scenarios,
        };

        let json = match canonical_json_encode(&for_hashing) {
            Ok(json) => json,
            Err(e) => panic!("report should serialize: {e:?}"),
        };
        let run_report_hash = blake3_256_lowerhex(json.as_bytes());

        let header = RunReportHeader {
            npap_version: NPAP_VERSION,
            hash_contract_version: HASH_CONTRACT_VERSION.to_owned(),
            feature_fingerprint_hash,
            step_registry_hash,
            resolved_plan_hash,
            run_report_hash,
        };

        Self { header, scenarios }
    }
}

/// Helper struct for computing report hash header (excludes `run_report_hash`).
#[derive(Serialize)]
struct ReportHeaderForHashing<'a> {
    /// Protocol version echoed from [`NPAP_VERSION`].
    npap_version: u32,
    /// Hash contract echoed from [`HASH_CONTRACT_VERSION`].
    hash_contract_version: String,
    /// Fingerprint of the executed feature files.
    feature_fingerprint_hash: &'a str,
    /// Hash of the registry used for execution.
    step_registry_hash: &'a str,
    /// Hash of the executed plan.
    resolved_plan_hash: &'a str,
}

/// Helper struct for computing report hash.
#[derive(Serialize)]
struct ReportForHashing<'a> {
    /// Report header entering the hash.
    header: ReportHeaderForHashing<'a>,
    /// Sorted scenario results entering the hash.
    scenarios: &'a [ScenarioResult],
}

/// Result of executing a single scenario.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ScenarioResult {
    /// Scenario key
    pub scenario_key: String,
    /// Overall scenario status
    pub status: ScenarioStatus,
    /// Per-step results
    pub steps: Vec<StepResult>,
}

/// Scenario execution status.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ScenarioStatus {
    /// All steps passed
    Passed,
    /// At least one step failed
    Failed,
    /// Scenario was skipped
    Skipped,
}

/// Result of executing a single step per `GOLD_PLAN` §6.4.2.
/// Contains both planned and executed values for verify comparison per §7.4.2.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct StepResult {
    /// Binding ID from the resolved plan
    pub planned_binding_id: String,
    /// Binding ID that was actually executed
    pub executed_binding_id: String,
    /// Payload hash from the resolved plan
    pub planned_payload_hash: String,
    /// Hash of actual execution payload
    pub executed_payload_hash: String,
    /// Impl hash at time of execution
    pub executed_impl_hash: String,
    /// Step execution status
    pub status: StepStatus,
    /// Error message if failed (optional extension)
    pub error_message: Option<String>,
}

/// Step execution status.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum StepStatus {
    /// Step passed
    Passed,
    /// Step failed
    Failed,
    /// Step was skipped
    Skipped,
}

/// Certification artifact for baseline/candidate comparison.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Certification {
    /// Identity fields (used for strict equality check)
    pub identity: CertificationIdentity,
    /// Metadata fields (informational only)
    pub metadata: CertificationMetadata,
}

/// Identity fields that must match exactly for verification per `GOLD_PLAN` §7.3.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CertificationIdentity {
    /// Hash contract version (encoding + hashing rules)
    pub hash_contract_version: String,
    /// Hash of feature files
    pub feature_fingerprint_hash: String,
    /// Hash of step registry
    pub step_registry_hash: String,
    /// Hash of resolved plan
    pub resolved_plan_hash: String,
}

/// Informational metadata about certification.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CertificationMetadata {
    /// When certification was created
    pub timestamp: String,
    /// Namako version that created it
    pub namako_version: String,
    /// NPAP protocol version
    pub npap_version: u32,
    /// Hash of run report (informational, not part of identity comparison)
    pub run_report_hash: String,
}

// ============================================================================
// Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    // -------------------------------------------------------------------------
    // String Normalization Tests
    // -------------------------------------------------------------------------

    #[test]
    fn normalize_string_nfc() {
        // é can be represented as single char (U+00E9) or e + combining acute (U+0065 U+0301)
        // NFC should normalize to single char form
        let decomposed = "e\u{0301}"; // e + combining acute
        let composed = "é"; // precomposed

        assert_eq!(normalize_string(decomposed), composed);
        assert_eq!(normalize_string(composed), composed);
    }

    #[test]
    fn normalize_string_crlf() {
        assert_eq!(normalize_string("a\r\nb"), "a\nb");
        assert_eq!(normalize_string("a\rb"), "a\nb");
        assert_eq!(normalize_string("a\nb"), "a\nb");
        assert_eq!(normalize_string("a\r\n\r\nb"), "a\n\nb");
    }

    #[test]
    fn normalize_string_mixed() {
        // Both NFC and newline normalization
        let input = "café\r\ntest\re\u{0301}";
        let expected = "café\ntest\né";
        assert_eq!(normalize_string(input), expected);
    }

    // -------------------------------------------------------------------------
    // Canonical JSON Tests
    // -------------------------------------------------------------------------

    #[test]
    fn canonical_json_key_ordering() {
        let value = json!({"z": 1, "a": 2, "m": 3});
        let Some(encoded) = canonical_json_encode(&value).ok() else {
            panic!("canonical_json_encode should succeed");
        };
        assert_eq!(encoded, r#"{"a":2,"m":3,"z":1}"#);
    }

    #[test]
    fn canonical_json_nested_ordering() {
        let value = json!({
            "z": {"b": 1, "a": 2},
            "a": {"d": 3, "c": 4}
        });
        let Some(encoded) = canonical_json_encode(&value).ok() else {
            panic!("canonical_json_encode should succeed");
        };
        assert_eq!(encoded, r#"{"a":{"c":4,"d":3},"z":{"a":2,"b":1}}"#);
    }

    #[test]
    fn canonical_json_explicit_null() {
        let value = json!({"a": null, "b": 1});
        let Some(encoded) = canonical_json_encode(&value).ok() else {
            panic!("canonical_json_encode should succeed");
        };
        assert_eq!(encoded, r#"{"a":null,"b":1}"#);
    }

    #[test]
    fn canonical_json_array_preserves_order() {
        let value = json!([3, 1, 2]);
        let Some(encoded) = canonical_json_encode(&value).ok() else {
            panic!("canonical_json_encode should succeed");
        };
        assert_eq!(encoded, "[3,1,2]");
    }

    #[test]
    fn canonical_json_integers() {
        let value = json!({"int": 42, "neg": -10, "zero": 0});
        let Some(encoded) = canonical_json_encode(&value).ok() else {
            panic!("canonical_json_encode should succeed");
        };
        // Keys sorted: "int", "neg", "zero"
        assert_eq!(encoded, r#"{"int":42,"neg":-10,"zero":0}"#);
    }

    // -------------------------------------------------------------------------
    // BLAKE3 Hashing Tests
    // -------------------------------------------------------------------------

    #[test]
    fn blake3_output_format() {
        let hash = blake3_256_lowerhex(b"test");
        assert_eq!(hash.len(), 64, "hash should be 64 hex chars");
        assert!(hash.chars().all(|c| c.is_ascii_hexdigit()));
        assert!(hash.chars().all(|c| !c.is_ascii_uppercase()));
    }

    #[test]
    fn blake3_deterministic() {
        let h1 = blake3_256_lowerhex(b"hello world");
        let h2 = blake3_256_lowerhex(b"hello world");
        assert_eq!(h1, h2);
    }

    #[test]
    fn blake3_different_inputs() {
        let h1 = blake3_256_lowerhex(b"hello");
        let h2 = blake3_256_lowerhex(b"world");
        assert_ne!(h1, h2);
    }

    // -------------------------------------------------------------------------
    // Binding ID Tests
    // -------------------------------------------------------------------------

    #[test]
    fn generate_binding_id_format() {
        let id = generate_binding_id("Given", "a server is running");
        assert_eq!(id.len(), 64);
        assert!(id.chars().all(|c| c.is_ascii_hexdigit()));
    }

    #[test]
    fn generate_binding_id_deterministic() {
        let id1 = generate_binding_id("When", "a client connects");
        let id2 = generate_binding_id("When", "a client connects");
        assert_eq!(id1, id2);
    }

    #[test]
    fn generate_binding_id_different_kinds() {
        let given = generate_binding_id("Given", "something happens");
        let when = generate_binding_id("When", "something happens");
        assert_ne!(given, when, "different kinds should produce different IDs");
    }

    #[test]
    fn generate_binding_id_normalized() {
        // Same expression with different line endings should produce same ID
        let id1 = generate_binding_id("Given", "a\ntest");
        let id2 = generate_binding_id("Given", "a\r\ntest");
        assert_eq!(id1, id2);
    }

    // -------------------------------------------------------------------------
    // Feature Fingerprint Tests
    // -------------------------------------------------------------------------

    #[test]
    fn feature_fingerprint_deterministic() {
        let files = vec![("a.feature", "Feature: A"), ("b.feature", "Feature: B")];
        let h1 = compute_feature_fingerprint(files.clone().into_iter());
        let h2 = compute_feature_fingerprint(files.into_iter());
        assert_eq!(h1, h2);
    }

    #[test]
    fn feature_fingerprint_order_independent() {
        // Files should be sorted by path, so order of input shouldn't matter
        let files1 = vec![("b.feature", "Feature: B"), ("a.feature", "Feature: A")];
        let files2 = vec![("a.feature", "Feature: A"), ("b.feature", "Feature: B")];
        let h1 = compute_feature_fingerprint(files1.into_iter());
        let h2 = compute_feature_fingerprint(files2.into_iter());
        assert_eq!(h1, h2);
    }

    #[test]
    fn feature_fingerprint_content_sensitive() {
        let files1 = vec![("a.feature", "Feature: A")];
        let files2 = vec![("a.feature", "Feature: B")];
        let h1 = compute_feature_fingerprint(files1.into_iter());
        let h2 = compute_feature_fingerprint(files2.into_iter());
        assert_ne!(h1, h2);
    }

    // -------------------------------------------------------------------------
    // Scenario Key Tests
    // -------------------------------------------------------------------------

    #[test]
    #[expect(
        deprecated,
        reason = "tests cover the deprecated v1 line-key path still used without the npap feature"
    )]
    fn scenario_key_derives() {
        let key = derive_scenario_key("specs/features/smoke/test.feature", 42);
        assert_eq!(key, "specs/features/smoke/test.feature:L42");
    }

    #[test]
    #[expect(
        deprecated,
        reason = "tests cover the deprecated v1 line-key path still used without the npap feature"
    )]
    fn derive_scenario_key_path_normalization() {
        // Backslashes should be converted
        let key_backslashes = derive_scenario_key("specs\\features\\test.feature", 10);
        assert_eq!(key_backslashes, "specs/features/test.feature:L10");

        // Leading ./ should be removed
        let key_dot_prefix = derive_scenario_key("./specs/test.feature", 5);
        assert_eq!(key_dot_prefix, "specs/test.feature:L5");
    }

    #[test]
    #[expect(
        deprecated,
        reason = "tests cover the deprecated v1 line-key path still used without the npap feature"
    )]
    fn scenario_outline_key_derives() {
        let key = derive_scenario_outline_key("specs/auth/login.feature", 15, 0, 2);
        assert_eq!(key, "specs/auth/login.feature:L15:E0:R2");
    }

    // -------------------------------------------------------------------------
    // Golden Fixture Tests (per TODO.md Step 2)
    // -------------------------------------------------------------------------

    #[test]
    fn golden_unicode_korean() {
        // Korean text should normalize consistently
        let input = "한글 테스트";
        let normalized = normalize_string(input);
        assert_eq!(normalized, input); // Already NFC
    }

    #[test]
    fn golden_unicode_emoji() {
        // Emoji with variation selector
        let input = "test ❤️ emoji";
        let normalized = normalize_string(input);
        // Should preserve the emoji
        assert!(normalized.contains('❤'));
    }

    #[test]
    fn golden_complex_nfc() {
        // Ω can be Greek capital omega (U+03A9) or Ohm sign (U+2126)
        // NFC normalizes Ohm sign to Greek omega
        let ohm = "\u{2126}"; // Ohm sign
        let omega = "\u{03A9}"; // Greek capital omega
        assert_eq!(normalize_string(ohm), omega);
    }

    #[test]
    fn golden_mixed_newlines() {
        let input = "line1\r\nline2\rline3\nline4";
        let expected = "line1\nline2\nline3\nline4";
        assert_eq!(normalize_string(input), expected);
    }

    #[test]
    fn golden_json_unicode_keys() {
        let value = json!({"日本語": 1, "abc": 2});
        let Some(encoded) = canonical_json_encode(&value).ok() else {
            panic!("canonical_json_encode should succeed");
        };
        // ASCII sorts before CJK in Unicode code point order
        assert_eq!(encoded, r#"{"abc":2,"日本語":1}"#);
    }

    #[test]
    fn golden_binding_id_known_value() {
        // This is a golden fixture - the hash should never change
        let id = generate_binding_id("Given", "a server is running");
        // If this test fails, it means the hashing algorithm changed
        // Update this expected value only if intentionally changing the scheme
        assert_eq!(
            id,
            "479972f440a609dcdd70639c3820df553b4b7d0a47b563234a5bab31b4089f6d"
        );
    }

    #[test]
    fn golden_empty_string() {
        let normalized = normalize_string("");
        assert_eq!(normalized, "");

        let hash = blake3_256_lowerhex(b"");
        assert_eq!(hash.len(), 64);
    }

    #[test]
    fn golden_whitespace_preserved() {
        // Whitespace should be preserved (v1 does not collapse)
        let input = "a   b\t\tc";
        let normalized = normalize_string(input);
        assert_eq!(normalized, input);
    }

    // -------------------------------------------------------------------------
    // NPAP Type Struct Tests
    // -------------------------------------------------------------------------

    #[test]
    fn semantic_binding_serialization() {
        let binding = SemanticBinding {
            binding_id: "abc123".to_owned(),
            kind: "Given".to_owned(),
            expression: "a server is running".to_owned(),
            signature: BindingSignature {
                captures_arity: 0,
                accepts_docstring: false,
                accepts_datatable: false,
            },
            impl_hash: "def456".to_owned(),
            source_symbol: None,
        };

        let Some(json) = canonical_json_encode(&binding).ok() else {
            panic!("binding should serialize");
        };
        assert!(json.contains("\"binding_id\":\"abc123\""));
        assert!(json.contains("\"kind\":\"Given\""));
    }

    #[test]
    fn semantic_registry_hash_deterministic() {
        let bindings = vec![
            SemanticBinding {
                binding_id: "bbb".to_owned(),
                kind: "When".to_owned(),
                expression: "test".to_owned(),
                signature: BindingSignature {
                    captures_arity: 0,
                    accepts_docstring: false,
                    accepts_datatable: false,
                },
                impl_hash: "hash1".to_owned(),
                source_symbol: None,
            },
            SemanticBinding {
                binding_id: "aaa".to_owned(),
                kind: "Given".to_owned(),
                expression: "another".to_owned(),
                signature: BindingSignature {
                    captures_arity: 1,
                    accepts_docstring: true,
                    accepts_datatable: false,
                },
                impl_hash: "hash2".to_owned(),
                source_symbol: None,
            },
        ];

        let registry1 = SemanticStepRegistry::new(bindings.clone());
        let registry2 = SemanticStepRegistry::new(bindings);

        assert_eq!(registry1.step_registry_hash, registry2.step_registry_hash);
        assert_eq!(registry1.step_registry_hash.len(), 64);

        // Bindings should be sorted by binding_id
        assert_eq!(registry1.bindings[0].binding_id, "aaa");
        assert_eq!(registry1.bindings[1].binding_id, "bbb");
    }

    #[test]
    fn planned_step_payload_hash() {
        let step1 = PlannedStep::new(
            "Given".to_owned(),
            "some step text".to_owned(),
            "binding123".to_owned(),
            vec!["capture1".to_owned()],
            None,
            None,
        );

        let step2 = PlannedStep::new(
            "Given".to_owned(),
            "some step text".to_owned(),
            "binding123".to_owned(),
            vec!["capture1".to_owned()],
            None,
            None,
        );

        assert_eq!(step1.payload_hash, step2.payload_hash);
        assert_eq!(step1.payload_hash.len(), 64);
    }

    #[test]
    fn planned_step_payload_hash_with_docstring() {
        let step_without = PlannedStep::new(
            "Given".to_owned(),
            "text".to_owned(),
            "binding123".to_owned(),
            vec![],
            None,
            None,
        );

        let step_with = PlannedStep::new(
            "Given".to_owned(),
            "text".to_owned(),
            "binding123".to_owned(),
            vec![],
            Some("docstring content".to_owned()),
            None,
        );

        assert_ne!(step_without.payload_hash, step_with.payload_hash);
    }

    #[test]
    fn resolved_plan_hash_deterministic() {
        let scenarios = vec![
            ResolvedScenario {
                scenario_key: "z:L10".to_owned(),
                feature_path: "z.feature".to_owned(),
                scenario_name: "Z test".to_owned(),
                steps: vec![],
            },
            ResolvedScenario {
                scenario_key: "a:L5".to_owned(),
                feature_path: "a.feature".to_owned(),
                scenario_name: "A test".to_owned(),
                steps: vec![],
            },
        ];

        let plan1 = ResolvedPlan::new(
            "ff_hash".to_owned(),
            "sr_hash".to_owned(),
            scenarios.clone(),
        );
        let plan2 = ResolvedPlan::new("ff_hash".to_owned(), "sr_hash".to_owned(), scenarios);

        assert_eq!(
            plan1.header.resolved_plan_hash,
            plan2.header.resolved_plan_hash
        );
        assert_eq!(plan1.header.resolved_plan_hash.len(), 64);

        // Scenarios should be sorted by scenario_key
        assert_eq!(plan1.scenarios[0].scenario_key, "a:L5");
        assert_eq!(plan1.scenarios[1].scenario_key, "z:L10");
    }

    #[test]
    fn run_report_hash() {
        let results = vec![ScenarioResult {
            scenario_key: "test:L1".to_owned(),
            status: ScenarioStatus::Passed,
            steps: vec![],
        }];

        let report = RunReport::new(
            "ff_hash".to_owned(),
            "sr_hash".to_owned(),
            "rp_hash".to_owned(),
            results,
        );

        assert_eq!(report.header.run_report_hash.len(), 64);
        assert_eq!(report.header.npap_version, NPAP_VERSION);
    }

    #[test]
    fn scenario_status_serialization() {
        use serde_json::to_string;

        let Some(passed_json) = to_string(&ScenarioStatus::Passed).ok() else {
            panic!("status should serialize");
        };
        assert_eq!(passed_json, "\"passed\"");
        let Some(failed_json) = to_string(&ScenarioStatus::Failed).ok() else {
            panic!("status should serialize");
        };
        assert_eq!(failed_json, "\"failed\"");
        let Some(skipped_json) = to_string(&ScenarioStatus::Skipped).ok() else {
            panic!("status should serialize");
        };
        assert_eq!(skipped_json, "\"skipped\"");
    }

    #[test]
    fn step_status_serialization() {
        use serde_json::to_string;

        let Some(passed_json) = to_string(&StepStatus::Passed).ok() else {
            panic!("status should serialize");
        };
        assert_eq!(passed_json, "\"passed\"");
        let Some(failed_json) = to_string(&StepStatus::Failed).ok() else {
            panic!("status should serialize");
        };
        assert_eq!(failed_json, "\"failed\"");
        let Some(skipped_json) = to_string(&StepStatus::Skipped).ok() else {
            panic!("status should serialize");
        };
        assert_eq!(skipped_json, "\"skipped\"");
    }

    #[test]
    fn certification_roundtrip() {
        let cert = Certification {
            identity: CertificationIdentity {
                hash_contract_version: HASH_CONTRACT_VERSION.to_owned(),
                feature_fingerprint_hash: "ff".to_owned(),
                step_registry_hash: "sr".to_owned(),
                resolved_plan_hash: "rp".to_owned(),
            },
            metadata: CertificationMetadata {
                timestamp: "2025-01-16T00:00:00Z".to_owned(),
                namako_version: "0.1.0".to_owned(),
                npap_version: NPAP_VERSION,
                run_report_hash: "rr".to_owned(),
            },
        };

        let Some(json) = serde_json::to_string(&cert).ok() else {
            panic!("certification should serialize");
        };
        let parsed: Certification = match serde_json::from_str(&json) {
            Ok(parsed) => parsed,
            Err(e) => panic!("certification should deserialize: {e}"),
        };

        assert_eq!(cert, parsed);
    }
}
