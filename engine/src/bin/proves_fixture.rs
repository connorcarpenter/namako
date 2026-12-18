//! Claims fixture for the `nydus-lxp` acceptance test
//! (`engine/tests/proves_acceptance.rs`).
//!
//! A plain binary that links `namako_engine` for `proves` registration
//! only, never the namako runner. Two surfaces report the same claims:
//!
//! - `--namako-claims`: the engine's init-time hook prints the registered
//!   `proves` JSON and exits before `main` (or libtest) ever runs.
//! - `manifest`: prints the adapter manifest the way a real NPAP adapter
//!   does, with `test_proves` carrying the Rust claims and the scenario's
//!   `@proves-fx.a.1` claims.
//!
//! The Rust test claims `fx.a.1` and `fx.a.9`; the acceptance spec defines
//! only `fx.a.1`, so lint validation must refuse `fx.a.9` by name while
//! passing the scenario tag.

#[namako_engine::proves("fx.a.1", "fx.a.9")]
fn rust_claiming() {}

const FEATURE: &str = "\
Feature: Proves fixture

  @proves-fx.a.1
  Scenario: claimed path
    Given a step
";

fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Reference the fixture test so it is not dead code; the manifest is
    // reporting-only and never runs it. The `--namako-claims` hook exits
    // before this point, so a claims dump never reaches `main`.
    let _fixture_test: fn() = rust_claiming;

    let args: Vec<String> = std::env::args().collect();
    assert_eq!(
        args.get(1).map(String::as_str),
        Some("manifest"),
        "usage: proves_fixture manifest"
    );

    namako_engine::proves::validate_source(FEATURE).map_err(std::io::Error::other)?;
    let feature = gherkin::Feature::parse(FEATURE, gherkin::GherkinEnv::default())?;

    let mut test_proves = namako_engine::proves::registered_claims();
    test_proves.extend(namako_engine::proves::scenario_claims(&feature));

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
    registry.test_proves = test_proves;
    println!("{}", serde_json::to_string(&registry)?);
    Ok(())
}
