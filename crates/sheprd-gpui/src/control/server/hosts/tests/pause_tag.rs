use super::*;
use crate::device_tags::Tags;
use sheprd_client::ConnectTarget;
use std::sync::Arc;

const WORK_A: &str = "ssh:0123456789abcdef0123456789abcdef";
const WORK_B: &str = "ssh:fedcba9876543210fedcba9876543210";
const PERSONAL_A: &str = "ssh:11111111111111111111111111111111";

fn tagged_window<'a>(
    cx: &'a mut TestAppContext,
    tags: &[(&str, &[&str])],
) -> (Entity<SheprdWindow>, &'a mut VisualTestContext) {
    let tags = Arc::new(Tags::tagged(tags));
    cx.add_window_view(|window, cx| {
        let mut view = fixture_window(window, cx);
        view.endpoints[0].connection.target = ConnectTarget::Local;
        for (id, label) in [
            (WORK_A, "work-a"),
            (WORK_B, "work-b"),
            (PERSONAL_A, "home-box"),
        ] {
            view.endpoints.push(crate::endpoint::Endpoint::new(
                id.into(),
                label.into(),
                ConnectTarget::Ssh {
                    target: format!("dev@{label}"),
                    session: "default".into(),
                },
                true,
            ));
        }
        view.device_tags = tags;
        view
    })
}

#[gpui::test]
fn pause_tag_rejects_unknown_and_non_pausable_only_tags(cx: &mut TestAppContext) {
    let (view, cx) = tagged_window(cx, &[("local", &["here"]), (WORK_A, &["work"])]);
    view.update(cx, |view, cx| {
        let missing = pause::start_tag(view, "unknown", true, cx).unwrap_err();
        assert_eq!(error_code(&missing), Some(ErrorCode::NotFound));

        let local_only = pause::start_tag(view, "here", true, cx).unwrap_err();
        assert_eq!(error_code(&local_only), Some(ErrorCode::Unsupported));
    });
}

#[gpui::test]
fn pause_tag_pauses_and_resumes_all_pausable_hosts_with_that_tag(cx: &mut TestAppContext) {
    let (view, cx) = tagged_window(
        cx,
        &[
            ("local", &["work"]),
            (WORK_A, &["work"]),
            (WORK_B, &["Work"]),
            (PERSONAL_A, &["personal"]),
        ],
    );
    view.update(cx, |view, cx| {
        // Starts writes for both work hosts (case-insensitively), skipping local and personal.
        let pause::TagStarted::Waiting(waiting) = pause::start_tag(view, "WORK", true, cx).unwrap()
        else {
            panic!("expected waiting writes");
        };
        let ids: Vec<&str> = waiting.iter().map(|(id, ..)| id.as_str()).collect();
        assert_eq!(ids, [WORK_A, WORK_B]);
        assert!(view.device_paused(WORK_A));
        assert!(view.device_paused(WORK_B));
        assert!(!view.device_paused(PERSONAL_A));

        // Asking to pause again while already paused answers immediately.
        let already = pause::start_tag(view, "work", true, cx).unwrap();
        assert!(matches!(
            already,
            pause::TagStarted::Already(Response::Done { .. })
        ));

        // Still pending until every device finishes writing.
        assert_eq!(pause::tag_poll(view, "work", true, &waiting), None);
        view.pause_written(WORK_A, Some(waiting[0].2), Ok(()), cx);
        assert_eq!(pause::tag_poll(view, "work", true, &waiting), None);
        view.pause_written(WORK_B, Some(waiting[1].2), Ok(()), cx);
        let done = pause::tag_poll(view, "work", true, &waiting).unwrap();
        assert!(matches!(
            done,
            Response::Done { ref message } if message.contains("Paused 2 hosts tagged work")
        ));

        // Resuming brings both back and reports any failure honestly.
        let pause::TagStarted::Waiting(resuming) =
            pause::start_tag(view, "work", false, cx).unwrap()
        else {
            panic!("expected waiting resumes");
        };
        assert!(!view.device_paused(WORK_A));
        assert!(!view.device_paused(WORK_B));
        view.pause_written(WORK_A, Some(resuming[0].2), Ok(()), cx);
        view.pause_written(WORK_B, Some(resuming[1].2), Err("disk full".into()), cx);
        let failed = pause::tag_poll(view, "work", false, &resuming).unwrap();
        assert_eq!(error_code(&failed), Some(ErrorCode::Failed));
        if let Response::Error { message, .. } = failed {
            assert!(
                message.contains("work-a") && message.contains("disk full"),
                "{message}"
            );
        }
    });
}
