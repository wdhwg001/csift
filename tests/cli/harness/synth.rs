//! A whole Claude Code projects tree, written from a seed and a size.
//!
//! The tests need transcripts with the shape of a long real session, and no real session can
//! enter the repository. So the repository holds two size tables (shape names, weights and
//! size quantiles) and this generator, which turns them into a main transcript, its lanes,
//! workflow runs and an elicitation sidecar. The same [`Spec`] gives byte-identical files.
//! It writes a line at a time, so a tree of any size needs the memory of its longest line.
//!
//! Left out: a compaction's preserved messages, tool output moved to a file, teammate lanes,
//! and edits that apply to the text an earlier write left.

mod attachments;
mod calls;
mod conversation;
mod filler;
mod lane_sizes;
mod lines;
mod main_sizes;
mod openers;
mod rng;
mod sizes;
mod template;
mod writer;

use std::io::{Result, Write as _};
use std::path::{Path, PathBuf};

use conversation::{agent_call_id, Spawns, Talk, Told};
use filler::Filler;
use rng::Rng;
use sizes::{plan, Kind};
use writer::{iso, Counts, Writer, EPOCH_MS};

pub(crate) const SYNTH_SESSION: &str = "11111111-2222-4333-8444-555555555555";
const PROJECT: &str = "-Users-dev-proj";

/// Lanes per workflow run.
const RUN_LANES: usize = 20;

/// What to write.
#[derive(Clone, Copy)]
pub(crate) struct Spec {
    pub(crate) seed: u64,
    pub(crate) main_bytes: u64,
    pub(crate) lanes: usize,
    pub(crate) lane_bytes: u64,
}

/// What was written, by the generator's own count.
pub(crate) struct Manifest {
    pub(crate) main: Counts,
    /// All lanes together.
    pub(crate) lanes: Counts,
    pub(crate) builtin_lanes: usize,
    pub(crate) workflow_lanes: usize,
    pub(crate) runs: usize,
    /// Built-in lanes whose starting call is in the main transcript.
    pub(crate) linked_lanes: usize,
    /// Keys the elicitation sidecar holds open although the main transcript closed them.
    pub(crate) unresolved_asks: u64,
}

impl Manifest {
    pub(crate) fn json(&self) -> serde_json::Value {
        let counts = |c: &Counts| {
            serde_json::json!({
                "bytes": c.bytes,
                "lines": c.lines,
                "line_types": c.types,
                "turns": c.turns,
                "rewound_turns": c.rewound_turns,
                "compactions": c.compactions,
                "replay_copies": c.replay_copies,
                "background_shells": c.background_shells,
                "images": c.images,
            })
        };
        serde_json::json!({
            "session": SYNTH_SESSION,
            "main": counts(&self.main),
            "lanes": counts(&self.lanes),
            "builtin_lanes": self.builtin_lanes,
            "workflow_lanes": self.workflow_lanes,
            "workflow_runs": self.runs,
            "linked_lanes": self.linked_lanes,
            "unresolved_asks": self.unresolved_asks,
        })
    }
}

/// One lane before it is written.
struct Lane<'a> {
    id: &'a str,
    dir: PathBuf,
    meta: String,
    start_ms: u64,
}

/// Writes the lanes of one tree and adds up their counts.
struct Lanes<'f> {
    spec: Spec,
    filler: &'f Filler,
    written: u64,
    total: Counts,
}

impl Lanes<'_> {
    fn write(&mut self, lane: &Lane) -> Result<()> {
        self.written += 1;
        let seed = self.spec.seed ^ self.written.wrapping_mul(0x9e37_79b9_7f4a_7c15);
        let path = lane.dir.join(format!("agent-{}.jsonl", lane.id));
        let w = Writer::create(
            &path,
            self.filler,
            seed,
            lane.start_ms,
            SYNTH_SESSION,
            Some(lane.id),
        )?;
        let quotas = plan(lane_sizes::LANE, Kind::Lane, self.spec.lane_bytes, seed);
        let told = Talk::new(w, Kind::Lane, quotas, Spawns::default()).run()?;
        std::fs::write(
            lane.dir.join(format!("agent-{}.meta.json", lane.id)),
            &lane.meta,
        )?;
        self.total.add(&told.counts);
        Ok(())
    }
}

