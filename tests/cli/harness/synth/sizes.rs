//! How many lines of each shape a transcript gets, and how long each one is.
//!
//! The size tables give a weight and a quantile curve per shape. A [`Quota`] turns one row
//! into `n` line sizes by STRATIFIED sampling: the sizes sit at evenly spaced ranks of the
//! curve and are handed out in a scattered order. Independent draws would miss the tail of a
//! shape with few lines, and that tail is where a transcript keeps most of its bytes.

use super::rng::Rng;

/// The cumulative shares the size columns are taken at. The first and last are the smallest
/// and the largest line measured.
pub(super) const QUANTILES: [f64; 11] =
    [0.0, 0.01, 0.1, 0.25, 0.5, 0.75, 0.9, 0.95, 0.99, 0.999, 1.0];

/// One shape: its key, its relative weight, its size in bytes at each of [`QUANTILES`].
pub(super) type Row = (&'static str, u32, [u32; 11]);

/// The quantiles a generated main transcript reproduces exactly, by nearest rank. A shape
/// with few lines gives one rank to several of them, and the first listed wins.
const ANCHORS: [f64; 4] = [0.5, 0.9, 0.99, 0.95];

/// The size at cumulative share `u`, interpolated log-linearly between two columns (sizes
/// span five decades, so a straight line would pull every interval to its upper end).
fn size_at(curve: &[u32; 11], u: f64) -> u64 {
    let mut i = 0;
    while i + 2 < QUANTILES.len() && u > QUANTILES[i + 1] {
        i += 1;
    }
    let (lo, hi) = (f64::from(curve[i]), f64::from(curve[i + 1]));
    let t = ((u - QUANTILES[i]) / (QUANTILES[i + 1] - QUANTILES[i])).clamp(0.0, 1.0);
    (lo * (hi / lo).powf(t)).round() as u64
}

fn gcd(a: u64, b: u64) -> u64 {
    if b == 0 {
        a
    } else {
        gcd(b, a % b)
    }
}

/// How many of `left` things fall on this step, when `steps_left` steps remain (this one
/// included): the even share, with the remainder placed at random.
pub(super) fn due(rng: &mut Rng, left: u64, steps_left: u64) -> u64 {
    let steps = steps_left.max(1);
    left / steps + u64::from(rng.below(steps) < left % steps)
}

/// The lines of one shape still to be written, each with its size.
pub(super) struct Quota {
    pub(super) key: &'static str,
    curve: [u32; 11],
    n: u64,
    done: u64,
    stride: u64,
    offset: u64,
    /// `Some(phase)` places rank `r` at `(r + phase) / n`; `None` uses the middle of each
    /// stratum and puts the [`ANCHORS`] ranks on the anchor itself.
    phase: Option<f64>,
    cap: u64,
}

impl Quota {
    /// A shape this transcript holds none of.
    pub(super) fn none(key: &'static str) -> Quota {
        Quota {
            key,
            curve: [0; 11],
            n: 0,
            done: 0,
            stride: 1,
            offset: 0,
            phase: None,
            cap: 0,
        }
    }

    /// Leave `taken` of the lines to a caller that writes them itself.
    pub(super) fn give(&mut self, taken: u64) {
        self.done = taken.min(self.n);
    }

    fn rank_size(&self, rank: u64) -> u64 {
        let n = self.n as f64;
        let u = match self.phase {
            Some(phase) => (rank as f64 + phase) / n,
            None => ANCHORS
                .into_iter()
                .find(|p| (p * n).floor() as u64 == rank)
                .unwrap_or((rank as f64 + 0.5) / n),
        };
        size_at(&self.curve, u).min(self.cap)
    }

    pub(super) fn left(&self) -> u64 {
        self.n - self.done
    }

    /// The next line's size. Past the quota it repeats the first size, and a shape
    /// with no lines has size 0, which a template reads as "no padding".
    pub(super) fn next_size(&mut self) -> usize {
        if self.n == 0 {
            return 0;
        }
        let turn = u128::from(self.done % self.n) * u128::from(self.stride);
        let rank = (turn + u128::from(self.offset)) % u128::from(self.n);
        self.done = (self.done + 1).min(self.n);
        self.rank_size(rank as u64) as usize
    }

    pub(super) fn due(&self, rng: &mut Rng, steps_left: u64) -> u64 {
        due(rng, self.left(), steps_left)
    }

    /// The bytes of the whole quota, summed over at most 512 evenly spaced ranks.
    fn bytes(&self) -> f64 {
        let strata = self.n.min(512);
        let sum: f64 = (0..strata)
            .map(|i| self.rank_size(i * self.n / strata) as f64)
            .sum();
        sum * self.n as f64 / strata.max(1) as f64
    }
}

/// Which transcript a plan is for.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    /// Every shape occurs at least once.
    Main,
    /// A shape rarer than one line per lane occurs in some lanes and not in others.
    Lane,
}

/// The fewest lines of a shape a main transcript holds. A small transcript needs several
/// turns, a completed background shell and more than one compaction to exercise the links
/// between them; a large one passes these numbers by weight alone.
const FLOORS: [(&str, u64); 4] = [
    ("user:str!text", 8),
    ("user:str!notif", 3),
    ("system/compact_boundary", 2),
    ("user:tool_result", 60),
];

fn floor(key: &str) -> u64 {
    FLOORS
        .iter()
        .find(|(k, _)| *k == key)
        .map_or(1, |(_, n)| *n)
}

/// The longest line a transcript of `target` bytes may hold. Without a bound one image line
/// of the curve's tail would be larger than a whole test fixture.
fn line_cap(kind: Kind, target: u64) -> u64 {
    match kind {
        Kind::Lane => (target / 4 * 3).max(4096),
        Kind::Main if target < 64 << 20 => (target / 32).max(4096),
        Kind::Main => target / 16,
    }
}

fn quotas_at(rows: &[Row], kind: Kind, cap: u64, scale: f64, seed: u64) -> Vec<Quota> {
    let mut rng = Rng::new(seed);
    rows.iter()
        .map(|&(key, weight, curve)| {
            // Drawn whether or not they are used, so every scale sees the same stream. Two
            // phases: a lane that holds a rare shape must not also draw a long line of it.
            let (phase, a, offset) = (rng.unit(), rng.next(), rng.next());
            let occurs = rng.unit();
            let want = f64::from(weight) * scale;
            let n = match kind {
                Kind::Main => (want.round() as u64).max(floor(key)),
                Kind::Lane => (want + occurs).floor() as u64,
            };
            let m = n.max(1);
            let mut stride = a % m;
            while gcd(stride, m) != 1 {
                stride += 1;
            }
            Quota {
                key,
                curve,
                n,
                done: 0,
                stride,
                offset: offset % m,
                phase: (kind == Kind::Lane).then_some(phase),
                cap,
            }
        })
        .collect()
}

/// The quotas whose lines add up to about `target` bytes.
pub(super) fn plan(rows: &[Row], kind: Kind, target: u64, seed: u64) -> Vec<Quota> {
    let cap = line_cap(kind, target);
    let (mut lo, mut hi) = (0.0_f64, 100.0_f64);
    for _ in 0..50 {
        let mid = f64::midpoint(lo, hi);
        let bytes: f64 = quotas_at(rows, kind, cap, mid, seed)
            .iter()
            .map(Quota::bytes)
            .sum();
        if bytes < target as f64 {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    quotas_at(rows, kind, cap, lo, seed)
}
