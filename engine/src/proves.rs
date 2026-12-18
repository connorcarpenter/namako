//! Test-claims declaration (Whetstone tool 1, `nydus-lxp`).
//!
//! A test declares which behavior clauses it proves, so a reviewer can
//! delete a test with confidence and find a promise no test proves:
//!
//! - Rust tests: `#[namako_engine::proves("repo.area.1", "repo.area.2")]`
//!   registers `(test, clause)` pairs in an [`inventory`] listing. A test
//!   binary prints its registered claims when invoked with
//!   `--namako-claims`: an init-time hook in this module reads its own
//!   argv before libtest does, prints the claims as a JSON array, and
//!   exits 0. Without the flag the hook does nothing.
//! - Gherkin scenarios: `@proves-<id>` tags on a Scenario, Rule, or
//!   Feature; many-to-many, unioned down the nesting (a Feature or Rule
//!   tag claims for every scenario under it). Kept out of the
//!   step-registry hash, like `test_priorities`, so a claim never churns
//!   scenario certificates.
//!
//! A clause id is a heading anchor `<repo>.<area>.<n>` in a repo's spec
//! Markdown (the files its `AGENTS.md` names). [`defined_clauses`]
//! extracts the ids one set of spec files defines; [`validate_proves_ids`]
//! refuses any claim no given spec defines, naming the id and its
//! claimant. Validation is repo-local: an id validates only against the
//! specs given to that run. Cross-repo id discovery is not wanted in v1
//! (see the crate README, "Removed / not wanted").
//!
//! The NPAP adapter manifest carries both surfaces as
//! [`SemanticStepRegistry::test_proves`](crate::npap::SemanticStepRegistry).
//!
//! The claims hook is Linux-only (`.init_array`); the Kingdom runs Linux.

#[cfg(feature = "macros")]
use std::io::Write as _;

use std::collections::{BTreeMap, BTreeSet};
#[cfg(feature = "macros")]
use std::{fs, io, process};

use serde::{Deserialize, Serialize};

/// One manifest entry: a test id and the clause ids it claims to prove.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TestProvesEntry {
    /// Stable test identifier (Rust full module path, or
    /// `"<feature name>::<scenario name>"` for a Gherkin scenario).
    pub test_id: String,
    /// Clause ids (`<repo>.<area>.<n>`) this test claims to prove, sorted.
    pub clauses: Vec<String>,
}

/// Tag prefix introducing a proves declaration. In source the tag is
/// written `@proves-<id>`; the gherkin parser stores tags without the
/// leading `@`, so both forms are accepted here.
pub const PROVES_TAG_PREFIX: &str = "proves-";

/// The typed argv flag a test binary answers with its claims dump.
/// Clerc invokes test binaries with this argument; libtest never sees
/// it because the init-time hook exits first.
pub const CLAIMS_FLAG: &str = "--namako-claims";

/// Whether `s` has the clause-id shape `<repo>.<area>.<n>`.
///
/// Segments are non-empty `[A-Za-z0-9_-]`; the last segment is all
/// digits. Shape only: whether a spec defines the id is
/// [`validate_proves_ids`]'s question.
#[must_use]
pub fn is_clause_id(s: &str) -> bool {
    fn segment_ok(segment: &str) -> bool {
        !segment.is_empty()
            && segment
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    }
    let mut parts = s.split('.');
    let (Some(repo), Some(area), Some(n), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return false;
    };
    segment_ok(repo) && segment_ok(area) && !n.is_empty() && n.chars().all(|c| c.is_ascii_digit())
}

/// Clauses declared by one tag list, sorted and deduplicated.
///
/// # Errors
///
/// Returns `Err` naming the tag when a `@proves-*` tag carries a
/// malformed clause id.
fn declared_clauses(tags: &[String]) -> Result<Vec<String>, String> {
    let mut clauses = BTreeSet::new();
    for tag in tags {
        let bare = tag.strip_prefix('@').unwrap_or(tag);
        if let Some(id) = bare.strip_prefix(PROVES_TAG_PREFIX) {
            if !is_clause_id(id) {
                return Err(format!(
                    "{tag}: malformed clause id `{id}`: expected <repo>.<area>.<n>"
                ));
            }
            clauses.insert(id.to_owned());
        }
    }
    Ok(clauses.into_iter().collect())
}

/// Whether one stored tag declares a proves claim.
fn is_proves_tag(tag: &str) -> bool {
    tag.strip_prefix('@')
        .unwrap_or(tag)
        .starts_with(PROVES_TAG_PREFIX)
}

/// Validate every `@proves-*` tag in a feature source, at feature, rule,
/// and scenario scope. This is the lint gate for scenario tags.
///
/// # Errors
///
/// Returns `Err` when the source does not parse, a clause id is
/// malformed, or a proves tag sits on an Examples block.
pub fn validate_source(source: &str) -> Result<(), String> {
    let feature = gherkin::Feature::parse(source, gherkin::GherkinEnv::default())
        .map_err(|e| format!("feature does not parse: {e}"))?;
    validate_feature(&feature)
}

