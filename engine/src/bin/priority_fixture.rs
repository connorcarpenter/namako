//! Manifest fixture for the test-priority declaration acceptance test
//! (`engine/tests/priority_manifest.rs`).
//!
//! Prints the adapter manifest JSON the same way a real NPAP adapter does:
//! `priority_fixture manifest` emits a [`namako_engine::npap::SemanticStepRegistry`]
//! whose `test_priorities` list every fixture test. Rust tests resolve through
//! the engine's priority registry (unregistered tests default to `normal`);
//! the scenario resolves through the Gherkin tag rules in
//! [`namako_engine::priority`].

#[namako_engine::priority(high)]
fn rust_high() {}

#[namako_engine::priority(normal)]
fn rust_normal() {}

#[namako_engine::priority(low)]
fn rust_low() {}

fn rust_untagged() {}

const FEATURE: &str = "\
Feature: Priority fixture

  @priority-low
  Scenario: slow path
    Given a step
";

fn main() {
    // Reference the fixture tests so they are not dead code; the manifest
    // is reporting-only and never runs them.
    let _fixture_tests: [fn(); 4] = [rust_high, rust_normal, rust_low, rust_untagged];

    let args: Vec<String> = std::env::args().collect();
    assert_eq!(
        args.get(1).map(String::as_str),
        Some("manifest"),
        "usage: priority_fixture manifest"
    );

    let feature = gherkin::Feature::parse(FEATURE, gherkin::GherkinEnv::default())
        .expect("fixture feature parses");

    let mut test_priorities: Vec<namako_engine::priority::TestPriorityEntry> =
        ["rust_high", "rust_normal", "rust_low", "rust_untagged"]
            .into_iter()
            .map(|test_id| namako_engine::priority::TestPriorityEntry {
                priority: namako_engine::priority::lookup(test_id),
                test_id: test_id.to_owned(),
            })
            .collect();
    test_priorities.extend(namako_engine::priority::scenario_priorities(&feature));

    let mut registry = namako_engine::npap::SemanticStepRegistry::new_with_params(vec![], vec![]);
    registry.test_priorities = test_priorities;
    println!(
        "{}",
        serde_json::to_string(&registry).expect("registry serializes")
    );
}
