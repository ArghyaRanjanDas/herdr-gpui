//! Kimi's ACP adapter streams the tool name in the title and the accumulating
//! JSON arguments in a text block. Its final text block contains output.

use serde_json::{Value, json};

pub(crate) fn normalize(update: &mut Value) {
    if !matches!(
        update["sessionUpdate"].as_str(),
        Some("tool_call" | "tool_call_update")
    ) || matches!(update["status"].as_str(), Some("completed" | "failed"))
        || !update["name"].is_null()
    {
        return;
    }
    let Some(title) = update["title"].as_str() else {
        return;
    };
    let name = title.split_once(": ").map_or(title, |(name, _)| name);
    let kind = match name {
        "Shell" => "execute",
        "Agent" => "other",
        "SetTodoList" => "think",
        "WriteFile" | "StrReplaceFile" => "edit",
        _ => return,
    };
    update["name"] = json!(name);
    if update["kind"].is_null() {
        update["kind"] = json!(kind);
    }
    if update["rawInput"].is_null()
        && let Some(args) = update
            .pointer("/content/0/content/text")
            .and_then(Value::as_str)
        && args.len() <= super::MAX_ENTRY_TEXT
        && let Ok(input @ Value::Object(_)) = serde_json::from_str(args)
    {
        update["rawInput"] = input;
    }
    if kind == "edit"
        && update["locations"].is_null()
        && let Some(path) = update.pointer("/rawInput/path").and_then(Value::as_str)
    {
        update["locations"] = json!([{"path": path}]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn streamed_arguments_become_input_and_a_final_result_stays_output() {
        let mut update = json!({"sessionUpdate":"tool_call_update","title":"WriteFile: a.txt",
            "content":[{"type":"content","content":{"type":"text","text":"{\"path\":\"a.txt\"}"}}]});
        normalize(&mut update);
        assert_eq!(update["kind"], "edit");
        assert_eq!(update["locations"][0]["path"], "a.txt");
        let mut final_update = json!({"sessionUpdate":"tool_call_update","title":"Shell", "status":"completed",
            "content":[{"type":"content","content":{"type":"text","text":"{\"command\":\"pwd\"}"}}]});
        normalize(&mut final_update);
        assert!(final_update.get("rawInput").is_none());
    }
}