/// Validate every `@proves-*` tag in a parsed feature.
///
/// # Errors
///
/// Returns `Err` on a malformed clause id or a proves tag on an
/// Examples block.
pub fn validate_feature(feature: &gherkin::Feature) -> Result<(), String> {
    declared_clauses(&feature.tags)?;
    for scenario in &feature.scenarios {
        validate_scenario(scenario)?;
    }
    for rule in &feature.rules {
        declared_clauses(&rule.tags)?;
        for scenario in &rule.scenarios {
            validate_scenario(scenario)?;
        }
    }
    Ok(())
}

/// Validate one scenario's proves tags (see [`validate_feature`]).
fn validate_scenario(scenario: &gherkin::Scenario) -> Result<(), String> {
    declared_clauses(&scenario.tags)?;
    for examples in &scenario.examples {
        // Proves is per-test; an Examples block is not a test. Refuse
        // loudly instead of validating a tag resolution would ignore.
        if let Some(tag) = examples.tags.iter().find(|t| is_proves_tag(t)) {
            return Err(format!(
                "{tag}: proves tags are not allowed on Examples; \
                 put @proves-* on the Scenario, Rule, or Feature"
            ));
        }
    }
    Ok(())
}

/// [`declared_clauses`] for callers that already validated the feature.
///
/// # Panics
///
/// Panics on a malformed clause id.
fn declared_or_panic(tags: &[String]) -> Vec<String> {
    match declared_clauses(tags) {
        Ok(clauses) => clauses,
        Err(e) => panic!("validate_feature first: {e}"),
    }
}

/// Claims of every scenario in a feature: the union of feature, rule,
/// and scenario `@proves-*` tags. Scenarios claiming nothing are absent
/// (absence is the claim of nothing, not an error).
///
/// # Panics
///
/// Panics on a malformed clause id; call [`validate_feature`] first
/// when the source is untrusted.
#[must_use]
pub fn scenario_claims(feature: &gherkin::Feature) -> Vec<TestProvesEntry> {
    let feature_clauses = declared_or_panic(&feature.tags);
    let mut entries = Vec::new();
    let mut collect = |scenario: &gherkin::Scenario, rule_clauses: &[String]| {
        let mut clauses: BTreeSet<String> = feature_clauses.iter().cloned().collect();
        clauses.extend(rule_clauses.iter().cloned());
        clauses.extend(declared_or_panic(&scenario.tags));
        if !clauses.is_empty() {
            entries.push(TestProvesEntry {
                test_id: format!("{}::{}", feature.name, scenario.name),
                clauses: clauses.into_iter().collect(),
            });
        }
    };
    for scenario in &feature.scenarios {
        collect(scenario, &[]);
    }
    for rule in &feature.rules {
        let rule_clauses = declared_or_panic(&rule.tags);
        for scenario in &rule.scenarios {
            collect(scenario, &rule_clauses);
        }
    }
    entries
}

/// Clause ids defined by a set of spec Markdown sources.
///
/// A clause is defined by a heading anchor: a Markdown heading line
/// (`#` …) whose text carries the id as a token, for example
/// `## glot.seat-resolve.3`.
#[must_use]
pub fn defined_clauses(sources: &[&str]) -> BTreeSet<String> {
    let mut defined = BTreeSet::new();
    for source in sources {
        for line in source.lines() {
            let Some(heading) = line.trim_start().strip_prefix('#') else {
                continue;
            };
            for token in heading.split(|c: char| c.is_whitespace() || "#:[]()`*<>|".contains(c)) {
                if is_clause_id(token) {
                    defined.insert(token.to_owned());
                }
            }
        }
    }
    defined
}

/// Refuse every claimed clause id that no given spec defines.
///
/// # Errors
///
/// Returns `Err` listing each undefined id with its claimant test id,
/// sorted: a typo in a `proves` claim must refuse by name, never pass
/// silently.
pub fn validate_proves_ids(
    defined: &BTreeSet<String>,
    entries: &[TestProvesEntry],
) -> Result<(), String> {
    let mut undefined: Vec<String> = Vec::new();
    for entry in entries {
        for clause in &entry.clauses {
            if !defined.contains(clause) {
                undefined.push(format!("{clause} (claimed by {})", entry.test_id));
            }
        }
    }
    if undefined.is_empty() {
        Ok(())
    } else {
        undefined.sort();
        Err(format!(
            "undefined proves clause id(s): {}",
            undefined.join("; ")
        ))
    }
}

/// One `#[namako_engine::proves(...)]` registration.
#[cfg(feature = "macros")]
#[derive(Debug)]
pub struct Registration {
    /// Full module path of the annotated function (`module::function`, the
    /// libtest `--list` form).
    pub test_id: &'static str,
    /// Clause ids the test claims to prove.
    pub clauses: &'static [&'static str],
}

#[cfg(feature = "macros")]
inventory::collect!(Registration);

