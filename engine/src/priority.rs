//! Test-priority declaration (rollout step 1 of `plan/TEST_PRIORITY.md`).
//!
//! A test declares its scheduling priority so a later selection step can
//! defer `low` tests without running them:
//!
//! - Rust tests: `#[namako_engine::priority(high | normal | low)]` registers
//!   the declaration in an [`inventory`] listing the test binary can print.
//!   Unregistered tests are [`Level::Normal`] by absence.
//! - Gherkin scenarios: `@priority-high`, `@priority-normal`, `@priority-low`
//!   tags, innermost-wins (scenario > rule > feature). An unknown
//!   `@priority-*` tag is a lint error, never a silent normal.
//!
//! The adapter manifest carries both as
//! [`SemanticStepRegistry::test_priorities`](crate::npap::SemanticStepRegistry),
//! excluded from the registry hash like `custom_parameters`.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

/// Scheduling priority declared for one test.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    /// Runs in the ordinary selection.
    High,
    /// Runs in the ordinary selection (the default).
    #[default]
    Normal,
    /// Deferred by a later selection step; still never silently dropped.
    Low,
}

impl FromStr for Level {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "high" => Ok(Self::High),
            "normal" => Ok(Self::Normal),
            "low" => Ok(Self::Low),
            other => Err(format!(
                "unknown priority `{other}`: expected `high`, `normal`, or `low`"
            )),
        }
    }
}

impl fmt::Display for Level {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::High => "high",
            Self::Normal => "normal",
            Self::Low => "low",
        })
    }
}

/// One manifest entry: a test id and its declared priority.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TestPriorityEntry {
    /// Stable test identifier (Rust full module path, or
    /// `"<feature name>::<scenario name>"` for a Gherkin scenario).
    pub test_id: String,
    /// Declared priority.
    pub priority: Level,
}

/// Tag prefix introducing a priority declaration. In source the tag is
/// written `@priority-<name>`; the gherkin parser stores tags without the
/// leading `@`, so both forms are accepted here.
pub const PRIORITY_TAG_PREFIX: &str = "priority-";

/// Priority declared by one tag list, innermost scope only.
///
/// Returns `Err` on an unknown `@priority-*` tag: a typo must fail lint
/// loudly instead of silently scheduling as normal.
fn declared_priority(tags: &[String]) -> Result<Option<Level>, String> {
    let mut declared = None;
    for tag in tags {
        let bare = tag.strip_prefix('@').unwrap_or(tag);
        if let Some(name) = bare.strip_prefix(PRIORITY_TAG_PREFIX) {
            let priority = Level::from_str(name).map_err(|e| format!("{tag}: {e}"))?;
            match declared {
                Some(existing) if existing != priority => {
                    return Err(format!("{tag}: conflicting priority tags in one scope"));
                }
                _ => declared = Some(priority),
            }
        }
    }
    Ok(declared)
}

/// Whether one stored tag declares a priority.
fn is_priority_tag(tag: &str) -> bool {
    tag.strip_prefix('@')
        .unwrap_or(tag)
        .starts_with(PRIORITY_TAG_PREFIX)
}

/// Validate every `@priority-*` tag in a feature source, at feature, rule,
/// scenario, and examples scope. This is the lint gate for scenario tags.
///
/// # Errors
///
/// Returns `Err` when the source does not parse, a priority name is
/// unknown, tags conflict in one scope, or a priority tag sits on an
/// Examples block.
pub fn validate_source(source: &str) -> Result<(), String> {
    let feature = gherkin::Feature::parse(source, gherkin::GherkinEnv::default())
        .map_err(|e| format!("feature does not parse: {e}"))?;
    validate_feature(&feature)
}

/// Validate every `@priority-*` tag in a parsed feature.
///
/// # Errors
///
/// Returns `Err` on an unknown priority name, conflicting priority tags in
/// one scope, or a priority tag on an Examples block.
pub fn validate_feature(feature: &gherkin::Feature) -> Result<(), String> {
    declared_priority(&feature.tags)?;
    for scenario in &feature.scenarios {
        validate_scenario(scenario)?;
    }
    for rule in &feature.rules {
        declared_priority(&rule.tags)?;
        for scenario in &rule.scenarios {
            validate_scenario(scenario)?;
        }
    }
    Ok(())
}

/// Validate one scenario's priority tags (see [`validate_feature`]).
fn validate_scenario(scenario: &gherkin::Scenario) -> Result<(), String> {
    declared_priority(&scenario.tags)?;
    for examples in &scenario.examples {
        // Priority is per-test; an Examples block is not a test. Refuse
        // loudly instead of validating a tag resolution would ignore.
        if let Some(tag) = examples.tags.iter().find(|t| is_priority_tag(t)) {
            return Err(format!(
                "{tag}: priority tags are not allowed on Examples; \
                 put @priority-* on the Scenario, Rule, or Feature"
            ));
        }
    }
    Ok(())
}

