//! Templates of the `type:"attachment"` records, by payload type and hook event.

/// A whole attachment record around one payload.
macro_rules! att {
    ($payload:expr) => {
        concat!(
            r#"{%H%,"attachment":{"#,
            $payload,
            r#"},"type":"attachment",%Z%}"#
        )
    };
}

/// The same, with the text the harness made of the payload stored beside it.
macro_rules! rendered {
    ($payload:expr) => {
        concat!(
            r#"{%H%,"attachment":{"#,
            $payload,
            r#"},"type":"attachment",%Z%,"rendered":[{"content":"<system-reminder>\n%T%\n</system-reminder>"}]}"#
        )
    };
}

macro_rules! hook_success {
    ($event:literal, $name:literal) => {
        att!(concat!(
            r#""type":"hook_success","hookName":""#,
            $name,
            r#"","toolUseID":"%tool%","hookEvent":""#,
            $event,
            r#"","content":"","stdout":"%T%","stderr":"","exitCode":0,"command":"hooks/audit.sh","durationMs":%n2%"#
        ))
    };
}

macro_rules! hook_context {
    ($wrap:ident, $event:literal, $name:literal) => {
        $wrap!(concat!(
            r#""type":"hook_additional_context","content":["%T%"],"hookName":""#,
            $name,
            r#"","toolUseID":"%tool%","hookEvent":""#,
            $event,
            r#"""#
        ))
    };
}

/// The template of an attachment shape, or `None` for a key of another family.
pub(super) fn template(key: &str) -> Option<&'static str> {
    let name = key.strip_prefix("attachment/")?;
    hook(name)
        .or_else(|| listing(name))
        .or_else(|| prompt(name))
        .or_else(|| reminder(name))
}

fn hook(name: &str) -> Option<&'static str> {
    Some(match name {
        "hook_success:SessionStart" => hook_success!("SessionStart", "SessionStart:startup"),
        "hook_success:PreToolUse" => hook_success!("PreToolUse", "PreToolUse:Bash"),
        "hook_success:PostToolUse" => hook_success!("PostToolUse", "PostToolUse:Bash"),
        "hook_success:PostToolUseFailure" => {
            hook_success!("PostToolUseFailure", "PostToolUseFailure:Bash")
        }
        "hook_success:UserPromptSubmit" => hook_success!("UserPromptSubmit", "UserPromptSubmit"),
        "hook_success:Stop" => hook_success!("Stop", "Stop"),
        "hook_success:SubagentStart" => hook_success!("SubagentStart", "SubagentStart:worker"),
        "hook_success:SubagentStop" => hook_success!("SubagentStop", "SubagentStop:worker"),
        "hook_additional_context:SessionStart" => {
            hook_context!(rendered, "SessionStart", "SessionStart:startup")
        }
        "hook_additional_context:UserPromptSubmit" => {
            hook_context!(att, "UserPromptSubmit", "UserPromptSubmit")
        }
        "hook_additional_context:PreToolUse" => hook_context!(att, "PreToolUse", "PreToolUse:Bash"),
        "hook_additional_context:PostToolUse" => {
            hook_context!(att, "PostToolUse", "PostToolUse:Bash")
        }
        "hook_additional_context:PostToolUseFailure" => {
            hook_context!(att, "PostToolUseFailure", "PostToolUseFailure:Bash")
        }
        "hook_additional_context:SubagentStart" => {
            hook_context!(att, "SubagentStart", "SubagentStart:worker")
        }
        "hook_cancelled:PreToolUse" => att!(
            r#""type":"hook_cancelled","hookName":"PreToolUse:Bash","toolUseID":"%tool%","hookEvent":"PreToolUse","command":"%T%","durationMs":%n4%,"timedOut":true,"timeoutMs":5000"#
        ),
        "hook_blocking_error:Stop" => att!(
            r#""type":"hook_blocking_error","hookName":"Stop","toolUseID":"%tool%","hookEvent":"Stop","blockingError":{"blockingError":"%T%","command":"hooks/gate.sh"}"#
        ),
        _ => return None,
    })
}