/// Write the tree under `claude_home` (the directory `--claude-home` names).
pub(crate) fn write_tree(claude_home: &Path, spec: Spec) -> Result<Manifest> {
    let project = claude_home.join("projects").join(PROJECT);
    let sidecar = project.join(SYNTH_SESSION);
    std::fs::create_dir_all(&sidecar)?;
    let filler = Filler::new(spec.seed);
    let mut rng = Rng::new(spec.seed ^ 0x1a4e);
    let ids: Vec<String> = (0..spec.lanes)
        .map(|_| format!("a{}", rng.hex(16)))
        .collect();
    // Seven lanes in ten belong to a workflow run.
    let (builtin, workflow) = ids.split_at(spec.lanes - spec.lanes * 7 / 10);
    let runs: Vec<String> = (0..workflow.len().div_ceil(RUN_LANES))
        .map(|_| format!("wf_{}-{}", rng.hex(8), rng.hex(3)))
        .collect();

    let main = write_main(&project, &filler, spec, builtin, &runs)?;
    let mut elicitations = main.sidecar.join("\n");
    elicitations.push('\n');
    std::fs::write(sidecar.join("elicitations.jsonl"), elicitations)?;

    let mut lanes = Lanes {
        spec,
        filler: &filler,
        written: 0,
        total: Counts::default(),
    };
    for (i, id) in builtin.iter().enumerate() {
        lanes.write(&Lane {
            id,
            dir: sidecar.join("subagents"),
            meta: format!(
                r#"{{"agentType":"general-purpose","description":"Review one module","toolUseId":"{}","spawnDepth":1}}"#,
                agent_call_id(i)
            ),
            start_ms: main.agents_at.get(i).map_or(EPOCH_MS, |t| t + 1500),
        })?;
    }
    for (i, (run, members)) in runs.iter().zip(workflow.chunks(RUN_LANES)).enumerate() {
        let start_ms = main.runs_at.get(i).map_or(EPOCH_MS, |t| t + 1500);
        write_run(&sidecar, run, members, i, start_ms, &mut lanes)?;
    }
    Ok(Manifest {
        linked_lanes: main.agents_at.len(),
        unresolved_asks: main.unresolved,
        main: main.counts,
        lanes: lanes.total,
        builtin_lanes: builtin.len(),
        workflow_lanes: workflow.len(),
        runs: runs.len(),
    })
}

fn write_main(
    project: &Path,
    filler: &Filler,
    spec: Spec,
    builtin: &[String],
    runs: &[String],
) -> Result<Told> {
    let path = project.join(format!("{SYNTH_SESSION}.jsonl"));
    let w = Writer::create(&path, filler, spec.seed, EPOCH_MS, SYNTH_SESSION, None)?;
    let quotas = plan(main_sizes::MAIN, Kind::Main, spec.main_bytes, spec.seed);
    let spawns = Spawns {
        agents: builtin.to_vec(),
        runs: runs.to_vec(),
    };
    Talk::new(w, Kind::Main, quotas, spawns).run()
}

/// One workflow run: its lanes, its journal and its manifest. One run in four was killed,
/// so its last two lanes have a `started` line and nothing that closes them.
fn write_run(
    sidecar: &Path,
    run: &str,
    members: &[String],
    index: usize,
    start_ms: u64,
    lanes: &mut Lanes,
) -> Result<()> {
    let dir = sidecar.join("subagents").join("workflows").join(run);
    std::fs::create_dir_all(&dir)?;
    let killed = index % 4 == 1;
    let closed = members.len() - if killed { members.len().min(2) } else { 0 };
    let mut journal = std::io::BufWriter::new(std::fs::File::create(dir.join("journal.jsonl"))?);
    for (i, id) in members.iter().enumerate() {
        lanes.write(&Lane {
            id,
            dir: dir.clone(),
            meta: r#"{"agentType":"workflow-subagent"}"#.to_owned(),
            start_ms,
        })?;
        writeln!(
            journal,
            r#"{{"type":"started","key":"v2:{run}-{i}","agentId":"{id}"}}"#
        )?;
        if i >= closed {
            continue;
        }
        if i % 20 == 19 {
            writeln!(
                journal,
                r#"{{"type":"failed","key":"v2:{run}-{i}","agentId":"{id}"}}"#
            )?;
        } else {
            writeln!(
                journal,
                r#"{{"type":"result","key":"v2:{run}-{i}","agentId":"{id}","result":"module {i} reviewed"}}"#
            )?;
        }
    }
    journal.flush()?;
    let manifests = sidecar.join("workflows");
    std::fs::create_dir_all(&manifests)?;
    let manifest = serde_json::json!({
        "runId": run,
        "taskId": format!("w{index:08}"),
        "workflowName": "sweep",
        "status": if killed { "killed" } else { "completed" },
        "agentCount": members.len(),
        "durationMs": 62_000,
        "totalTokens": 9000,
        "totalToolCalls": 4,
        "defaultModel": "claude-opus-5-5",
        "startTime": iso(start_ms),
    });
    std::fs::write(manifests.join(format!("{run}.json")), manifest.to_string())
}
