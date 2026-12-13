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

    namako_engine::priority::validate_source(FEATURE).expect("fixture tags validate");
    let feature = gherkin::Feature::parse(FEATURE, gherkin::GherkinEnv::default())
        .expect("fixture feature parses");

    // Registered Rust tests come from the inventory listing; the untagged
    // test is this fixture's own `--list` equivalent, resolved through
    // `lookup` (normal by absence).
    let mut test_priorities = namako_engine::priority::registered_priorities();
    test_priorities.push(namako_engine::priority::TestPriorityEntry {
        test_id: "priority_fixture::rust_untagged".to_owned(),
        priority: namako_engine::priority::lookup("priority_fixture::rust_untagged"),
    });
    test_priorities.extend(namako_engine::priority::scenario_priorities(&feature));

    let binding = namako_engine::npap::SemanticBinding {
        binding_id: namako_engine::npap::generate_binding_id("Given", "a step"),
        kind: "Given".to_owned(),
        expression: "a step".to_owned(),
        signature: namako_engine::npap::BindingSignature {
            captures_arity: 0,
            accepts_docstring: false,
            accepts_datatable: false,
        },
        impl_hash: "impl:a step".to_owned(),
        source_symbol: None,
    };
    let mut registry =
        namako_engine::npap::SemanticStepRegistry::new_with_params(vec![binding], vec![]);
    registry.test_priorities = test_priorities;
    println!(
        "{}",
        serde_json::to_string(&registry).expect("registry serializes")
    );
}
