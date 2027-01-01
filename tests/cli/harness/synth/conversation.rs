//! The order of a transcript: turns, API messages, tool calls, compactions, rewinds.
//!
//! The plan says how many lines of each shape to write. This module walks a fixed number of
//! steps, one API message each, and gives every step its share of what is left, so the
//! counts come out exact however long the transcript is and nothing is held but the calls of
//! one message and the background work still running.

use std::collections::VecDeque;
use std::io::Result;

use super::calls::{assistant, result_line, use_line, Call, Tool, QUESTIONS};
use super::openers::{
    AGENT_MESSAGE, BOUNDARY, DEQUEUE, ENQUEUE, LANE_PROMPT, NOTICE, NOTICE_FIXED, PERSON, PICTURE,
    QUEUED, QUEUED_FIXED, REMOVE, SUMMARY, TEAMMATE,
};
use super::sizes::{due, Kind, Quota};
use super::writer::{iso, Counts, Parent, Writer};
use super::{attachments, lines};

/// The lanes this transcript starts.
#[derive(Default)]
pub(super) struct Spawns {
    /// Agent ids of the built-in lanes.
    pub(super) agents: Vec<String>,
    /// Ids of the workflow runs.
    pub(super) runs: Vec<String>,
}

/// The tool_use id of the call that starts built-in lane `i`.
pub(super) fn agent_call_id(i: usize) -> String {
    format!("toolu_a{i:023}")
}

/// What a finished transcript tells the rest of the tree.
pub(super) struct Told {
    pub(super) counts: Counts,
    /// The instant each built-in lane was started; shorter than the lane list when the
    /// transcript had too few calls to start them all.
    pub(super) agents_at: Vec<u64>,
    pub(super) runs_at: Vec<u64>,
    /// Lines of the elicitation sidecar, and how many of its keys no marker resolves.
    pub(super) sidecar: Vec<String>,
    pub(super) unresolved: u64,
}

/// Work in the background whose completion has not been delivered.
struct Running {
    task: String,
    call: String,
    /// What the completion's summary says, as it stands inside a JSON string.
    done: &'static str,
}

/// A turn the person will rewind past.
struct Branch {
    fork: Option<String>,
    answered: bool,
}

/// The quotas of the shapes that carry the conversation.
struct Parts {
    text: Quota,
    picture: Quota,
    notice: Quota,
    peer: Quota,
    thinking: Quota,
    say: Quota,
    call: Quota,
    result: Quota,
    shot: Quota,
    boundary: Quota,
    summary: Quota,
    queued: Quota,
}

/// Shapes the harness writes right after a compaction, because the summary replaced the
/// records that first carried them.
const AFTER_COMPACTION: [&str; 8] = [
    "attachment/plan_file_reference",
    "attachment/invoked_skills",
    "attachment/compact_file_reference",
    "attachment/instructions",
    "attachment/session_context",
    "attachment/environment",
    "attachment/model",
    "attachment/date",
];

pub(super) struct Talk<'f> {
    w: Writer<'f>,
    kind: Kind,
    parts: Parts,
    after: Vec<Quota>,
    ambient: Vec<Quota>,
    spawns: Spawns,
    told: Told,
    running: VecDeque<Running>,
    branch: Option<Branch>,
    /// Questions still to be answered, and still to be dismissed.
    answers: u64,
    dismissals: u64,
    replays: u64,
}

fn take(all: &mut Vec<Quota>, key: &'static str) -> Quota {
    match all.iter().position(|q| q.key == key) {
        Some(i) => all.remove(i),
        None => Quota::none(key),
    }
}

