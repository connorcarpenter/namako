//! Acceptance test for `nydus-cju` (rollout step 1 of
//! `plan/TEST_PRIORITY.md`): a test binary's manifest lists every test's
//! declared priority without running any test.
//!
//! The fixture binary (`priority_fixture`) carries high/normal/low/untagged
//! Rust tests and one `@priority-low` scenario; this test spawns it in
//! `manifest` mode and checks all five entries, plus that priorities do not
//! enter the registry hash.

use std::collections::BTreeMap;
use std::process::Command;

fn fixture_manifest()
-> Result<namako_engine::npap::SemanticStepRegistry, Box<dyn std::error::Error>> {
    let output = Command::new(env!("CARGO_BIN_EXE_priority_fixture"))
        .arg("manifest")
        .output()?;
    assert!(
        output.status.success(),
        "fixture manifest failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(serde_json::from_slice(&output.stdout)?)
}

#[test]
fn manifest_lists_all_five_priorities() -> Result<(), Box<dyn std::error::Error>> {
    let registry = fixture_manifest()?;
    let listed: BTreeMap<&str, namako_engine::priority::Level> = registry
        .test_priorities
        .iter()
        .map(|entry| (entry.test_id.as_str(), entry.priority))
        .collect();

    let expected: BTreeMap<&str, namako_engine::priority::Level> = [
        (
            "priority_fixture::rust_high",
            namako_engine::priority::Level::High,
        ),
        (
            "priority_fixture::rust_normal",
            namako_engine::priority::Level::Normal,
        ),
        (
            "priority_fixture::rust_low",
            namako_engine::priority::Level::Low,
        ),
        (
            "priority_fixture::rust_untagged",
            namako_engine::priority::Level::Normal,
        ),
        (
            "Priority fixture::slow path",
            namako_engine::priority::Level::Low,
        ),
    ]
    .into_iter()
    .collect();

    assert_eq!(listed, expected);
    Ok(())
}

#[test]
fn priorities_do_not_enter_registry_hash() -> Result<(), Box<dyn std::error::Error>> {
    // The registry hash is computed at construction over bindings only
    // (`RegistryForHashing` has no priority field); priorities reported in
    // the manifest are assigned afterwards and never change it.
    let mut with_priorities = fixture_manifest()?;
    assert!(!with_priorities.test_priorities.is_empty());
    let hash_with = with_priorities.step_registry_hash.clone();

    let priorities = std::mem::take(&mut with_priorities.test_priorities);
    assert_eq!(priorities.len(), 5);
    let without_priorities = namako_engine::npap::SemanticStepRegistry::new_with_params(
        with_priorities.bindings.clone(),
        vec![],
    );
    assert_eq!(hash_with, without_priorities.step_registry_hash);
    assert_eq!(with_priorities.bindings, without_priorities.bindings);
    assert!(!without_priorities.bindings.is_empty());
    Ok(())
}
