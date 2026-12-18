//! Acceptance test for `nydus-lxp`: a test names the spec clauses it
//! proves, and an undefined clause id refuses in lint and in a Rust
//! binary's claims.
//!
//! The fixture binary (`proves_fixture`) links `namako_engine` for
//! registration only: one Rust test claims `fx.a.1` and `fx.a.9`, one
//! scenario is tagged `@proves-fx.a.1`. The spec below defines only
//! `fx.a.1`. This test checks that:
//!
//! - `--namako-claims` dumps both Rust claims without running any test,
//! - the NPAP manifest reports both claims of the Rust test and the
//!   scenario's claim,
//! - validation against the spec's clause set refuses `fx.a.9` by name
//!   in the Rust claims and passes the scenario.

#![cfg(feature = "macros")]

use std::process::Command;

const SPEC: &str = "\
# fx spec

## fx.a.1

The fixture behavior.
";

fn claims_dump() -> Result<Vec<namako_engine::proves::TestProvesEntry>, Box<dyn std::error::Error>>
{
    let output = Command::new(env!("CARGO_BIN_EXE_proves_fixture"))
        .arg("--namako-claims")
        .output()?;
    assert!(
        output.status.success(),
        "claims dump failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(serde_json::from_slice(&output.stdout)?)
}

#[test]
fn claims_dump_reports_both_rust_clauses() -> Result<(), Box<dyn std::error::Error>> {
    let entries = claims_dump()?;
    let rust = entries
        .iter()
        .find(|e| e.test_id.ends_with("rust_claiming"))
        .expect("rust_claiming entry in claims dump");
    assert_eq!(rust.clauses, ["fx.a.1", "fx.a.9"]);
    Ok(())
}

#[test]
fn manifest_reports_both_claims() -> Result<(), Box<dyn std::error::Error>> {
    let output = Command::new(env!("CARGO_BIN_EXE_proves_fixture"))
        .arg("manifest")
        .output()?;
    assert!(
        output.status.success(),
        "fixture manifest failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let registry: namako_engine::npap::SemanticStepRegistry =
        serde_json::from_slice(&output.stdout)?;
    let rust = registry
        .test_proves
        .iter()
        .find(|e| e.test_id.ends_with("rust_claiming"))
        .expect("rust_claiming entry in manifest test_proves");
    assert_eq!(rust.clauses, ["fx.a.1", "fx.a.9"]);
    let scenario = registry
        .test_proves
        .iter()
        .find(|e| e.test_id.ends_with("claimed path"))
        .expect("scenario entry in manifest test_proves");
    assert_eq!(scenario.clauses, ["fx.a.1"]);
    Ok(())
}

#[test]
fn validation_refuses_undefined_rust_claim_by_name_and_passes_scenario()
-> Result<(), Box<dyn std::error::Error>> {
    let defined = namako_engine::proves::defined_clauses(&[SPEC]);
    assert!(
        defined.contains("fx.a.1"),
        "spec defines fx.a.1: {defined:?}"
    );

    // Rust claims: fx.a.9 is undefined and must refuse by name.
    let dump = claims_dump()?;
    let err = namako_engine::proves::validate_proves_ids(&defined, &dump)
        .expect_err("fx.a.9 must refuse");
    assert!(err.contains("fx.a.9"), "refusal names fx.a.9: {err}");

    // Scenario claims: @proves-fx.a.1 is defined and must pass.
    let feature = gherkin::Feature::parse(
        "Feature: F\n\n  @proves-fx.a.1\n  Scenario: claimed path\n    Given a step\n",
        gherkin::GherkinEnv::default(),
    )?;
    let scenario_entries = namako_engine::proves::scenario_claims(&feature);
    namako_engine::proves::validate_proves_ids(&defined, &scenario_entries)?;
    Ok(())
}
