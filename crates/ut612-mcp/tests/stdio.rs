//! Talks to the real binary over stdio, without a meter.

use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};

use serde_json::{Value, json};

#[test]
fn offers_a_read_only_tool_and_explains_a_missing_meter() {
    let mut server = Command::new(env!("CARGO_BIN_EXE_ut612-mcp"))
        .args(["--device", "/dev/null"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = server.stdin.take().unwrap();
    let mut lines = BufReader::new(server.stdout.take().unwrap()).lines();
    let mut send = |message: Value| writeln!(stdin, "{message}").unwrap();
    let mut reply = || -> Value { serde_json::from_str(&lines.next().unwrap().unwrap()).unwrap() };

    send(
        json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
        "protocolVersion": "2025-06-18", "capabilities": {},
        "clientInfo": {"name": "test", "version": "0"}}}),
    );
    assert_eq!(reply()["result"]["serverInfo"]["name"], "ut612-mcp");
    send(json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));

    send(json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"}));
    let list = reply();
    let tools = list["result"]["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 1);
    assert_eq!(tools[0]["name"], "read");
    assert_eq!(tools[0]["annotations"]["readOnlyHint"], true);

    for (arguments, expected) in [
        (json!({}), "no UT612 found"),
        (json!({"count": 0}), "count must be 1 to 50"),
    ] {
        send(json!({"jsonrpc": "2.0", "id": 3, "method": "tools/call",
            "params": {"name": "read", "arguments": arguments}}));
        let result = &reply()["result"];
        assert_eq!(result["isError"], true);
        let text = result["content"][0]["text"].as_str().unwrap();
        assert!(text.contains(expected), "{text}");
    }
    drop(stdin);
    server.wait().unwrap();
}
