use std::process::Command;

/// Runs the shim's `output` on `response` and returns its exit status and
/// what it printed.
fn output(response: &str) -> (i32, String) {
    let program = format!(
        "{}\nimport json\nsys.exit(output(json.loads({response:?}), False))\n",
        include_str!("../../remote_work/shim.py")
            .replace("if __name__ == \"__main__\":", "if False:")
    );
    let result = Command::new("python3")
        .args(["-I", "-c", &program])
        .output()
        .unwrap();
    (
        result.status.code().unwrap(),
        String::from_utf8(result.stdout).unwrap(),
    )
}

/// The full CLI exits 4 when there is nothing to show; so does the shim.
#[test]
fn an_empty_remote_note_listing_exits_4_like_the_full_cli() {
    let (status, text) =
        output(r#"{"status":"work","reply":{"kind":"notes","notes":[],"omitted":0}}"#);
    assert_eq!(status, 4);
    assert_eq!(text.trim(), "No worktree notes");
    let (status, _) =
        output(r#"{"status":"work","reply":{"kind":"notes","notes":[],"omitted":3}}"#);
    assert_eq!(status, 0);
    let (status, _) = output(r#"{"status":"work","reply":{"kind":"note","note":null}}"#);
    assert_eq!(status, 4);
}

#[test]
fn remote_tab_replies_format_tabs_and_close_finished_summaries() {
    let (status, text) = output(
        r#"{"status":"tab","reply":{"kind":"tabs","tabs":[{"id":4,"kind":"core_terminal","title":"Agent","location":"t2","workspace":"kept-1","host":"ssh:box","opened_by":null,"panes":[{"id":"t2","agent":"claude","agent_status":"done","lifecycle":"running"}],"close_finished":{"eligible":true}}]}}"#,
    );
    assert_eq!(status, 0);
    assert!(text.contains("4\tcore_terminal\tAgent\tt2"));
    assert!(text.contains("t2=done/running [claude]"));
    assert!(text.contains("close-finished: eligible"));

    let (status, text) = output(
        r#"{"status":"tab","reply":{"kind":"closed_finished","workspace":"kept-1","host":"ssh:box","closed":[{"id":4,"title":"Agent","panes":["t2"]}],"skipped":[{"id":3,"title":"Caller","reason":"caller_tab","detail":"caller's own tab is protected"}]}}"#,
    );
    assert_eq!(status, 0);
    assert!(text.contains("Closed 1 finished tab(s), skipped 1 tab(s)"));
    assert!(text.contains("closed\t4\tAgent\t[t2]"));
    assert!(text.contains("skipped\t3\tCaller\tcaller_tab"));
}
