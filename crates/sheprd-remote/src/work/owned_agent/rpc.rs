//! The CLI omits the run environment and shortens terminal listings. Send
//! one newline-delimited request over the same host's `herdr-core connect`.
use crate::work::{Error, Host, Result, Step, owned_agent::Owner, script};
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Value, json};
use sheprd_core_client::{Method, wire::List};
use std::{sync::atomic::AtomicBool, time::Duration};

#[derive(Deserialize)]
struct Reply<T> {
    id: u64,
    result: Option<T>,
    error: Option<Refusal>,
}

#[derive(Deserialize)]
struct Refusal {
    message: String,
    data: Option<RefusalData>,
}

#[derive(Deserialize)]
struct RefusalData {
    kind: Option<String>,
}

pub(super) fn call<T: DeserializeOwned>(
    host: &Host,
    method: Method,
    params: Value,
    step: Step,
    cancelled: &AtomicBool,
) -> Result<T> {
    let mut input = json!({"jsonrpc":"2.0", "id":1, "method":method.as_str(), "params":params})
        .to_string()
        .into_bytes();
    input.push(b'\n');
    let output = host
        .capture_input(
            "core_cli connect\n",
            &input,
            Duration::from_secs(60),
            cancelled,
        )
        .map_err(script(step))?;
    let reply: Reply<T> =
        serde_json::from_slice(&output).map_err(|source| Error::Decode { step, source })?;
    match (reply.id, reply.result, reply.error) {
        (1, Some(result), None) => Ok(result),
        (1, None, Some(error)) => Err(sheprd_core_client::Error::Refused {
            method,
            kind: error.data.and_then(|data| data.kind),
            message: error.message,
        }
        .into()),
        _ => Err(Error::Output { step }),
    }
}

pub(super) fn inventory(
    host: &Host,
    owner: Option<Owner<'_>>,
    cancelled: &AtomicBool,
) -> Result<List> {
    let mut params = json!({"all": true});
    if let Some(owner) = owner {
        params["labels"] = json!({ (owner.key): owner.value });
    }
    call(host, Method::TerminalList, params, Step::List, cancelled)
}
