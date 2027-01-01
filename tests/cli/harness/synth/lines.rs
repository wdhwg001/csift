//! Templates of the `system` records, the isMeta injections and the lines that are no
//! record at all: bookkeeping stamps and the API request log.

/// The template of a shape in this file, or `None` for a key of another family.
pub(super) fn template(key: &str) -> Option<&'static str> {
    system(key)
        .or_else(|| stamp(key))
        .or_else(|| request(key))
        .or_else(|| injected(key))
}

fn system(key: &str) -> Option<&'static str> {
    Some(match key.strip_prefix("system/")? {
        "stop_hook_summary" => {
            r#"{%H%,"type":"system","subtype":"stop_hook_summary","hookCount":1,"hookInfos":[{"command":"%T%","durationMs":%n2%}],"hookErrors":[],"hookAdditionalContext":[],"preventedContinuation":false,"stopReason":"","hasOutput":false,"level":"suggestion","toolUseID":"%uuid%",%Z%}"#
        }
        "turn_duration" => {
            r#"{%H%,"type":"system","subtype":"turn_duration","durationMs":%n5%,"messageCount":%n3%,"isMeta":false,%Z%}"#
        }
        "away_summary" => {
            r#"{%H%,"type":"system","subtype":"away_summary","content":"%T%","isMeta":false,%Z%}"#
        }
        "informational" => {
            r#"{%H%,"type":"system","subtype":"informational","content":"%T%","isMeta":false,"level":"warning",%Z%}"#
        }
        "local_command" => {
            r#"{%H%,"type":"system","subtype":"local_command","content":"<local-command-stdout>%T%</local-command-stdout>","level":"info","isMeta":false,%Z%}"#
        }
        "agents_killed" => r#"{%H%,"type":"system","subtype":"agents_killed","isMeta":false,%Z%}"#,
        "scheduled_task_fire" => {
            r#"{%H%,"type":"system","subtype":"scheduled_task_fire","content":"Running scheduled task (Jan 1 9:00am)","isMeta":false,"taskId":"%x8%","cron":"0 9 * * *","prompt":"%T%",%Z%}"#
        }
        "api_error" => {
            r#"{%H%,"type":"system","subtype":"api_error","level":"error","error":{"message":"Connection error.","formatted":"%T%","connection":{"code":"ECONNRESET","message":"socket closed","isSSLError":false},"isNetworkDown":false,"rateLimits":null},"retryInMs":%n3%,"retryAttempt":1,"maxRetries":10,"source":"request_retry",%Z%}"#
        }
        "model_refusal_fallback" => {
            r#"{%H%,"type":"system","subtype":"model_refusal_fallback","content":"%T%","level":"info","trigger":"refusal","direction":"retry","originalModel":"claude-opus-5-5","fallbackModel":"claude-opus-4-8","requestId":"req_%x24%","apiRefusalCategory":"cyber","apiRefusalExplanation":null,"isMeta":false,%Z%}"#
        }
        _ => return None,
    })
}

