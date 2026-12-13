//! Compile-fail coverage for the priority attribute: an unknown priority
//! name must be refused at compile time.

#[test]
fn unknown_priority_is_refused() {
    let t = trybuild::TestCases::new();
    t.compile_fail("tests/ui/priority_unknown.rs");
}