fn listing(name: &str) -> Option<&'static str> {
    Some(match name {
        "skill_listing" => rendered!(
            r#""type":"skill_listing","content":"%T%","skillCount":2,"isInitial":true,"names":["alpha","beta"]"#
        ),
        "agent_listing_delta" => rendered!(
            r#""type":"agent_listing_delta","addedTypes":["worker"],"addedLines":["%T%"],"removedTypes":[],"isInitial":true,"showConcurrencyNote":false"#
        ),
        "deferred_tools_delta" => att!(
            r#""type":"deferred_tools_delta","addedNames":[%Lname%],"addedLines":["%T%"],"removedNames":[],"readdedNames":[]"#
        ),
        "deferred_tools_record" => {
            att!(r#""type":"deferred_tools_record","entries":[],"toolInputCopies":[%Lcopy%]"#)
        }
        "mcp_instructions_delta" => rendered!(
            r#""type":"mcp_instructions_delta","addedNames":["relay"],"addedBlocks":["%T%"],"removedNames":[]"#
        ),
        "invoked_skills" => rendered!(
            r#""type":"invoked_skills","skills":[{"name":"alpha","path":"userSettings:alpha","content":"%T%"}]"#
        ),
        "command_permissions" => {
            att!(r#""type":"command_permissions","allowedTools":["Bash(%T%)"]"#)
        }
        "structured_output" => {
            att!(r#""type":"structured_output","data":{"verdict":"holds","notes":"%T%"}"#)
        }
        _ => return None,
    })
}

fn prompt(name: &str) -> Option<&'static str> {
    Some(match name {
        "instructions" => rendered!(
            r#""type":"instructions","files":[{"path":"/Users/dev/proj/AGENTS.md","type":"Project","content":"%T%"}]"#
        ),
        "nested_memory" => rendered!(
            r#""type":"nested_memory","path":"/Users/dev/proj/src/AGENTS.md","content":{"path":"/Users/dev/proj/src/AGENTS.md","type":"Project","content":"%T%","contentDiffersFromDisk":false},"displayPath":"src/AGENTS.md""#
        ),
        "prompt_snapshot" => {
            att!(r#""type":"prompt_snapshot","systemPrompt":["%T%"],"tools":[%Lschema%]"#)
        }
        "session_context" => rendered!(
            r#""type":"session_context","context":{"userEmail":"dev@example.com","gitStatus":"%T%"}"#
        ),
        "environment" => rendered!(
            r#""type":"environment","snapshot":{"workingDirectory":"/Users/dev/proj","isWorktree":false,"isGitRepo":true,"additionalWorkingDirectories":[],"platform":"darwin","shell":"zsh","osVersion":"Darwin 24.6.0"}"#
        ),
        "model" => rendered!(
            r#""type":"model","identity":{"modelId":"claude-opus-5-5","marketingName":"Opus 5.5","knowledgeCutoff":"January 2026"},"text":"%T%""#
        ),
        "date" => rendered!(r#""type":"date","date":"2026-01-01""#),
        "date_change" => att!(r#""type":"date_change","newDate":"2026-01-02""#),
        "credential_org" => {
            att!(
                r#""type":"credential_org","organizationUuid":"00000000-0000-4000-8000-000000000001""#
            )
        }
        "file" => rendered!(
            r#""type":"file","filename":"/Users/dev/proj/src/mod_%n2%.rs","content":{"type":"text","file":{"filePath":"/Users/dev/proj/src/mod_10.rs","content":"%T%","numLines":1,"startLine":1,"totalLines":1}},"displayPath":"src/mod_10.rs""#
        ),
        "edited_text_file" => {
            att!(
                r#""type":"edited_text_file","filename":"/Users/dev/proj/src/mod_%n2%.rs","snippet":"%T%""#
            )
        }
        "compact_file_reference" => rendered!(
            r#""type":"compact_file_reference","filename":"/Users/dev/proj/src/mod_%n2%.rs","displayPath":"src/mod.rs""#
        ),
        "plan_file_reference" => rendered!(
            r#""type":"plan_file_reference","planFilePath":"/Users/dev/.claude/plans/amber-quiet-harbor.md","planContent":"%T%""#
        ),
        "diagnostics" => rendered!(
            r#""type":"diagnostics","files":[{"uri":"file:///Users/dev/proj/src/mod_%n2%.rs","diagnostics":[{"message":"%T%","severity":"Error"}]}],"isNew":true"#
        ),
        "read_truncation_notice" => {
            rendered!(r#""type":"read_truncation_notice","banner":"%T%","toolUseID":"%tool%""#)
        }
        _ => return None,
    })
}

fn reminder(name: &str) -> Option<&'static str> {
    Some(match name {
        "task_reminder" => rendered!(r#""type":"task_reminder","content":[%Ltask%],"itemCount":1"#),
        "total_tokens_reminder" => att!(r#""type":"total_tokens_reminder","text":"%T%""#),
        "batching_reminder_sent" => {
            att!(r#""type":"batching_reminder_sent","text":"%T%","model":"claude-opus-5-5""#)
        }
        "silent_turn_reminder" => att!(r#""type":"silent_turn_reminder","text":"%T%""#),
        "critical_system_reminder" => {
            rendered!(r#""type":"critical_system_reminder","content":"%T%""#)
        }
        "ultrathink_effort" => att!(r#""type":"ultrathink_effort""#),
        "workflow_keyword_request" => att!(r#""type":"workflow_keyword_request""#),
        "bash_output_audience_note" => {
            rendered!(r#""type":"bash_output_audience_note","toolUseID":"%tool%""#)
        }
        "remote_session_change" => rendered!(
            r#""type":"remote_session_change","commit":"%x8%","pr":"%T%","sendUserFileHint":false,"url":null"#
        ),
        "task_status" => rendered!(
            r#""type":"task_status","taskId":"a%x16%","taskType":"local_agent","description":"%T%","status":"running","deltaSummary":null,"outputFilePath":"/private/tmp/claude-501/-Users-dev-proj/%S%/tasks/a.output""#
        ),
        "thinking_drop" => att!(
            r#""type":"thinking_drop","requestId":"req_%x24%","model":"claude-opus-5-5","querySource":"repl_main_thread","thinkingBlocksSent":%n2%,"thinkingTurnsSent":%n2%,"newlyDropped":{"blockCount":1,"turnCount":1,"reason":"%T%"},"blockHashes":["%x16%"],"firstReportForThreadInProcess":false"#
        ),
        "session_cron_carry" => att!(
            r#""type":"session_cron_carry","tasks":[{"id":"%x8%","cron":"*/5 * * * *","prompt":"%T%","createdAt":1767225600000,"recurring":true}]"#
        ),
        "queued_command" => rendered!(
            r#""type":"queued_command","prompt":"%T%","commandMode":"prompt","timestamp":"%ts%""#
        ),
        _ => return None,
    })
}
