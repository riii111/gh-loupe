mod support;

#[test]
fn public_triage_behavior() {
    support::assert_shell_test_succeeds("pr_triage.sh");
}
