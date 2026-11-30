use super::*;

#[test]
fn a_command_is_named_by_its_program() {
    assert_eq!(program("git status --short"), Some("git"));
    assert_eq!(program("`bun run typecheck`"), Some("bun"));
    assert_eq!(program("$ cargo test -p sheprd-gpui"), Some("cargo"));
    assert_eq!(program("/usr/bin/rg -n busy"), Some("rg"));
    assert_eq!(program("RUST_LOG=debug sudo cargo run"), Some("cargo"));
    assert_eq!(program("env A=1 B=2 ./scripts/check.sh"), Some("check.sh"));
}

#[test]
fn a_leading_cd_is_skipped_for_the_program() {
    assert_eq!(
        program("cd /Users/me/worktrees/ms-hub && bun test shares"),
        Some("bun")
    );
    assert_eq!(program("cd a; cd b && git log"), Some("git"));
}

#[test]
fn shell_syntax_is_not_a_program() {
    assert_eq!(program("for i in $(seq 1 45); do echo $i; done"), None);
    assert_eq!(program("(cd x && make)"), None);
    assert_eq!(program(""), None);
    assert_eq!(program("Run the test suite"), Some("Run"));
}

#[test]
fn cd_reads_as_the_folder_and_what_runs_there() {
    assert_eq!(
        split_cd("`cd /Users/me/.herdr/worktrees/feat-shares/ && for i in 1 2; do x; done`"),
        (Some("feat-shares"), "for i in 1 2; do x; done")
    );
    assert_eq!(split_cd("cd \"/tmp/my dir\"; ls"), (Some("my dir"), "ls"));
}

#[test]
fn a_cd_without_a_following_command_stays_whole() {
    assert_eq!(split_cd("cd /tmp"), (None, "cd /tmp"));
    assert_eq!(split_cd("cd /tmp || exit"), (None, "cd /tmp || exit"));
    assert_eq!(split_cd("cd \"/tmp && ls"), (None, "cd \"/tmp && ls"));
    assert_eq!(split_cd("cd / && ls"), (None, "cd / && ls"));
}
