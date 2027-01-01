//! Invented text, already JSON-escaped, cut to an exact byte length.

use super::rng::Rng;

const SYLLABLES: [&str; 24] = [
    "ba", "cor", "del", "fen", "gri", "hol", "ist", "jun", "kel", "lom", "mar", "nev", "ost",
    "pir", "qua", "rud", "sel", "tam", "urk", "ven", "wix", "yar", "zob", "eth",
];

/// What breaks a byte-level text search: characters of two, three and four bytes, and every
/// kind of JSON escape. None holds a space, so cutting at a space never splits one.
const ODD: [&str; 12] = [
    "caf\u{e9}",
    "na\u{ef}ve",
    "\u{65e5}\u{672c}\u{8a9e}",
    "\u{1f980}",
    r#"\"quoted\""#,
    r"C:\\work\\todo",
    r"line\nbreak",
    r"\n\n",
    r"tab\tstop",
    r"\u001b[1m",
    r"regex\\d+",
    "it's",
];

const POOL_BYTES: usize = 256 * 1024;
const BASE64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Two fixed pools of text that every pad is cut from.
pub(super) struct Filler {
    words: Vec<u8>,
    base64: Vec<u8>,
}

impl Filler {
    pub(super) fn new(seed: u64) -> Filler {
        let mut rng = Rng::new(seed ^ 0xf111);
        let mut words = Vec::with_capacity(POOL_BYTES + 32);
        while words.len() < POOL_BYTES {
            if rng.below(24) == 0 {
                words.extend_from_slice(ODD[rng.below(ODD.len() as u64) as usize].as_bytes());
            } else {
                for _ in 0..=rng.below(3) {
                    let s = SYLLABLES[rng.below(SYLLABLES.len() as u64) as usize];
                    words.extend_from_slice(s.as_bytes());
                }
            }
            words.push(b' ');
        }
        let base64 = (0..POOL_BYTES)
            .map(|_| BASE64[rng.below(64) as usize])
            .collect();
        Filler { words, base64 }
    }

    /// Append exactly `len` bytes of text, starting at the first word past `start`.
    pub(super) fn text(&self, out: &mut Vec<u8>, start: usize, len: usize) {
        let pool = &self.words;
        let from = start % pool.len();
        let mut at = memchr(&pool[from..]).map_or(0, |i| from + i + 1) % pool.len();
        let end = out.len() + len;
        while out.len() < end {
            let room = end - out.len();
            if pool.len() - at <= room {
                out.extend_from_slice(&pool[at..]);
                at = 0;
                continue;
            }
            // Cut at the last space that fits, then fill the gap one letter at a time.
            let cut = pool[at..at + room].iter().rposition(|&b| b == b' ');
            out.extend_from_slice(&pool[at..at + cut.map_or(0, |i| i + 1)]);
            out.resize(end, b'x');
        }
    }

    /// Append `len` base64 characters rounded down to whole groups of four.
    pub(super) fn base64(&self, out: &mut Vec<u8>, start: usize, len: usize) {
        let mut left = len / 4 * 4;
        let mut at = start % self.base64.len();
        while left > 0 {
            let take = left.min(self.base64.len() - at);
            out.extend_from_slice(&self.base64[at..at + take]);
            left -= take;
            at = 0;
        }
    }
}

fn memchr(hay: &[u8]) -> Option<usize> {
    hay.iter().position(|&b| b == b' ')
}
