use super::*;

#[test]
fn busy_reasons_have_separate_process_local_counts() {
    let dials = BusyDials::default();

    assert_eq!(dials.record(BusyReason::PerKeyLimit), 1);
    assert_eq!(dials.record(BusyReason::PerKeyLimit), 2);
    assert_eq!(dials.record(BusyReason::PerRouteLimit), 1);
}

#[test]
fn busy_warnings_are_emitted_at_doubling_milestones() {
    assert!(!log_milestone(0));
    assert!(log_milestone(1));
    assert!(log_milestone(2));
    assert!(!log_milestone(3));
    assert!(log_milestone(4));
    assert!(log_milestone(8));
    assert!(!log_milestone(9));
}

#[test]
fn busy_reason_labels_are_non_identifying_and_stable() {
    assert_eq!(BusyReason::PerRouteLimit.label(), "per_route_limit");
    assert_eq!(BusyReason::TotalSessionLimit.label(), "total_session_limit");
    assert_eq!(BusyReason::PerKeyLimit.label(), "per_key_limit");
    assert_eq!(
        BusyReason::PerDialerAddressLimit.label(),
        "per_dialer_address_limit"
    );
    assert_eq!(BusyReason::ListenerQueueFull.label(), "listener_queue_full");
    assert_eq!(
        BusyReason::ListenerUnavailable.label(),
        "listener_unavailable"
    );
}
