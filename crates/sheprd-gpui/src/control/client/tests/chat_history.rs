use super::*;
use crate::control::protocol::chat::HistoryInfo;

#[test]
fn history_text_distinguishes_queueing_from_loaded_and_disconnected_state() {
    let mut info = HistoryInfo {
        attached: true,
        can_load_newer: false,
        can_load_older: true,
        is_live: Some(true),
        pane_id: "w1:p1".into(),
        pending: true,
        supported: true,
    };
    assert_eq!(
        chat::describe_history(&info, true),
        "w1:p1  history read queued"
    );
    assert_eq!(
        chat::describe_history(&info, false),
        "w1:p1  loading history"
    );
    info.pending = false;
    assert_eq!(chat::describe_history(&info, false), "w1:p1  live history");
    info.is_live = Some(false);
    assert_eq!(
        chat::describe_history(&info, false),
        "w1:p1  reading older history"
    );
    info.attached = false;
    assert_eq!(
        chat::describe_history(&info, false),
        "w1:p1  history disconnected"
    );
    info.supported = false;
    assert_eq!(
        chat::describe_history(&info, false),
        "w1:p1  paged history unavailable"
    );
}
