//! Test-priority declaration (rollout step 1 of `plan/TEST_PRIORITY.md`).
//!
//! A test declares its scheduling priority so a later selection step can
//! defer `low` tests without running them:
//!
//! - Rust tests: `#[namako_engine::priority(high | normal | low)]` registers
//!   the declaration in an [`inventory`] listing the test binary can print.
//!   Unregistered tests are [`TestPriority::Normal`] by absence.
//! - Gherkin scenarios: `@priority-high`, `@priority-normal`, `@priority-low`
//!   tags, innermost-wins (scenario > rule > feature). An unknown
//!   `@priority-*` tag is a lint error, never a silent normal.
//!
//! The adapter manifest carries both as
//! [`SemanticStepRegistry::test_priorities`](crate::npap::SemanticStepRegistry),
//! excluded from the registry hash like `custom_parameters`.

use std::str::FromStr;

use serde::{Deserialize, Serialize};

/// Scheduling priority declared for one test.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(rename_all = "lowercase")]
pub enum TestPriority {
    /// Runs in the ordinary selection.
    High,
    /// Runs in the ordinary selection (the default).
    #[default]
    Normal,
    /// Deferred by a later selection step; still never silently dropped.
    Low,
}

impl FromStr for TestPriority {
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

impl std::fmt::Display for TestPriority {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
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
    /// Stable test identifier (Rust function name, or
    /// `"<feature name>::<scenario name>"` for a Gherkin scenario).
    pub test_id: String,
    /// Declared priority.
    pub priority: TestPriority,
}

/// Tag prefix introducing a priority declaration. In source the tag is
/// written `@priority-<name>`; the gherkin parser stores tags without the
/// leading `@`, so both forms are accepted here.
pub const PRIORITY_TAG_PREFIX: &str = "priority-";

/// Priority declared by one tag list, innermost scope only.
///
/// Returns `Err` on an unknown `@priority-*` tag: a typo must fail lint
/// loudly instead of silently scheduling as normal.
fn declared_priority(tags: &[String]) -> Result<Option<TestPriority>, String> {
    let mut declared = None;
    for tag in tags {
        let bare = tag.strip_prefix('@').unwrap_or(tag);
        if let Some(name) = bare.strip_prefix(PRIORITY_TAG_PREFIX) {
            declared = Some(TestPriority::from_str(name).map_err(|e| format!("{tag}: {e}"))?);
        }
    }
    Ok(declared)
}

/// Validate every `@priority-*` tag in a feature source, at feature, rule,
/// scenario, and examples scope. This is the lint gate for scenario tags.
pub fn validate_source(source: &str) -> Result<(), String> {
    let feature = gherkin::Feature::parse(source, gherkin::GherkinEnv::default())
        .map_err(|e| format!("feature does not parse: {e}"))?;
    validate_feature(&feature)
}

/// Validate every `@priority-*` tag in a parsed feature.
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

fn validate_scenario(scenario: &gherkin::Scenario) -> Result<(), String> {
    declared_priority(&scenario.tags)?;
    for examples in &scenario.examples {
        declared_priority(&examples.tags)?;
    }
    Ok(())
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
    let feature_priority =
        declared_priority(&feature.tags).expect("validate_feature first: unknown @priority-* tag");
    let mut entries = Vec::new();
    let mut collect = |scenario: &gherkin::Scenario, rule_priority: Option<TestPriority>| {
        let priority = declared_priority(&scenario.tags)
            .expect("validate_feature first: unknown @priority-* tag")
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
        let rule_priority =
            declared_priority(&rule.tags).expect("validate_feature first: unknown @priority-* tag");
        for scenario in &rule.scenarios {
            collect(scenario, rule_priority);
        }
    }
    entries
}

/// One `#[namako_engine::priority(...)]` registration.
#[cfg(feature = "macros")]
#[derive(Debug)]
pub struct PriorityRegistration {
    /// Bare function name the attribute was applied to.
    pub test_id: &'static str,
    /// Declared priority.
    pub priority: TestPriority,
}

#[cfg(feature = "macros")]
inventory::collect!(PriorityRegistration);

/// Declared priority for a Rust test id, or `normal` when unregistered.
#[cfg(feature = "macros")]
#[must_use]
pub fn lookup(test_id: &str) -> TestPriority {
    inventory::iter::<PriorityRegistration>
        .into_iter()
        .find(|registration| registration.test_id == test_id)
        .map_or_default(|registration| registration.priority)
}