/// [`declared_priority`] for callers that already validated the feature.
///
/// # Panics
///
/// Panics on an unknown or conflicting `@priority-*` tag.
fn declared_or_panic(tags: &[String]) -> Option<Level> {
    match declared_priority(tags) {
        Ok(priority) => priority,
        Err(e) => panic!("validate_feature first: {e}"),
    }
}

/// Priorities of every scenario in a feature, innermost-wins: scenario tag
/// overrides rule tag overrides feature tag; untagged is `normal`.
///
/// # Panics
///
/// Panics on an unknown `@priority-*` tag; call [`validate_feature`] first
/// when the source is untrusted.
#[must_use]
pub fn scenario_priorities(feature: &gherkin::Feature) -> Vec<TestPriorityEntry> {
    let feature_priority = declared_or_panic(&feature.tags);
    let mut entries = Vec::new();
    let mut collect = |scenario: &gherkin::Scenario, rule_priority: Option<Level>| {
        let priority = declared_or_panic(&scenario.tags)
            .or(rule_priority)
            .or(feature_priority)
            .unwrap_or_default();
        entries.push(TestPriorityEntry {
            test_id: format!("{}::{}", feature.name, scenario.name),
            priority,
        });
    };
    for scenario in &feature.scenarios {
        collect(scenario, None);
    }
    for rule in &feature.rules {
        let rule_priority = declared_or_panic(&rule.tags);
        for scenario in &rule.scenarios {
            collect(scenario, rule_priority);
        }
    }
    entries
}

/// One `#[namako_engine::priority(...)]` registration.
#[cfg(feature = "macros")]
#[derive(Debug)]
pub struct Registration {
    /// Full module path of the annotated function (`module::function`, the
    /// libtest `--list` form).
    pub test_id: &'static str,
    /// Declared priority.
    pub priority: Level,
}

#[cfg(feature = "macros")]
inventory::collect!(Registration);

/// Resolve competing registrations for one test id.
///
/// # Panics
///
/// Panics when registrations for the same id disagree on priority: a
/// manifest must refuse loudly instead of reporting an arbitrary one.
#[cfg(feature = "macros")]
fn resolve(test_id: &str, matches: &[Level]) -> Level {
    match matches.split_first() {
        None => Level::Normal,
        Some((first, rest)) if rest.iter().all(|p| p == first) => *first,
        Some(_) => panic!("conflicting priority registrations for `{test_id}`"),
    }
}

/// Declared priority for a Rust test id, or `normal` when unregistered.
///
/// An exact full-path id wins; a bare function name matches by suffix and
/// panics when same-named tests in different modules disagree.
#[cfg(feature = "macros")]
#[must_use]
pub fn lookup(test_id: &str) -> Level {
    let exact: Vec<Level> = inventory::iter::<Registration>
        .into_iter()
        .filter(|r| r.test_id == test_id)
        .map(|r| r.priority)
        .collect();
    if !exact.is_empty() {
        return resolve(test_id, &exact);
    }
    let suffix = format!("::{test_id}");
    let by_name: Vec<Level> = inventory::iter::<Registration>
        .into_iter()
        .filter(|r| r.test_id.ends_with(&suffix))
        .map(|r| r.priority)
        .collect();
    resolve(test_id, &by_name)
}

/// Every registered Rust priority, sorted by test id: the manifest listing
/// a test binary prints without running any test. Unregistered tests are
/// absent (and `normal` by absence; see [`lookup`]).
///
/// # Panics
///
/// Panics when two registrations for one test id disagree on priority.
#[cfg(feature = "macros")]
#[must_use]
pub fn registered_priorities() -> Vec<TestPriorityEntry> {
    let mut entries: Vec<TestPriorityEntry> = inventory::iter::<Registration>
        .into_iter()
        .map(|r| TestPriorityEntry {
            test_id: r.test_id.to_owned(),
            priority: r.priority,
        })
        .collect();
    entries.sort_by(|a, b| a.test_id.cmp(&b.test_id));
    // Refuse conflicting duplicates instead of listing both.
    for window in entries.windows(2) {
        let [a, b] = window else { continue };
        match (a.test_id == b.test_id, a.priority != b.priority) {
            (true, true) => {
                panic!("conflicting priority registrations for `{}`", a.test_id);
            }
            _ => {}
        }
    }
    entries.dedup();
    entries
}
