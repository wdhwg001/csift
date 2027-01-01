//! Claude Code's request log inside a transcript: a `type:"api-request-blob"` line stores one
//! message of an API request body, a second copy of text the conversation already holds. Its
//! `message` is that line's payload, so no surface may count it as conversation.

use crate::harness::*;
use serde_json::{json, Value};

/// What the stored copies say and the conversation does not.
const ONLY_IN_BLOB: &str = "zebra-quartz";

fn blob(role: &str, content: Value) -> String {
    json!({
        "type": "api-request-blob",
        "sessionId": SESS,
        "hash": "ab".repeat(32),
        "message": {"role": role, "content": content},
    })
    .to_string()
}

/// A finished session of two turns whose first turn ran a command in the background, read a
/// picture and was told the command ended. Line 3 (line 4 with the blobs) makes the call.
fn conversation() -> Vec<String> {
    let rec = |n: usize, ty: &str, message: Value| {
        json!({
            "parentUuid": (n > 1).then(|| format!("u{}", n - 1)),
            "type": ty,
            "uuid": format!("u{n}"),
            "sessionId": SESS,
            "timestamp": format!("2026-06-07T05:00:{n:02}.000Z"),
            "message": message,
        })
        .to_string()
    };
    let pulse = "<task-notification>\n<task-id>b1a2b3c4d</task-id>\n\
                 <tool-use-id>toolu_01</tool-use-id>\n<status>completed</status>\n\
                 <summary>Background command \"make\" completed (exit code 0)</summary>\n\
                 </task-notification>";
    vec![
        rec(
            1,
            "user",
            json!({"role": "user", "content": [
                {"type": "text", "text": "build it like the picture"},
                img_block("image/png", PNG_RED),
            ]}),
        ),
        rec(
            2,
            "assistant",
            json!({"role": "assistant", "stop_reason": "tool_use", "content": [
                {"type": "tool_use", "id": "toolu_01", "name": "Bash",
                 "input": {"command": "make", "run_in_background": true}},
            ]}),
        ),
        rec(
            3,
            "user",
            json!({"role": "user", "content": [
                {"type": "tool_result", "tool_use_id": "toolu_01",
                 "content": "Command running in background with ID: b1a2b3c4d. Output is being written to: /tmp/b1a2b3c4d.output"},
            ]}),
        ),
        rec(4, "user", json!({"role": "user", "content": pulse})),
        rec(
            5,
            "assistant",
            json!({"role": "assistant", "stop_reason": "end_turn",
                   "content": [{"type": "text", "text": "the build passed"}]}),
        ),
    ]
}

/// The same session with its request log: the picture, the call and a text, stored before the
/// record that made the call and again after the last reply.
fn with_blobs() -> Vec<String> {
    let copies = || {
        [
            blob(
                "user",
                json!([{"type": "text", "text": ONLY_IN_BLOB}, img_block("image/png", PNG_RED)]),
            ),
            blob(
                "assistant",
                json!([{"type": "tool_use", "id": "toolu_01", "name": "Bash",
                        "input": {"command": "make", "run_in_background": true}}]),
            ),
            blob("user", json!(ONLY_IN_BLOB)),
        ]
    };
    let mut lines: Vec<String> = copies().into();
    lines.extend(conversation());
    lines.extend(copies());
    lines
}

fn home(lines: &[String]) -> Home {
    let h = Home::new();
    h.write(
        &format!("{ENC}/{SESS}.jsonl"),
        &format!("{}\n", lines.join("\n")),
    );
    h
}

fn stdout(h: &Home, args: &[&str]) -> String {
    let out = h.run(args);
    assert!(out.success, "{args:?}: {}", out.stderr);
    out.stdout
}

#[test]
fn a_finished_session_stays_finished_below_its_request_log() {
    let h = home(&with_blobs());
    let target = at(SESS);
    let status = stdout(&h, &["status", &target, "--format", "json"]);
    assert_eq!(json_rows(&status, "verdict")[0]["verdict"], "idle-eot");
    let waited = h.run(&["wait", &target, "--until", "stop", "--timeout", "5"]);
    assert!(waited.success, "{}{}", waited.stdout, waited.stderr);
}

#[test]
fn a_picture_in_the_request_log_is_not_listed_again() {
    let h = home(&with_blobs());
    let listed = stdout(&h, &["image", &at(SESS), "--format", "json"]);
    let lines: Vec<Value> = json_rows(&listed, "image")
        .iter()
        .map(|r| r["line"].clone())
        .collect();
    assert_eq!(lines, [json!(4)], "the prompt's own picture, once");
}

#[test]
fn a_pulse_reports_the_line_that_made_the_call() {
    let h = home(&with_blobs());
    let hits = stdout(
        &h,
        &["search", "", &at(SESS), "-t", "harness.notification.*"],
    );
    assert!(hits.contains("[for: reports L5]"), "{hits}");
}

#[test]
fn turns_tools_and_usage_are_those_of_the_conversation() {
    let (plain, logged) = (home(&conversation()), home(&with_blobs()));
    let target = at(SESS);
    let row = |h: &Home| {
        let out = stdout(h, &["stats", &target, "--format", "json"]);
        json_rows(&out, "session").remove(0)
    };
    let (want, got) = (row(&plain), row(&logged));
    assert_eq!(want["turns"], 2);
    for key in ["turns", "tools", "user_records", "assistant_records"] {
        assert!(!want[key].is_null(), "stats names {key}: {want}");
        assert_eq!(got[key], want[key], "{key}");
    }
    assert_eq!(got["line_types"]["api-request-blob"], 6, "the census stays");
}

#[test]
fn search_does_not_find_the_request_log_and_an_address_prints_it() {
    let h = home(&with_blobs());
    let target = at(SESS);
    let found = stdout(&h, &["search", ONLY_IN_BLOB, &target]);
    assert!(found.contains("no matching exchanges"), "{found}");

    let shown = stdout(&h, &["show", &target, "--line", "1,3", "--format", "json"]);
    let records = json_rows(&shown, "record");
    assert_eq!(records.len(), 2, "{shown}");
    for r in &records {
        assert_eq!(r["unmodeled"], "api-request-blob");
        assert_eq!(r["label"], Value::Null);
        assert_eq!(r["text"], ONLY_IN_BLOB);
    }
}

/// A later line type with a payload of its own and a `uuid` stays addressable by it.
#[test]
fn a_payload_line_with_a_uuid_is_fetched_by_it() {
    let mut lines = conversation();
    lines.push(
        json!({"type": "some-later-type", "uuid": "feed", "message": {"role": "user", "content": ONLY_IN_BLOB}})
            .to_string(),
    );
    let h = home(&lines);
    let shown = stdout(
        &h,
        &["show", &at(SESS), "--uuid", "feed", "--format", "json"],
    );
    assert_eq!(
        json_rows(&shown, "record")[0]["text"],
        ONLY_IN_BLOB,
        "{shown}"
    );
}

#[test]
fn a_broken_request_log_line_is_still_counted() {
    let mut lines = with_blobs();
    // Framed by braces, so only a parse of the line can tell.
    lines.push(
        r#"{"type":"api-request-blob","message":{"role":"user","content":broken}}"#.to_string(),
    );
    let h = home(&lines);
    for command in ["stats", "verbatim"] {
        let out = stdout(&h, &[command, &at(SESS), "--format", "json"]);
        assert_eq!(json_summary(&out)["skipped_lines"], 1, "{command}");
    }
    let out = stdout(&h, &["search", "passed", &at(SESS), "--format", "json"]);
    assert_eq!(json_summary(&out)["skipped_lines"], 1, "search");
}
