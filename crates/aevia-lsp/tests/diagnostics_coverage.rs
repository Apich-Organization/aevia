//! Protocol and diagnostics coverage for `aevia-lsp`.

use aevia_lsp::Exit;
use serde_json::Value;
use serde_json::json;
use std::io::BufReader;
use std::io::Cursor;
use std::io::Write;
use std::sync::Arc;
use std::sync::Mutex;

#[derive(Clone)]
struct Shared(Arc<Mutex<Vec<u8>>>);

impl Write for Shared {
    fn write(
        &mut self,
        bytes: &[u8],
    ) -> std::io::Result<usize> {
        self.0.lock().expect("lock").extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn run_json(messages: Vec<Value>) -> (Exit, Vec<Value>) {
    let mut bytes = Vec::new();
    for msg in messages {
        let body = serde_json::to_string(&msg).expect("json");
        bytes.extend_from_slice(format!("Content-Length: {}\r\n\r\n", body.len()).as_bytes());
        bytes.extend_from_slice(body.as_bytes());
    }
    let output = Shared(Arc::new(Mutex::new(Vec::new())));
    let exit = aevia_lsp::serve(Cursor::new(bytes), output.clone());
    let out_bytes = output.0.lock().expect("lock").clone();
    let mut reader = aevia_lsp::transport::Reader::new(BufReader::new(Cursor::new(out_bytes)));
    let mut replies = Vec::new();
    while let Some(msg) = reader.next_message().expect("valid frame") {
        replies.push(msg);
    }
    (exit, replies)
}

fn reply(
    replies: &[Value],
    id: i64,
) -> &Value {
    replies
        .iter()
        .find(|m| m.get("id").and_then(Value::as_i64) == Some(id))
        .unwrap_or_else(|| panic!("missing reply {id}: {replies:#?}"))
}

fn published<'a>(
    replies: &'a [Value],
    uri: &str,
) -> Vec<&'a Value> {
    replies
        .iter()
        .filter(|m| {
            m.get("method").and_then(Value::as_str) == Some("textDocument/publishDiagnostics")
                && m["params"]["uri"] == uri
        })
        .collect()
}

#[test]
fn diagnostics_cover_syntax_dimension_exhaustiveness_and_recovery_on_edit() {
    let uri = "untitled:diag_check";
    let bad_source = "\
type Shape = | Circle(Float) | Dot
fn area(s: Shape): Int =
    match s with
    | Dot -> 1
let bad = 1.0 m + 1.0 s
";
    let fixed_source = "\
type Shape = | Circle(Float) | Dot
fn area(s: Shape): Int =
    match s with
    | Circle(_) -> 0
    | Dot -> 1
let good = 1.0 m + 2.0 m
";
    let (exit, replies) = run_json(vec![
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}),
        json!({"jsonrpc":"2.0","method":"textDocument/didOpen","params":{
            "textDocument":{"uri":uri,"languageId":"aevia","version":1,"text":bad_source}
        }}),
        json!({"jsonrpc":"2.0","method":"textDocument/didChange","params":{
            "textDocument":{"uri":uri,"version":2},
            "contentChanges":[{"text":fixed_source}]
        }}),
        json!({"jsonrpc":"2.0","id":2,"method":"shutdown"}),
        json!({"jsonrpc":"2.0","method":"exit"}),
    ]);
    assert_eq!(exit, Exit::Graceful);

    let diags_msgs = published(&replies, uri);
    assert_eq!(diags_msgs.len(), 2, "{diags_msgs:#?}");

    let initial = diags_msgs[0]["params"]["diagnostics"]
        .as_array()
        .expect("diagnostics array");
    let codes: Vec<&str> = initial
        .iter()
        .filter_map(|d| d.get("code").and_then(Value::as_str))
        .collect();
    assert!(codes.contains(&"E0309"), "expected E0309 in {initial:#?}");
    assert!(codes.contains(&"E0401"), "expected E0401 in {initial:#?}");

    let after_fix = diags_msgs[1]["params"]["diagnostics"]
        .as_array()
        .expect("diagnostics array");
    assert!(
        after_fix.iter().all(|d| d["severity"] != 1),
        "expected no error diagnostics after fix: {after_fix:#?}"
    );
}

#[test]
fn formatting_and_unknown_methods_behave_per_protocol() {
    let uri = "untitled:fmt_check";
    let (exit, replies) = run_json(vec![
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}),
        json!({"jsonrpc":"2.0","method":"textDocument/didOpen","params":{
            "textDocument":{"uri":uri,"languageId":"aevia","version":1,"text":"let   x=1+2\n"}
        }}),
        json!({"jsonrpc":"2.0","id":2,"method":"textDocument/formatting","params":{
            "textDocument":{"uri":uri},
            "options":{"tabSize":4,"insertSpaces":true}
        }}),
        json!({"jsonrpc":"2.0","id":3,"method":"workspace/unknownCustomMethod","params":{}}),
        json!({"jsonrpc":"2.0","method":"workspace/unknownNotification","params":{}}),
        json!({"jsonrpc":"2.0","id":4,"method":"shutdown"}),
        json!({"jsonrpc":"2.0","method":"exit"}),
    ]);
    assert_eq!(exit, Exit::Graceful);

    let edits = reply(&replies, 2)["result"]
        .as_array()
        .expect("edits array");
    assert!(!edits.is_empty(), "expected formatting edit");
    assert!(
        edits[0]["newText"]
            .as_str()
            .is_some_and(|t| t.contains("let x = 1 + 2")),
        "{edits:#?}"
    );

    assert_eq!(reply(&replies, 3)["error"]["code"], -32601);
}
