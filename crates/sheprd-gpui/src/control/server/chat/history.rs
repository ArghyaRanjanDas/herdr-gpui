//! Read-only history commands share the same capability and cursor checks as the UI.
use crate::{
    SheprdWindow,
    control::protocol::{
        ErrorCode, Response,
        chat::{HistoryAction, HistoryInfo, Reply},
    },
};
use sheprd_chat_protocol::HistoryRequest;

fn info(view: &SheprdWindow, pane_id: &str) -> Option<HistoryInfo> {
    let pane = view.chats.pane(pane_id)?;
    let page = pane.session.transcript().history.as_ref();
    Some(HistoryInfo {
        attached: pane.attached(),
        can_load_newer: page.is_some_and(|page| page.newer.is_some()),
        can_load_older: page.is_some_and(|page| page.older.is_some()),
        is_live: page.map(|page| page.is_live),
        pane_id: pane_id.to_owned(),
        pending: pane.session.history_pending(),
        supported: page.is_some(),
    })
}

pub(super) fn serve(view: &mut SheprdWindow, pane_id: &str, action: HistoryAction) -> Response {
    let Some(current) = info(view, pane_id) else {
        return Response::error(
            ErrorCode::NotFound,
            "The pane has no chat this window can show",
        );
    };
    if action == HistoryAction::Status {
        return Response::Chat {
            reply: Reply::History {
                info: current,
                requested: false,
            },
        };
    }
    if !current.supported {
        return Response::error(
            ErrorCode::Unsupported,
            "This chat does not provide paged history",
        );
    }
    if !current.attached || current.pending {
        return Response::error(
            ErrorCode::Busy,
            "Wait for the current history read or connection",
        );
    }
    let Some(pane) = view.chats.pane_mut(pane_id) else {
        return Response::error(ErrorCode::NotFound, "The chat pane closed");
    };
    let Some(page) = pane.session.transcript().history.as_ref() else {
        return Response::error(
            ErrorCode::Unsupported,
            "This chat does not provide paged history",
        );
    };
    let request = match action {
        HistoryAction::Older => page.older.map(|cursor| HistoryRequest::Older { cursor }),
        HistoryAction::Newer => page.newer.map(|cursor| HistoryRequest::Newer { cursor }),
        HistoryAction::Latest => (!page.is_live).then_some(HistoryRequest::Latest),
        HistoryAction::Status => None,
    };
    let requested = match request {
        Some(request) if pane.read_history(request) => true,
        Some(_) => {
            return Response::error(ErrorCode::Failed, "The history read could not be queued");
        }
        None => false,
    };
    let Some(info) = info(view, pane_id) else {
        return Response::error(ErrorCode::NotFound, "The chat pane closed");
    };
    Response::Chat {
        reply: Reply::History { info, requested },
    }
}
