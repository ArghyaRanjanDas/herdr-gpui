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
        let pause::TagStarted::Waiting(mut watch) =
            pause::start_tag(view, "WORK", true, cx).unwrap()
        else {
            panic!("expected waiting writes");
        };
        let waiting: Vec<(String, _)> = watch
            .waiting()
            .into_iter()
            .map(|(id, ticket)| (id.to_owned(), ticket))
            .collect();
        let ids: Vec<&str> = waiting.iter().map(|(id, _)| id.as_str()).collect();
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
        assert_eq!(watch.poll(view), None);
        view.pause_written(WORK_A, Some(waiting[0].1), Ok(()), cx);
        assert_eq!(watch.poll(view), None);
        view.pause_written(WORK_B, Some(waiting[1].1), Ok(()), cx);
        let done = watch.poll(view).unwrap();
        assert!(matches!(
            done,
            Response::Done { ref message } if message.contains("Paused 2 hosts tagged WORK")
        ));

        // Resuming brings both back and reports any failure honestly.
        let pause::TagStarted::Waiting(mut resuming) =
            pause::start_tag(view, "work", false, cx).unwrap()
        else {
            panic!("expected waiting resumes");
        };
        let resume_waiting: Vec<(String, _)> = resuming
            .waiting()
            .into_iter()
            .map(|(id, ticket)| (id.to_owned(), ticket))
            .collect();
        assert!(!view.device_paused(WORK_A));
        assert!(!view.device_paused(WORK_B));
        view.pause_written(WORK_A, Some(resume_waiting[0].1), Ok(()), cx);
        view.pause_written(
            WORK_B,
            Some(resume_waiting[1].1),
            Err("disk full".into()),
            cx,
        );
        let failed = resuming.poll(view).unwrap();
        assert_eq!(error_code(&failed), Some(ErrorCode::Failed));
        if let Response::Error { message, .. } = failed {
            assert!(
                message.contains("work-a") && message.contains("disk full"),
                "{message}"
            );
        }
    });
}

#[gpui::test]
fn a_pruned_earlier_failure_still_fails_the_group_response(cx: &mut TestAppContext) {
    let (view, cx) = tagged_window(cx, &[(WORK_A, &["work"]), (WORK_B, &["work"])]);
    view.update(cx, |view, cx| {
        let pause::TagStarted::Waiting(mut watch) =
            pause::start_tag(view, "work", true, cx).unwrap()
        else {
            panic!("expected waiting writes");
        };
        let waiting: Vec<(String, _)> = watch
            .waiting()
            .into_iter()
            .map(|(id, ticket)| (id.to_owned(), ticket))
            .collect();

        // First device fails right away while the second is still running.
        view.pause_written(
            WORK_A,
            Some(waiting[0].1),
            Err("profile missing".into()),
            cx,
        );
        assert_eq!(watch.poll(view), None);

        // Even if the first device's record is pruned after SETTLE while the
        // second write is still running, the latched failure is not lost.
        view.forget_device_pause(WORK_A);
        view.pause_written(WORK_B, Some(waiting[1].1), Ok(()), cx);
        let response = watch.poll(view).unwrap();
        assert_eq!(error_code(&response), Some(ErrorCode::Failed));
        if let Response::Error { message, .. } = response {
            assert!(
                message.contains("work-b")
                    && message.contains("work-a")
                    && message.contains("profile missing"),
                "{message}"
            );
        }
    });
}