/// Every registered Rust claim, merged per test id and sorted: the
/// claims listing a test binary prints without running any test.
/// Multiple `#[proves(...)]` attributes on one test union their clauses.
#[cfg(feature = "macros")]
#[must_use]
pub fn registered_claims() -> Vec<TestProvesEntry> {
    let mut by_test: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    for registration in inventory::iter::<Registration> {
        by_test
            .entry(registration.test_id)
            .or_default()
            .extend(registration.clauses.iter().copied());
    }
    by_test
        .into_iter()
        .map(|(test_id, clauses)| TestProvesEntry {
            test_id: test_id.to_owned(),
            clauses: clauses.into_iter().map(ToOwned::to_owned).collect(),
        })
        .collect()
}

/// Escape one string into JSON string-body form (no surrounding quotes).
#[cfg(feature = "macros")]
#[expect(
    clippy::format_push_string,
    reason = "init-time hook builds one small dump; allocation is irrelevant"
)]
fn escape_json_into(out: &mut String, value: &str) {
    for ch in value.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() => {
                out.push_str(&format!("\\u{:04x}", u32::from(c)));
            }
            c => out.push(c),
        }
    }
}

/// The claims-dump hook: if this process was invoked with
/// [`CLAIMS_FLAG`], print the registered proves claims as a JSON array
/// to stdout and exit 0. Runs from `.init_array`, before `main` and
/// before libtest parses argv, so libtest never sees the flag.
///
/// Referenced by an anchor static in every `#[proves(...)]` expansion
/// so the linker keeps this object (and the inventory listing) in
/// binaries that carry claims but call no engine API.
///
/// # Panics
///
/// Does not panic by construction: unreadable argv simply means no
/// claims dump and the process continues normally.
#[cfg(feature = "macros")]
#[doc(hidden)]
#[expect(
    clippy::exit,
    reason = "the claims dump must exit before libtest parses argv"
)]
pub extern "C" fn claims_hook() {
    let Ok(cmdline) = fs::read("/proc/self/cmdline") else {
        return;
    };
    let flagged = cmdline
        .split(|b| *b == 0)
        .any(|arg| arg == CLAIMS_FLAG.as_bytes());
    if !flagged {
        return;
    }

    let mut out = String::from("[");
    for (i, entry) in registered_claims().iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str("{\"test_id\":\"");
        escape_json_into(&mut out, &entry.test_id);
        out.push_str("\",\"clauses\":[");
        for (j, clause) in entry.clauses.iter().enumerate() {
            if j > 0 {
                out.push(',');
            }
            out.push('"');
            escape_json_into(&mut out, clause);
            out.push('"');
        }
        out.push_str("]}");
    }
    out.push_str("]\n");

    let mut stdout = io::stdout().lock();
    // On a failed write, fall through to the normal entry point: the
    // process then fails loudly on the unknown flag instead of exiting
    // 0 with a partial dump.
    if stdout.write_all(out.as_bytes()).is_ok() && stdout.flush().is_ok() {
        process::exit(0);
    }
}

/// Install [`claims_hook`] before `main` on Linux.
// SAFETY: the hook only observes this process's own argv and stdout; it
// exits only after a complete claims dump is written, and otherwise
// returns so the normal entry point runs. It calls no other process
// state and touches no memory unsafely.
#[cfg(feature = "macros")]
#[used]
#[cfg_attr(target_os = "linux", unsafe(link_section = ".init_array"))]
#[expect(
    unsafe_code,
    reason = "the claims hook must run from .init_array before main so libtest never sees --namako-claims"
)]
static NAMAKO_PROVES_HOOK: extern "C" fn() = claims_hook;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clause_id_shape() {
        assert!(is_clause_id("fx.a.1"));
        assert!(is_clause_id("glot.seat-resolve.3"));
        assert!(is_clause_id("cyberlith_bots.a-b.42"));
        assert!(!is_clause_id("fx.a"));
        assert!(!is_clause_id("fx.a.1.2"));
        assert!(!is_clause_id("fx..1"));
        assert!(!is_clause_id("fx.a.x"));
        assert!(!is_clause_id("fx.a."));
        assert!(!is_clause_id(".a.1"));
    }

    #[test]
    fn defined_clauses_from_headings() {
        let defined = defined_clauses(&[
            "# fx spec\n\n## fx.a.1\n\nBody.\n\n### fx.b.2 — other words\n",
            "fx.a.9 in prose is not a heading.\n",
        ]);
        assert!(defined.contains("fx.a.1"));
        assert!(defined.contains("fx.b.2"));
        assert!(!defined.contains("fx.a.9"));
    }

    #[test]
    fn undefined_claim_refused_by_name() {
        let defined = defined_clauses(&["## fx.a.1\n"]);
        let entries = vec![TestProvesEntry {
            test_id: "some::test".to_owned(),
            clauses: vec!["fx.a.1".to_owned(), "fx.a.9".to_owned()],
        }];
        let err = validate_proves_ids(&defined, &entries).expect_err("fx.a.9 refuses");
        assert!(err.contains("fx.a.9"), "names the id: {err}");
        assert!(err.contains("some::test"), "names the claimant: {err}");
    }
}