fn stamp(key: &str) -> Option<&'static str> {
    Some(match key {
        "last-prompt" => {
            r#"{"type":"last-prompt","lastPrompt":"%T%","leafUuid":"%tail%","sessionId":"%S%"}"#
        }
        "mode" => r#"{"type":"mode","mode":"normal","sessionId":"%S%"}"#,
        "permission-mode" => {
            r#"{"type":"permission-mode","permissionMode":"bypassPermissions","sessionId":"%S%"}"#
        }
        "ai-title" => r#"{"type":"ai-title","aiTitle":"%T%","sessionId":"%S%"}"#,
        "agent-name" => r#"{"type":"agent-name","agentName":"%T%","sessionId":"%S%"}"#,
        "custom-title" => r#"{"type":"custom-title","customTitle":"%T%","sessionId":"%S%"}"#,
        "atis-latch" => r#"{"type":"atis-latch","atis":"latched","sessionId":"%S%"}"#,
        "bridge-session" => {
            r#"{"type":"bridge-session","sessionId":"%S%","bridgeSessionId":"cse_%x24%","lastSequenceNum":%n3%,"ownerAccountUuid":"00000000-0000-4000-8000-000000000002","ownerOrganizationUuid":"00000000-0000-4000-8000-000000000001"}"#
        }
        "session-owner" => {
            r#"{"type":"session-owner","sessionId":"%S%","accountUuid":"00000000-0000-4000-8000-000000000002","organizationUuid":"00000000-0000-4000-8000-000000000001","via":"oauth"}"#
        }
        "history-suppression" => {
            r#"{"type":"history-suppression","cause":"compaction","ts":"%ts%","sessionId":"%S%"}"#
        }
        "frame-link" => {
            r#"{"type":"frame-link","sessionId":"%S%","artifactCount":%n1%,"timestamp":"%ts%"}"#
        }
        "pr-link" => {
            r#"{"type":"pr-link","sessionId":"%S%","prNumber":42,"prUrl":"https://example.com/dev/proj/pull/42","prRepository":"dev/proj","timestamp":"%ts%"}"#
        }
        "artifact-comment-monitor" => {
            r#"{"type":"artifact-comment-monitor","sessionId":"%S%","v":1,"artifacts":{"a_%x8%":{"note":"%T%"}}}"#
        }
        "artifact-autoreact-ledger" => {
            r#"{"type":"artifact-autoreact-ledger","sessionId":"%S%","v":1,"accountUuid":"00000000-0000-4000-8000-000000000002","artifacts":{"a_%x8%":{"note":"%T%"}}}"#
        }
        "file-history-snapshot" => {
            r#"{"type":"file-history-snapshot","messageId":"%uuid%","snapshot":{"messageId":"%uuid%","trackedFileBackups":{%Lbackup%},"timestamp":"%ts%"},"isSnapshotUpdate":false}"#
        }
        "file-history-delta" => {
            r#"{"type":"file-history-delta","messageId":"%uuid%","snapshotMessageId":"%uuid%","trackingPath":"src/mod_%n2%.rs","backup":{"backupFileName":null,"version":1,"backupTime":"%ts%","realParentDir":"/Users/dev/proj/src"},"timestamp":"%ts%"}"#
        }
        "cost-state" => {
            r#"{"type":"cost-state","sessionId":"%S%","totalCostUSD":%n2%.5,"totalAPIDuration":%n6%,"totalAPIDurationWithoutRetries":%n6%,"totalToolDuration":%n6%,"totalLinesAdded":%n3%,"totalLinesRemoved":%n3%,"totalDuration":%n6%,"startTime":1767225600000,"modelUsage":{"claude-opus-5-5":{"inputTokens":%n5%,"outputTokens":%n5%,"cacheReadInputTokens":%n6%,"cacheCreationInputTokens":%n6%,"webSearchRequests":0,"costUSD":%n2%.5,"contextWindow":200000}},"hasUnknownModelCost":false}"#
        }
        "queue-operation/enqueue+c" => {
            r#"{"type":"queue-operation","operation":"enqueue","timestamp":"%ts%","sessionId":"%S%","content":"%T%"}"#
        }
        "queue-operation/remove+c" => {
            r#"{"type":"queue-operation","operation":"remove","timestamp":"%ts%","sessionId":"%S%","content":"%T%","reason":"absorbed_mid_turn"}"#
        }
        "queue-operation/popAll+c" => {
            r#"{"type":"queue-operation","operation":"popAll","timestamp":"%ts%","sessionId":"%S%","content":"%T%"}"#
        }
        "queue-operation/dequeue" => {
            r#"{"type":"queue-operation","operation":"dequeue","timestamp":"%ts%","sessionId":"%S%"}"#
        }
        _ => return None,
    })
}