impl<'f> Talk<'f> {
    pub(super) fn new(w: Writer<'f>, kind: Kind, mut all: Vec<Quota>, spawns: Spawns) -> Talk<'f> {
        let main = kind == Kind::Main;
        let queued = if main {
            "attachment/queued_command"
        } else {
            ""
        };
        let parts = Parts {
            text: take(&mut all, "user:str!text"),
            picture: take(&mut all, "user:image+text"),
            notice: take(&mut all, "user:str!notif"),
            peer: take(&mut all, "user:str!peer"),
            thinking: take(&mut all, "assistant:thinking"),
            say: take(&mut all, "assistant:text"),
            call: take(&mut all, "assistant:tool_use"),
            result: take(&mut all, "user:tool_result"),
            shot: take(&mut all, "user:tool_result+img"),
            boundary: take(&mut all, "system/compact_boundary"),
            summary: take(&mut all, "user:str!summary"),
            queued: take(&mut all, queued),
        };
        let coupled = parts.boundary.left() > 0;
        let (after, mut ambient): (Vec<_>, Vec<_>) = all
            .into_iter()
            .partition(|q| coupled && AFTER_COMPACTION.contains(&q.key));
        let calls = parts.result.left();
        if main {
            // What the paired lines do not use is written on its own.
            let paired = parts.notice.left() + parts.queued.left();
            for q in &mut ambient {
                q.give(match q.key {
                    "queue-operation/enqueue+c" => paired,
                    "queue-operation/dequeue" => parts.notice.left(),
                    "queue-operation/remove+c" => parts.queued.left(),
                    _ => 0,
                });
            }
        }
        Talk {
            w,
            kind,
            parts,
            after,
            ambient,
            spawns,
            told: Told {
                counts: Counts::default(),
                agents_at: Vec::new(),
                runs_at: Vec::new(),
                sidecar: Vec::new(),
                unresolved: 0,
            },
            running: VecDeque::new(),
            branch: None,
            answers: if main { (calls / 100).clamp(1, 6) } else { 0 },
            dismissals: if main { (calls / 10).clamp(4, 45) } else { 0 },
            replays: if main { (calls / 1000).max(2) } else { 0 },
        }
    }

    /// Write the whole transcript.
    pub(super) fn run(mut self) -> Result<Told> {
        let p = &self.parts;
        let openers = p.text.left() + p.picture.left() + p.notice.left() + p.peer.left();
        let steps = ((p.result.left() + p.shot.left()) * 4 / 5)
            .max(p.thinking.left())
            .max(p.say.left())
            .max(openers + p.boundary.left())
            .max(1);
        for step in 0..steps {
            let left = steps - step;
            self.openers(left)?;
            self.compaction(left)?;
            self.answered(left)?;
            self.message(left)?;
            self.around(left)?;
        }
        while let Some(job) = self.running.pop_front() {
            self.notice(&job)?;
        }
        self.closing()?;
        self.told.counts = self.w.finish()?;
        Ok(self.told)
    }

    fn openers(&mut self, left: u64) -> Result<()> {
        if self.w.counts.turns == 0 {
            self.person(false)?;
        }
        for _ in 0..self.parts.text.due(&mut self.w.rng, left) {
            self.person(false)?;
        }
        for _ in 0..self.parts.picture.due(&mut self.w.rng, left) {
            self.person(true)?;
        }
        // A rewind reaches back over whole turns of the person's own, so nothing else opens
        // a turn on a branch that is about to be left.
        if self.branch.is_some() {
            return Ok(());
        }
        for _ in 0..self.parts.peer.due(&mut self.w.rng, left) {
            let meta = self.w.rng.below(2) == 0;
            let size = self.parts.peer.next_size();
            let line = if meta { AGENT_MESSAGE } else { TEAMMATE };
            self.w.emit("user", line, size, &[], &Parent::Tail)?;
            self.w.counts.turns += 1;
        }
        for _ in 0..self.parts.notice.due(&mut self.w.rng, left) {
            if let Some(job) = self.running.pop_front() {
                self.notice(&job)?;
            }
        }
        Ok(())
    }

    /// A message the person typed. When the last one opened a branch to rewind past, this
    /// one is its resend: it hangs where that one hung.
    fn person(&mut self, picture: bool) -> Result<()> {
        let mut fork = self.w.tail.clone();
        if let Some(branch) = self.branch.take().filter(|b| b.answered) {
            fork = branch.fork;
            self.w.counts.turns -= 1;
            self.w.counts.rewound_turns += 1;
            self.w.cut_ring();
        }
        let (line, size) = match (picture, self.kind) {
            (true, _) => (PICTURE, self.parts.picture.next_size()),
            (false, Kind::Main) => (PERSON, self.parts.text.next_size()),
            (false, Kind::Lane) => (LANE_PROMPT, self.parts.text.next_size()),
        };
        self.w.counts.images += u64::from(picture);
        self.w
            .emit("user", line, size, &[], &Parent::Under(fork.as_deref()))?;
        self.w.counts.turns += 1;
        // One turn in fifteen, and every turn until the first rewind has happened.
        let leave = self.w.counts.rewound_turns == 0 || self.w.rng.below(15) == 0;
        if self.kind == Kind::Main && fork.is_some() && leave {
            self.w.cut_ring();
            self.branch = Some(Branch {
                fork,
                answered: false,
            });
        }
        Ok(())
    }

    /// The completion of background work: queued, taken off the queue, delivered.
    fn notice(&mut self, job: &Running) -> Result<()> {
        let size = self.parts.notice.next_size();
        let more = self.w.text(size.saturating_sub(NOTICE_FIXED));
        let Running { task, call, done } = job;
        let body = format!(
            r#"<task-notification>\n<task-id>{task}</task-id>\n<tool-use-id>{call}</tool-use-id>\n<status>completed</status>\n<summary>{done}</summary>\n</task-notification>\n{more}"#
        );
        self.w
            .emit("queue-operation", ENQUEUE, 0, &[&body], &Parent::Tail)?;
        self.w
            .emit("queue-operation", DEQUEUE, 0, &[], &Parent::Tail)?;
        self.w.emit("user", NOTICE, 0, &[&body], &Parent::Tail)?;
        self.branch = None;
        self.w.counts.turns += 1;
        Ok(())
    }

    fn compaction(&mut self, left: u64) -> Result<()> {
        for _ in 0..self.parts.boundary.due(&mut self.w.rng, left) {
            let boundaries = self.parts.boundary.left();
            let before = self.w.tail.clone().unwrap_or_default();
            self.branch = None;
            let size = self.parts.boundary.next_size();
            self.w
                .emit("system", BOUNDARY, size, &[&before], &Parent::Under(None))?;
            let size = self.parts.summary.next_size();
            self.w.emit("user", SUMMARY, size, &[], &Parent::Tail)?;
            self.w.cut_ring();
            self.w.counts.compactions += 1;
            for i in 0..self.after.len() {
                for _ in 0..self.after[i].due(&mut self.w.rng, boundaries) {
                    plain(&mut self.w, &mut self.after[i])?;
                }
            }
        }
        Ok(())
    }

    /// A question the person answered. The answer is their message, so it opens a turn and
    /// has an API message to itself.
    fn answered(&mut self, left: u64) -> Result<()> {
        for _ in 0..due(&mut self.w.rng, self.answers, left) {
            self.answers -= 1;
            self.branch = None;
            let (msg, req, usage) = self.ids();
            let (size, id) = (self.parts.call.next_size(), self.fresh_id());
            let call = self.call(Tool::AskAnswered, id, size, [&msg, &req, &usage])?;
            let size = self.parts.result.next_size();
            self.result(&call, size)?;
        }
        Ok(())
    }

    /// The hook's record of a question. A dismissed one fires no second hook, so its key
    /// stays unresolved here although the transcript holds the result.
    fn sidecar(&mut self, key: &str, resolved: bool) {
        let (ts, session) = (iso(self.w.now()), self.w.session().to_owned());
        let uuid = self.w.rng.uuid();
        self.told.sidecar.push(format!(
            r#"{{"type":"assistant","uuid":"{uuid}","timestamp":"{ts}","sessionId":"{session}","cwd":"/Users/dev/proj","isSidechain":false,"message":{{"role":"assistant","stop_reason":"tool_use","content":[{{"type":"tool_use","id":"{key}","name":"AskUserQuestion","input":{QUESTIONS}}}]}},"csift":"elicitation-marker-v1","csiftPhase":"pending","csiftKind":"AskUserQuestion","csiftKey":"{key}","csiftHookEvent":"PreToolUse","hookInput":{{}}}}"#
        ));
        if resolved {
            let uuid = self.w.rng.uuid();
            self.told.sidecar.push(format!(
                r#"{{"type":"csift-elicitation-resolved","uuid":"{uuid}","timestamp":"{ts}","sessionId":"{session}","csift":"elicitation-marker-v1","csiftPhase":"resolved","csiftKind":"AskUserQuestion","csiftKey":"{key}"}}"#
            ));
        } else {
            self.told.unresolved += 1;
        }
    }

    /// The message id, request id and usage object every record of one API message repeats.
    fn ids(&mut self) -> (String, String, String) {
        let rng = &mut self.w.rng;
        let (fresh, cached, out) = (rng.below(900), rng.below(400_000), 20 + rng.below(3000));
        let input = 1 + rng.below(9);
        let usage = format!(
            r#"{{"input_tokens":{input},"cache_creation_input_tokens":{fresh},"cache_read_input_tokens":{cached},"output_tokens":{out},"server_tool_use":{{"web_search_requests":0,"web_fetch_requests":0}},"service_tier":"standard","cache_creation":{{"ephemeral_1h_input_tokens":{fresh},"ephemeral_5m_input_tokens":0}},"speed":"standard"}}"#
        );
        (
            format!("msg_{}", rng.hex(24)),
            format!("req_{}", rng.hex(24)),
            usage,
        )
    }

    fn fresh_id(&mut self) -> String {
        format!("toolu_{}", self.w.rng.hex(24))
    }

    /// One API message: thinking, text, its calls in parallel, then the calls' results.
    fn message(&mut self, left: u64) -> Result<()> {
        let thinking = self.parts.thinking.due(&mut self.w.rng, left);
        let say = self.parts.say.due(&mut self.w.rng, left);
        let shots = self.parts.shot.due(&mut self.w.rng, left);
        let burst = if self.w.rng.below(20) == 0 { 3 } else { 0 };
        let plain = (self.parts.result.due(&mut self.w.rng, left) + burst)
            .min(self.parts.result.left().saturating_sub(self.answers));
        if thinking + say + shots + plain == 0 {
            return Ok(());
        }
        let (msg, req, usage) = self.ids();
        let ids = [msg.as_str(), req.as_str(), usage.as_str()];
        for _ in 0..thinking {
            // One thinking block in eight comes back signed and without its text.
            let block = if self.w.rng.below(8) == 0 {
                r#"{"type":"thinking","thinking":"","signature":"%B%"}"#
            } else {
                r#"{"type":"thinking","thinking":"%T%","signature":"%B%"}"#
            };
            let size = self.parts.thinking.next_size();
            self.w.emit(
                "assistant",
                &assistant(block, "null"),
                size,
                &ids,
                &Parent::Tail,
            )?;
        }
        let stop = if shots + plain == 0 {
            r#""end_turn""#
        } else {
            "null"
        };
        for _ in 0..say {
            let line = assistant(r#"{"type":"text","text":"%T%"}"#, stop);
            let size = self.parts.say.next_size();
            self.w.emit("assistant", &line, size, &ids, &Parent::Tail)?;
        }
        let mut calls = Vec::new();
        for i in 0..shots + plain {
            let size = self.parts.call.next_size();
            let (tool, answer) = if i < shots {
                (Tool::ReadImage, self.parts.shot.next_size())
            } else {
                let answer = self.parts.result.next_size();
                (self.pick(size, answer, left), answer)
            };
            let id = match tool {
                Tool::Agent(n) => agent_call_id(n),
                _ => self.fresh_id(),
            };
            calls.push((self.call(tool, id, size, ids)?, answer));
        }
        if let Some(branch) = &mut self.branch {
            branch.answered = true;
        }
        for (call, size) in calls {
            self.result(&call, size)?;
        }
        Ok(())
    }

    /// The tool of an ordinary call, given the sizes its two lines should have. A tool whose
    /// result is a fixed sentence takes only a call with a short result, or the plan's sizes
    /// would be lost.
    fn pick(&mut self, size: usize, answer: usize, left: u64) -> Tool {
        let agents = self.spawns.agents.len() - self.told.agents_at.len();
        // Each call here is one slot, and every later call of the transcript is another.
        let slots = self.parts.result.left() + 1;
        if due(&mut self.w.rng, agents as u64, slots) > 0 {
            return Tool::Agent(self.told.agents_at.len());
        }
        if answer >= 1100 {
            return match self.w.rng.below(10) {
                0..=3 if size < 1500 => Tool::Read,
                4..=5 => Tool::Edit,
                6 => Tool::Write,
                _ => Tool::Bash,
            };
        }
        let runs = self.spawns.runs.len() - self.told.runs_at.len();
        if due(&mut self.w.rng, 4 * runs as u64, left) > 0 {
            return Tool::Workflow(self.told.runs_at.len());
        }
        if size < 2000 && due(&mut self.w.rng, 12 * self.dismissals, left) > 0 {
            self.dismissals -= 1;
            return Tool::AskDismissed;
        }
        if (self.running.len() as u64) < self.parts.notice.left().min(4) {
            return Tool::Background;
        }
        Tool::Bash
    }

    fn call(&mut self, tool: Tool, id: String, size: usize, ids: [&str; 3]) -> Result<Call> {
        let value = match tool {
            Tool::Background => {
                let task = format!("b{}", self.w.rng.hex(8));
                self.running.push_back(Running {
                    task: task.clone(),
                    call: id.clone(),
                    done: r#"Background command \"Build in the background\" completed (exit code 0)"#,
                });
                self.w.counts.background_shells += 1;
                task
            }
            Tool::Agent(n) => {
                self.told.agents_at.push(self.w.now());
                self.spawns.agents[n].clone()
            }
            Tool::Workflow(n) => {
                self.told.runs_at.push(self.w.now());
                self.running.push_back(Running {
                    task: self.spawns.runs[n].clone(),
                    call: id.clone(),
                    done: r#"Workflow \"sweep\" completed"#,
                });
                self.spawns.runs[n].clone()
            }
            Tool::ReadImage => {
                self.w.counts.images += 1;
                format!("view_{}", 10 + self.w.rng.below(90))
            }
            Tool::AskAnswered | Tool::AskDismissed => {
                self.sidecar(&id, tool == Tool::AskAnswered);
                String::new()
            }
            _ => format!("/Users/dev/proj/src/mod_{}.rs", 10 + self.w.rng.below(90)),
        };
        let vars = [ids[0], ids[1], ids[2], &value, &id];
        let record = self
            .w
            .emit("assistant", &use_line(tool), size, &vars, &Parent::Tail)?;
        self.w.tool.clone_from(&id);
        Ok(Call {
            tool,
            id,
            record,
            value,
        })
    }

    fn result(&mut self, call: &Call, size: usize) -> Result<()> {
        let vars = [call.id.as_str(), &call.record, &call.value];
        let under = Parent::Under(Some(&call.record));
        self.w
            .emit("user", &result_line(call.tool), size, &vars, &under)?;
        self.w.counts.turns += u64::from(call.tool == Tool::AskAnswered);
        Ok(())
    }

    /// Everything the harness writes between two messages.
    fn around(&mut self, left: u64) -> Result<()> {
        for q in &mut self.ambient {
            for _ in 0..q.due(&mut self.w.rng, left) {
                plain(&mut self.w, q)?;
            }
        }
        for _ in 0..self.parts.queued.due(&mut self.w.rng, left) {
            let size = self.parts.queued.next_size();
            let text = self.w.text((size.saturating_sub(QUEUED_FIXED) / 2).max(8));
            self.w
                .emit("queue-operation", ENQUEUE, 0, &[&text], &Parent::Tail)?;
            self.w
                .emit("queue-operation", REMOVE, 0, &[&text], &Parent::Tail)?;
            self.w
                .emit("attachment", QUEUED, 0, &[&text], &Parent::Tail)?;
        }
        if self.branch.is_none() && due(&mut self.w.rng, self.replays, left) > 0 {
            self.replays -= 1;
            self.w.replay()?;
        }
        Ok(())
    }

    /// The last reply, and on a main transcript the stamp that names it as the leaf.
    fn closing(&mut self) -> Result<()> {
        let (msg, req, usage) = self.ids();
        let line = assistant(r#"{"type":"text","text":"%T%"}"#, r#""end_turn""#);
        let size = self.parts.say.next_size().max(1000);
        self.w.emit(
            "assistant",
            &line,
            size,
            &[&msg, &req, &usage],
            &Parent::Tail,
        )?;
        if self.kind == Kind::Main {
            let stamp = lines::template("last-prompt").unwrap_or_default();
            self.w.emit("last-prompt", stamp, 280, &[], &Parent::Tail)?;
        }
        Ok(())
    }
}

/// One line of a shape that depends on nothing but the writer's own state.
fn plain(w: &mut Writer, q: &mut Quota) -> Result<()> {
    let size = q.next_size();
    let template = match q.key {
        "api-request-blob" if size > 150_000 => lines::IMAGE_BLOB,
        "api-request-blob" => lines::BLOBS[w.rng.below(if size < 700 { 2 } else { 3 }) as usize],
        key => attachments::template(key)
            .or_else(|| lines::template(key))
            .unwrap_or_else(|| panic!("no template for the shape {key}")),
    };
    w.counts.images += u64::from(q.key == "user:image!meta");
    let ty = q.key.split(['/', ':']).next().unwrap_or(q.key);
    w.emit(ty, template, size, &[], &Parent::Tail)?;
    Ok(())
}
