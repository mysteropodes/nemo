//! #2357 Rive host: the baseline's MCP JSON-RPC conversation (`src/js/rive-export.js:118-160`) over a
//! scripted transport, and its artboard name.
use super::{rive_artboard_name, RiveMcpEditor, RiveMcpTransport, RIVE_EDITOR_MCP_URL};
use crate::export_job::RiveEditorPort;
use serde_json::{json, Value};
use std::collections::VecDeque;

/// Answers each POST in order and records every body it was sent.
#[derive(Default)]
struct Script {
    answers: VecDeque<Result<Option<Value>, String>>,
    sent: Vec<Value>,
}
impl RiveMcpTransport for Script {
    fn post(&mut self, body: &Value) -> Result<Option<Value>, String> {
        self.sent.push(body.clone());
        self.answers.pop_front().unwrap_or(Ok(None))
    }
}
fn editor(answers: Vec<Result<Option<Value>, String>>) -> RiveMcpEditor<Script> {
    RiveMcpEditor::new(Script {
        answers: answers.into(),
        sent: vec![],
    })
}
/// A `tools/call` answer whose first content item is `text`.
fn tool(text: &str) -> Result<Option<Value>, String> {
    Ok(Some(
        json!({"jsonrpc":"2.0","id":0,"result":{"content":[{"type":"text","text":text}]}}),
    ))
}
fn initialized() -> Result<Option<Value>, String> {
    Ok(Some(
        json!({"jsonrpc":"2.0","id":1,"result":{"protocolVersion":"2024-11-05"}}),
    ))
}

#[test]
fn the_endpoint_is_the_editors_local_server() {
    assert_eq!(RIVE_EDITOR_MCP_URL, "http://127.0.0.1:9791/mcp");
}

#[test]
fn one_session_is_opened_before_the_first_tool_call_and_ids_count_up() {
    let mut rive = editor(vec![
        initialized(),
        Ok(None),
        tool(r#"{"artboardIds":["a1"]}"#),
        tool(r#"{"success":true}"#),
    ]);
    let args = json!({"command":"createArtboard"});
    let first = rive.call("open_file_editor", args.clone()).unwrap();
    assert_eq!(first, json!({"artboardIds":["a1"]}));
    let second = rive.call("set_property_values", json!({})).unwrap();
    assert_eq!(second, json!({"success":true}));
    assert_eq!(
        rive.transport().sent,
        vec![
            json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2024-11-05",
                "capabilities":{},"clientInfo":{"name":"nemo","version":"1.0"}}}),
            json!({"jsonrpc":"2.0","method":"notifications/initialized","params":{}}),
            json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"open_file_editor","arguments":args}}),
            json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"set_property_values","arguments":{}}}),
        ]
    );
}

#[test]
fn an_unreachable_editor_or_refused_initialize_opens_no_session() {
    let mut rive = editor(vec![
        Err("Rive MCP unavailable (HTTP 503)".into()),
        Ok(Some(
            json!({"jsonrpc":"2.0","id":2,"error":{"code":-32600,"message":"bad"}}),
        )),
        initialized(),
        Ok(None),
        tool("{}"),
    ]);
    let unreachable = rive.call("query_objects", json!({})).unwrap_err();
    assert_eq!(unreachable, "Rive MCP unavailable (HTTP 503)");
    let refused = rive.call("query_objects", json!({})).unwrap_err();
    assert_eq!(refused, "Rive MCP: bad");
    assert_eq!(rive.call("query_objects", json!({})).unwrap(), json!({}));
    let methods: Vec<&str> = rive
        .transport()
        .sent
        .iter()
        .map(|body| body["method"].as_str().unwrap())
        .collect();
    let opened = ["initialize", "initialize", "initialize"];
    assert_eq!(methods[..3], opened);
    assert_eq!(methods[3..], ["notifications/initialized", "tools/call"]);
    assert_eq!(rive.transport().sent[4]["id"], json!(4));
}

#[test]
fn a_tool_answer_is_parsed_as_the_baseline_parses_it() {
    let error_without_message = json!({"jsonrpc":"2.0","id":2,"error":{"code":-1}});
    let cases: Vec<(Result<Option<Value>, String>, Result<Value, String>)> = vec![
        (tool("not json"), Err("Rive (t): not json".into())),
        (
            tool(r#"{"success":false,"errors":[{"message":"no such object"}]}"#),
            Err(r#"Rive (t): [{"message":"no such object"}]"#.into()),
        ),
        (
            tool(r#"{"success":false,"errors":[]}"#),
            Err("Rive (t): unknown failure".into()),
        ),
        (
            tool(r#"{"success":false}"#),
            Err("Rive (t): unknown failure".into()),
        ),
        (tool(r#"{"success":0}"#), Ok(json!({"success":0}))),
        (tool(""), Ok(Value::Null)),
        (
            Ok(Some(json!({"jsonrpc":"2.0","id":2,"result":{}}))),
            Ok(Value::Null),
        ),
        (Ok(None), Ok(Value::Null)),
        (
            Ok(Some(error_without_message)),
            Err(r#"Rive MCP: {"code":-1}"#.into()),
        ),
        (Err("down".into()), Err("down".into())),
    ];
    for (answer, expected) in cases {
        let mut rive = editor(vec![initialized(), Ok(None), answer]);
        assert_eq!(rive.call("t", json!({})), expected);
    }
}

#[test]
fn the_artboard_name_is_the_baseline_utc_minute() {
    for (seconds, name) in [
        (0, "Nemo Export 1970-01-01 00:00"),
        (951_785_999, "Nemo Export 2000-02-29 00:59"),
        (1_765_432_800, "Nemo Export 2025-12-11 06:00"),
        (4_102_444_799, "Nemo Export 2099-12-31 23:59"),
    ] {
        assert_eq!(rive_artboard_name(seconds), name);
    }
}

#[test]
fn an_opened_session_is_not_opened_again_by_the_first_tool_call() {
    let mut rive = editor(vec![initialized(), Ok(None), tool("{}")]);
    rive.open().unwrap();
    rive.open().unwrap();
    assert_eq!(rive.transport().sent.len(), 2);
    assert_eq!(rive.call("t", json!({})).unwrap(), json!({}));
    let last = rive.transport().sent.last().unwrap();
    assert_eq!(
        (&last["id"], &last["method"]),
        (&json!(2), &json!("tools/call"))
    );
}

#[test]
fn a_falsy_json_rpc_error_is_no_error_as_in_the_baseline() {
    for error in [json!(null), json!(false), json!(0), json!(0.0), json!("")] {
        let answer = json!({"jsonrpc":"2.0","id":2,"error":error,"result":{"content":[{"text":"{\"ok\":1}"}]}});
        let mut rive = editor(vec![initialized(), Ok(None), Ok(Some(answer))]);
        assert_eq!(rive.call("t", json!({})), Ok(json!({"ok":1})), "{error}");
    }
    for error in [json!(1), json!("bad"), json!(true), json!([])] {
        let answer = json!({"jsonrpc":"2.0","id":2,"error":error});
        let mut rive = editor(vec![initialized(), Ok(None), Ok(Some(answer))]);
        assert_eq!(rive.call("t", json!({})), Err(format!("Rive MCP: {error}")));
    }
}