fn request(key: &str) -> Option<&'static str> {
    Some(match key {
        "api-request" => {
            r#"{"type":"api-request","sessionId":"%S%","timestamp":"%ts%","id":"%uuid%","querySource":"repl_main_thread","shapeHash":"%x64%","params":{"model":"claude-opus-5-5","betas":["context-management-2025-06-27","interleaved-thinking-2025-05-14","%T%"],"max_tokens":64000,"thinking":{"type":"adaptive","display":"summarized"},"context_management":{"edits":[{"type":"clear_thinking_20251015","keep":"all"}]},"output_config":{"effort":"high"}},"thread":{"type":"main"},"echoWireToolInputs":false,"keep":%n3%,"tail":["%x64%","%x64%"],"cacheControl":[{"path":["messages",%n3%,"content",0],"value":{"type":"ephemeral","ttl":"1h"}}]}"#
        }
        "api-request-shape" => {
            r#"{"type":"api-request-shape","sessionId":"%S%","timestamp":"%ts%","shapeHash":"%x64%","shape":{"system":[{"type":"text","text":"%T%"}],"tools":[%Lschema%]}}"#
        }
        "api-request-route" => {
            r#"{"type":"api-request-route","sessionId":"%S%","provider":"anthropic","credential":"oauth"}"#
        }
        "data-flow-records" => {
            r#"{"type":"data-flow-records","sessionId":"%S%","v":1,"records":[%Lflow%]}"#
        }
        "data-flow-incomplete" => {
            r#"{"type":"data-flow-incomplete","sessionId":"%S%","v":1,"codes":[3]}"#
        }
        "call-started" => {
            r#"{"type":"call-started","sessionId":"%S%","timestamp":"%ts%","toolUseId":"%tool%","name":"Bash","input":{"command":"%T%"},"promptUuid":"%uuid%","lastRowUuid":"%tail%"}"#
        }
        "tools-used" => r#"{"type":"tools-used","sessionId":"%S%","tools":[%Lname%]}"#,
        "derived-from" => {
            r#"{"type":"derived-from","sessionId":"%S%","v":1,"sessions":[{"type":"session","id":"%uuid%","via":"resume"}]}"#
        }
        _ => return None,
    })
}

/// The stored request messages: what was sent to the API, as content blocks.
pub(super) const BLOBS: [&str; 3] = [
    r#"{"type":"api-request-blob","sessionId":"%S%","hash":"%x64%","message":{"role":"assistant","content":[{"type":"text","text":"%T%"}]}}"#,
    r#"{"type":"api-request-blob","sessionId":"%S%","hash":"%x64%","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"%tool%","content":"%T%"}]}}"#,
    r#"{"type":"api-request-blob","sessionId":"%S%","hash":"%x64%","message":{"role":"assistant","content":[{"type":"thinking","thinking":"%T%","signature":"%B%"},{"type":"tool_use","id":"%tool%","name":"Bash","input":{"command":"%T%"}}]}}"#,
];

/// The stored request message of a turn that carried an image.
pub(super) const IMAGE_BLOB: &str = r#"{"type":"api-request-blob","sessionId":"%S%","hash":"%x64%","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"%tool%","content":[{"type":"image","source":{"type":"base64","media_type":"image/png","data":"iVBORw0KGgoAAAANSUhEUgAA%B%"}}]}]}}"#;

fn injected(key: &str) -> Option<&'static str> {
    Some(match key {
        "user:str!meta" => {
            r#"{%H%,"type":"user","message":{"role":"user","content":"<system-reminder>\n%T%\n</system-reminder>"},"isMeta":true,"turnCompanion":true,%Z%}"#
        }
        "user:text!meta" => {
            r#"{%H%,"type":"user","message":{"role":"user","content":[{"type":"text","text":"Base directory for this skill: /Users/dev/.claude/skills/alpha\n\n%T%"}]},"isMeta":true,"turnCompanion":true,"sourceToolUseID":"%tool%",%Z%}"#
        }
        "user:image!meta" => {
            r#"{%H%,"type":"user","message":{"role":"user","content":[{"type":"image","source":{"type":"base64","media_type":"image/png","data":"iVBORw0KGgoAAAANSUhEUgAA%B%"}}]},"isMeta":true,%Z%}"#
        }
        "user:text" => {
            r#"{%H%,"type":"user","message":{"role":"user","content":[{"type":"text","text":"[Request interrupted by user]"}]},"interruptedMessageId":"msg_%x24%",%Z%}"#
        }
        "assistant:fallback" => {
            r#"{%H%,"message":{"model":"claude-opus-4-8","id":"msg_%x24%","type":"message","role":"assistant","content":[{"type":"fallback","from":{"model":"claude-opus-5-5"},"to":{"model":"claude-opus-4-8"}}],"stop_reason":null,"stop_sequence":null,"usage":{"input_tokens":%n2%,"cache_creation_input_tokens":%n4%,"cache_read_input_tokens":%n5%,"output_tokens":%n3%}},"requestId":"req_%x24%","type":"assistant",%Z%}"#
        }
        _ => return None,
    })
}
