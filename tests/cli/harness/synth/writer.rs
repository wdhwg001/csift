//! One transcript file being written: the record envelope, the parent chain, the clock and
//! the counts of what went out. Holds one line at a time, whatever the file's size.

use std::collections::{BTreeMap, VecDeque};
use std::fs::File;
use std::io::{BufWriter, Result, Write as _};
use std::path::Path;

use super::filler::Filler;
use super::rng::Rng;
use super::template::{render, Slots};

/// 2026-01-01T00:00:00Z in milliseconds.
pub(super) const EPOCH_MS: u64 = 1_767_225_600_000;

/// A replayed block copies records no longer than this, so the ring of recent records stays
/// small.
const RING_LINE_MAX: usize = 32 * 1024;
const RING_LINES: usize = 6;

/// `ms` since the Unix epoch as the transcript spells an instant.
pub(super) fn iso(ms: u64) -> String {
    let (days, rest) = (ms / 86_400_000, ms % 86_400_000);
    // Days to a civil date, counting years from March so a leap day ends its year.
    let z = days + 719_468;
    let era = z / 146_097;
    let doe = z % 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + u64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{:02}T{:02}:{:02}:{:02}.{:03}Z",
        doy - (153 * mp + 2) / 5 + 1,
        rest / 3_600_000,
        rest / 60_000 % 60,
        rest / 1000 % 60,
        rest % 1000
    )
}

/// Where a record hangs.
pub(super) enum Parent<'a> {
    /// Under the newest record of the chain, and becomes the newest one itself.
    Tail,
    /// Under a named record (`None` is the head of a chain), and becomes the newest one.
    Under(Option<&'a str>),
}

/// What a transcript holds, by the generator's own count.
#[derive(Default, Clone)]
pub(crate) struct Counts {
    pub(crate) bytes: u64,
    pub(crate) lines: u64,
    /// Lines by their top-level `type`.
    pub(crate) types: BTreeMap<String, u64>,
    /// Turn openers the conversation still reaches.
    pub(crate) turns: u64,
    /// Turn openers on a branch the person rewound past.
    pub(crate) rewound_turns: u64,
    pub(crate) compactions: u64,
    /// Lines that repeat an earlier record, uuid included.
    pub(crate) replay_copies: u64,
    pub(crate) background_shells: u64,
    pub(crate) images: u64,
}

impl Counts {
    /// Add another transcript's counts to these.
    pub(super) fn add(&mut self, other: &Counts) {
        self.bytes += other.bytes;
        self.lines += other.lines;
        self.turns += other.turns;
        self.rewound_turns += other.rewound_turns;
        self.compactions += other.compactions;
        self.replay_copies += other.replay_copies;
        self.background_shells += other.background_shells;
        self.images += other.images;
        for (ty, n) in &other.types {
            *self.types.entry(ty.clone()).or_default() += n;
        }
    }
}

pub(super) struct Writer<'f> {
    out: BufWriter<File>,
    line: Vec<u8>,
    filler: &'f Filler,
    pub(super) rng: Rng,
    clock_ms: u64,
    session: String,
    /// The lane's agent id; `None` on the main transcript.
    agent: Option<String>,
    pub(super) tail: Option<String>,
    pub(super) tool: String,
    ring: VecDeque<(String, Vec<u8>)>,
    pub(super) counts: Counts,
}

impl<'f> Writer<'f> {
    pub(super) fn create(
        path: &Path,
        filler: &'f Filler,
        seed: u64,
        clock_ms: u64,
        session: &str,
        agent: Option<&str>,
    ) -> Result<Writer<'f>> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        Ok(Writer {
            out: BufWriter::with_capacity(1 << 20, File::create(path)?),
            line: Vec::new(),
            filler,
            rng: Rng::new(seed),
            clock_ms,
            session: session.to_owned(),
            agent: agent.map(str::to_owned),
            tail: None,
            tool: "toolu_000000000000000000000000".to_owned(),
            ring: VecDeque::new(),
            counts: Counts::default(),
        })
    }

    pub(super) fn now(&self) -> u64 {
        self.clock_ms
    }

    pub(super) fn session(&self) -> &str {
        &self.session
    }

    /// An invented text of exactly `len` bytes, JSON-escaped, for a value several lines share.
    pub(super) fn text(&mut self, len: usize) -> String {
        let (mut out, start) = (Vec::with_capacity(len), self.rng.next() as usize);
        self.filler.text(&mut out, start, len);
        String::from_utf8(out).expect("the filler cuts at spaces")
    }

    /// Write one line of top-level type `ty` and return its uuid. A template with an
    /// envelope is a chain record and moves the tail; any other line leaves it alone.
    pub(super) fn emit(
        &mut self,
        ty: &str,
        template: &str,
        size: usize,
        vars: &[&str],
        parent: &Parent,
    ) -> Result<String> {
        self.clock_ms += 40 + self.rng.below(4000);
        let (ts, uuid) = (iso(self.clock_ms), self.rng.uuid());
        let under = match parent {
            Parent::Tail => self.tail.as_deref(),
            Parent::Under(p) => *p,
        };
        let under = under.map_or("null".to_owned(), |p| format!("\"{p}\""));
        let lane = self
            .agent
            .as_ref()
            .map_or(String::new(), |a| format!(r#","agentId":"{a}""#));
        let head = format!(
            r#""parentUuid":{under},"isSidechain":{}{lane}"#,
            self.agent.is_some()
        );
        let foot = format!(
            r#""uuid":"{uuid}","timestamp":"{ts}","userType":"external","entrypoint":"cli","cwd":"/Users/dev/proj","sessionId":"{}","version":"2.1.357","gitBranch":"main","slug":"amber-quiet-harbor""#,
            self.session
        );
        let slots = Slots {
            head: &head,
            foot: &foot,
            ts: &ts,
            session: &self.session,
            tool: &self.tool,
            tail: self
                .tail
                .as_deref()
                .unwrap_or("00000000-0000-4000-8000-000000000000"),
            vars,
        };
        render(
            &mut self.line,
            template,
            size,
            &slots,
            self.filler,
            &mut self.rng,
        );
        self.put(ty)?;
        if template.contains("%H%") {
            self.remember(ty);
            self.tail = Some(uuid.clone());
        }
        Ok(uuid)
    }

    fn put(&mut self, ty: &str) -> Result<()> {
        self.out.write_all(&self.line)?;
        self.counts.bytes += self.line.len() as u64;
        self.counts.lines += 1;
        match self.counts.types.get_mut(ty) {
            Some(n) => *n += 1,
            None => {
                self.counts.types.insert(ty.to_owned(), 1);
            }
        }
        Ok(())
    }

    fn remember(&mut self, ty: &str) {
        if self.line.len() > RING_LINE_MAX {
            self.ring.clear();
            return;
        }
        if self.ring.len() == RING_LINES {
            self.ring.pop_front();
        }
        self.ring.push_back((ty.to_owned(), self.line.clone()));
    }

    /// Forget the recent records, so no replayed block reaches back past this point.
    pub(super) fn cut_ring(&mut self) {
        self.ring.clear();
    }

    /// Write the newest records a second time, byte for byte. The conversation goes on from
    /// the last of them, so the later copies are the ones on the chain.
    pub(super) fn replay(&mut self) -> Result<()> {
        for (ty, line) in std::mem::take(&mut self.ring) {
            self.line = line;
            self.put(&ty)?;
            self.counts.replay_copies += 1;
        }
        Ok(())
    }

    pub(super) fn finish(mut self) -> Result<Counts> {
        self.out.flush()?;
        Ok(self.counts)
    }
}
