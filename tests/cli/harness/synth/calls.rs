//! Tool calls and their results: which tool a call names, and the two lines it leaves.

/// What a call does, and so which result shape answers it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Tool {
    Bash,
    /// A shell sent to the background; its completion arrives later as a notification.
    Background,
    Edit,
    Write,
    Read,
    /// A `Read` of a picture: the result carries the image twice.
    ReadImage,
    /// Starts the built-in lane of this index.
    Agent(usize),
    /// Starts the workflow run of this index.
    Workflow(usize),
    /// A question the person answered.
    AskAnswered,
    /// A question the person dismissed: the harness fires no hook for it, so the sidecar
    /// never learns that it closed.
    AskDismissed,
}

/// One call between its two lines.
pub(super) struct Call {
    pub(super) tool: Tool,
    pub(super) id: String,
    /// The uuid of the record that made the call.
    pub(super) record: String,
    /// Tool-specific value: a file path, a shell id, a lane id, a run id.
    pub(super) value: String,
}

/// The `name` and `input` of the call's `tool_use` block. `%3%` is [`Call::value`].
fn input(tool: Tool) -> (&'static str, &'static str) {
    match tool {
        Tool::Bash => (
            "Bash",
            r#"{"command":"cd /Users/dev/proj && cat > out/notes.txt <<'EOF'\n%T%\nEOF","description":"Save the notes"}"#,
        ),
        Tool::Background => (
            "Bash",
            r#"{"command":"cargo build --release # %T%","description":"Build in the background","run_in_background":true}"#,
        ),
        Tool::Edit => (
            "Edit",
            r#"{"replace_all":false,"file_path":"%3%","old_string":"%T%","new_string":"%T% revised"}"#,
        ),
        Tool::Write => ("Write", r#"{"file_path":"%3%","content":"%T%"}"#),
        Tool::Read => ("Read", r#"{"file_path":"%3%"}"#),
        Tool::ReadImage => ("Read", r#"{"file_path":"/Users/dev/proj/shots/%3%.png"}"#),
        Tool::Agent(_) => (
            "Agent",
            r#"{"description":"Review one module","prompt":"%T%","subagent_type":"general-purpose"}"#,
        ),
        Tool::Workflow(_) => ("Workflow", r#"{"description":"%T%","name":"sweep"}"#),
        Tool::AskAnswered | Tool::AskDismissed => ("AskUserQuestion", QUESTIONS),
    }
}

/// The input of every AskUserQuestion call, in the transcript and in the sidecar.
pub(super) const QUESTIONS: &str = r#"{"questions":[{"question":"Which layout should the table use?","header":"Layout","options":[{"label":"Wide","description":"One row per file"},{"label":"Narrow","description":"One row per folder"}],"multiSelect":false}]}"#;

/// The template of the `tool_use` line. Slots: `%0%` message id, `%1%` request id, `%2%`
/// usage, `%3%` the call's value, `%4%` the call's id.
pub(super) fn use_line(tool: Tool) -> String {
    let (name, input) = input(tool);
    assistant(
        &format!(
            r#"{{"type":"tool_use","id":"%4%","name":"{name}","input":{input},"caller":{{"type":"direct"}}}}"#
        ),
        r#""tool_use""#,
    )
}

/// An assistant record around one content block.
pub(super) fn assistant(block: &str, stop: &str) -> String {
    format!(
        r#"{{%H%,"message":{{"model":"claude-opus-5-5","id":"%0%","type":"message","role":"assistant","content":[{block}],"stop_reason":{stop},"stop_sequence":null,"usage":%2%}},"requestId":"%1%","effort":"high","type":"assistant",%Z%}}"#
    )
}

/// The content and the `toolUseResult` of a call's result. Slots: `%0%` the call's id,
/// `%1%` the calling record, `%2%` the call's value.
fn answer(tool: Tool) -> (&'static str, &'static str) {
    match tool {
        Tool::Bash => (
            r#""%T%","is_error":false"#,
            r#"{"stdout":"%T%","stderr":"","interrupted":false,"isImage":false,"noOutputExpected":false}"#,
        ),
        Tool::Background => (
            r#""Command running in background with ID: %2%. Output is being written to: /private/tmp/claude-501/-Users-dev-proj/%S%/tasks/%2%.output. You will be notified when it completes.","is_error":false"#,
            r#"{"stdout":"","stderr":"","interrupted":false,"isImage":false,"noOutputExpected":false,"backgroundTaskId":"%2%"}"#,
        ),
        Tool::Edit => (
            r#""The file %2% has been updated successfully.""#,
            r#"{"filePath":"%2%","oldString":"%T%","newString":"%T% revised","originalFile":null,"structuredPatch":[{"oldStart":%n2%,"oldLines":1,"newStart":%n2%,"newLines":1,"lines":["-%T%","+%T% revised"]}],"userModified":false,"replaceAll":false}"#,
        ),
        Tool::Write => (
            r#""File created successfully at: %2%""#,
            r#"{"type":"create","filePath":"%2%","content":"%T%","structuredPatch":[],"originalFile":null,"userModified":false}"#,
        ),
        Tool::Read => (
            r#""1\t%T%""#,
            r#"{"type":"text","file":{"filePath":"%2%","content":"%T%","numLines":1,"startLine":1,"totalLines":1}}"#,
        ),
        Tool::ReadImage => (
            r#"[{"type":"image","source":{"type":"base64","media_type":"image/png","data":"iVBORw0KGgoAAAANSUhEUgAA%B%"}}]"#,
            r#"{"type":"image","file":{"base64":"iVBORw0KGgoAAAANSUhEUgAA%B%","type":"image/png","originalSize":%n6%,"dimensions":{"originalWidth":1600,"originalHeight":900,"displayWidth":1600,"displayHeight":900}}}"#,
        ),
        Tool::Agent(_) => (
            r#"[{"type":"text","text":"%T%"}]"#,
            r#"{"status":"completed","agentId":"%2%","agentType":"general-purpose","content":[{"type":"text","text":"%T%"}],"totalDurationMs":%n6%,"totalTokens":%n5%,"totalToolUseCount":%n2%}"#,
        ),
        Tool::Workflow(_) => (
            r#""Workflow launched in background. Run ID: %2%""#,
            r#"{"status":"async_launched","runId":"%2%","workflowName":"sweep"}"#,
        ),
        Tool::AskAnswered => (
            r#""Your questions have been answered: \"Which layout should the table use?\"=\"Wide\". You can now continue with these answers in mind.""#,
            r#"{"questions":[{"question":"Which layout should the table use?","header":"Layout","options":[{"label":"Wide","description":"One row per file"},{"label":"Narrow","description":"One row per folder"}],"multiSelect":false}],"answers":{"Which layout should the table use?":"Wide"}}"#,
        ),
        Tool::AskDismissed => (
            r#""The user doesn't want to proceed with this tool use. The tool use was rejected (eg. if it was a file edit, the new_string was NOT written to the file). STOP what you are doing and wait for the user to tell you how to proceed.","is_error":true"#,
            r#""User rejected tool use""#,
        ),
    }
}

/// The template of the `tool_result` line.
pub(super) fn result_line(tool: Tool) -> String {
    let (content, result) = answer(tool);
    format!(
        r#"{{%H%,"type":"user","message":{{"role":"user","content":[{{"tool_use_id":"%0%","type":"tool_result","content":{content}}}]}},"toolUseResult":{result},"sourceToolAssistantUUID":"%1%",%Z%}}"#
    )
}
