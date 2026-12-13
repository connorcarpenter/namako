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

fn fixture_manifest() -> namako_engine::SemanticStepRegistry {
    let output = Command::new(env!("CARGO_BIN_EXE_priority_fixture"))
        .arg("manifest")
        .output()
        .expect("fixture runs");
    assert!(
        output.status.success(),
        "fixture manifest failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).expect("fixture prints a registry")
}

#[test]
fn manifest_lists_all_five_priorities() {
    let registry = fixture_manifest();
    let listed: BTreeMap<&str, namako_engine::priority::TestPriority> = registry
        .test_priorities
        .iter()
        .map(|entry| (entry.test_id.as_str(), entry.priority))
        .collect();

    let expected: BTreeMap<&str, namako_engine::priority::TestPriority> = [
        ("rust_high", namako_engine::priority::TestPriority::High),
        (
            "rust_normal",
            namako_engine::priority::TestPriority::Normal,
        ),
        ("rust_low", namako_engine::priority::TestPriority::Low),
        (
            "rust_untagged",
            namako_engine::priority::TestPriority::Normal,
        ),
        (
            "Priority fixture::slow path",
            namako_engine::priority::TestPriority::Low,
        ),
    ]
    .into_iter()
    .collect();

    assert_eq!(listed, expected);
}

#[test]
fn priorities_do_not_enter_registry_hash() {
    let mut with_priorities = fixture_manifest();
    let hash_with = with_priorities.hash().expect("hash computes");
    let priorities = std::mem::take(&mut with_priorities.test_priorities);
    assert!(!priorities.is_empty());
    let hash_without = with_priorities.hash().expect("hash computes");
    assert_eq!(hash_with, hash_without);
}
