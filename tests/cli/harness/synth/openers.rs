//! Templates of the lines that open a turn or stand around one: what a person, a peer or a
//! finished background task says, the queue lines beside it, and a compaction's two records.

pub(super) const PERSON: &str = r#"{%H%,"type":"user","message":{"role":"user","content":"%T%"},"permissionMode":"bypassPermissions","origin":{"kind":"human"},"promptSource":"typed",%Z%}"#;
pub(super) const LANE_PROMPT: &str =
    r#"{%H%,"type":"user","message":{"role":"user","content":"%T%"},%Z%}"#;
pub(super) const PICTURE: &str = r#"{%H%,"type":"user","message":{"role":"user","content":[{"type":"text","text":"Look at this picture"},{"type":"image","source":{"type":"base64","media_type":"image/png","data":"iVBORw0KGgoAAAANSUhEUgAA%B%"}}]},"imagePasteIds":[1],"permissionMode":"bypassPermissions","origin":{"kind":"human"},"promptSource":"typed",%Z%}"#;
pub(super) const NOTICE: &str = r#"{%H%,"type":"user","message":{"role":"user","content":"%0%"},"permissionMode":"bypassPermissions","origin":{"kind":"task-notification"},"promptSource":"system",%Z%}"#;
pub(super) const TEAMMATE: &str = r#"{%H%,"type":"user","message":{"role":"user","content":"Another Claude session sent a message:\n<teammate-message teammate_id=\"scout\" color=\"green\">\n%T%\n</teammate-message>"},%Z%}"#;
pub(super) const AGENT_MESSAGE: &str = r#"{%H%,"type":"user","message":{"role":"user","content":"Another Claude session sent a message:\n<agent-message from=\"scout\">\n%T%\n</agent-message>"},"isMeta":true,"origin":{"kind":"peer","from":"scout","name":"scout"},"promptSource":"system",%Z%}"#;
pub(super) const BOUNDARY: &str = r#"{%H%,"logicalParentUuid":"%0%","type":"system","subtype":"compact_boundary","content":"Conversation compacted","isMeta":false,"level":"info","compactMetadata":{"trigger":"auto","preTokens":%n6%,"postTokens":%n5%,"durationMs":%n5%,"cumulativeDroppedTokens":%n6%,"preCompactDiscoveredTools":[%Lname%]},%Z%}"#;
pub(super) const SUMMARY: &str = r#"{%H%,"type":"user","message":{"role":"user","content":"This session is being continued from a previous conversation that ran out of context. The summary below covers the earlier portion of the conversation.\n\n%T%"},"isVisibleInTranscriptOnly":true,"isCompactSummary":true,%Z%}"#;
pub(super) const ENQUEUE: &str = r#"{"type":"queue-operation","operation":"enqueue","timestamp":"%ts%","sessionId":"%S%","content":"%0%"}"#;
pub(super) const REMOVE: &str = r#"{"type":"queue-operation","operation":"remove","timestamp":"%ts%","sessionId":"%S%","content":"%0%","reason":"absorbed_mid_turn"}"#;
pub(super) const DEQUEUE: &str =
    r#"{"type":"queue-operation","operation":"dequeue","timestamp":"%ts%","sessionId":"%S%"}"#;
pub(super) const QUEUED: &str = r#"{%H%,"attachment":{"type":"queued_command","prompt":"%0%","commandMode":"prompt","timestamp":"%ts%","origin":{"kind":"human"}},"type":"attachment",%Z%,"rendered":[{"content":"<system-reminder>\nThe user sent a new message while you were working:\n%0%\n</system-reminder>"}]}"#;

/// Bytes of [`QUEUED`] and of [`NOTICE`] that are not the shared text.
pub(super) const QUEUED_FIXED: usize = 780;
pub(super) const NOTICE_FIXED: usize = 930;
