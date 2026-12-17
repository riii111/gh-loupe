mod support;

#[test]
fn public_wait_behavior() {
    support::assert_shell_test_succeeds("pr_checks_wait.sh");
}
