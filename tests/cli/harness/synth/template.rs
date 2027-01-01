//! Line templates: literal JSON with `%name%` slots, rendered to a chosen byte length.
//!
//! | slot | what it becomes |
//! | --- | --- |
//! | `%H%` / `%Z%` | the record envelope before and after the payload |
//! | `%ts%` `%S%` `%tool%` `%tail%` | instant, session id, last tool_use id, newest chain record |
//! | `%0%` .. `%5%` | the caller's own values |
//! | `%uuid%` `%xN%` `%nN%` `%i%` | a fresh uuid, N hex digits, an N-digit number, the item number |
//! | `%T%` / `%B%` | a pad of text or of base64 |
//! | `%L<unit>%` | a pad made of whole list items, see [`unit`] |
//!
//! Every slot except a pad has a length known before the line is written, so the pads get
//! exactly the bytes that remain. All text pads of one line show the same text, because that
//! is what a transcript does: a tool result repeats its text in `toolUseResult`, and an
//! attachment repeats its payload in `rendered`.

use super::filler::Filler;
use super::rng::Rng;

/// The values a line takes from its writer.
pub(super) struct Slots<'a> {
    pub(super) head: &'a str,
    pub(super) foot: &'a str,
    pub(super) ts: &'a str,
    pub(super) session: &'a str,
    pub(super) tool: &'a str,
    pub(super) tail: &'a str,
    pub(super) vars: &'a [&'a str],
}

/// The repeated items of the list pads. Each has a fixed rendered length.
fn unit(name: &str) -> &'static str {
    match name {
        "backup" => {
            r#""/Users/dev/proj/src/mod_%i%.rs":{"backupFileName":"%x16%@v2","version":2,"backupTime":"%ts%"}"#
        }
        "task" => {
            r#"{"id":"%i%","subject":"Review the parser branch %n4%","description":"Read the change, run the suite and note what is left %x16%","activeForm":"Reviewing","status":"pending","blocks":[],"blockedBy":[]}"#
        }
        "name" => r#""tool_%i%_%x8%""#,
        "uuid" => r#""%uuid%""#,
        "flow" => {
            r#"{"tool_name":"Bash","response_id":"msg_%x24%","tool_use_id":"toolu_%x24%","listed":[]}"#
        }
        "copy" => r#"{"id":"toolu_%x24%","copy":"%x32%"}"#,
        "schema" => {
            r#"{"name":"tool_%i%","description":"Runs the step named %x16% and returns its output","input_schema":{"type":"object","properties":{"path":{"type":"string"},"limit":{"type":"number"}},"required":["path"],"additionalProperties":false},"eager_input_streaming":true}"#
        }
        other => panic!("no list unit named {other}"),
    }
}

enum Piece<'t> {
    Lit(&'t str),
    Fixed(String),
    Text,
    Base64,
    List(&'static str),
}

fn split(template: &str) -> impl Iterator<Item = (bool, &str)> {
    template
        .split('%')
        .enumerate()
        .map(|(i, part)| (i % 2 == 1, part))
}

fn sized(name: &str) -> usize {
    name[1..].parse().expect("a slot width")
}

fn fixed(name: &str, slots: &Slots, rng: &mut Rng, item: u64) -> String {
    match name {
        "H" => slots.head.to_owned(),
        "Z" => slots.foot.to_owned(),
        "ts" => slots.ts.to_owned(),
        "S" => slots.session.to_owned(),
        "tool" => slots.tool.to_owned(),
        "tail" => slots.tail.to_owned(),
        "uuid" => rng.uuid(),
        "i" => (100_000 + item).to_string(),
        v if v.starts_with('x') => rng.hex(sized(v)),
        v if v.starts_with('n') => {
            let low = 10_u64.pow(sized(v) as u32 - 1);
            (low + rng.below(low * 9)).to_string()
        }
        v => slots.vars[v.parse::<usize>().expect("a known slot")].to_owned(),
    }
}

fn pieces<'t>(template: &'t str, slots: &Slots, rng: &mut Rng) -> Vec<Piece<'t>> {
    split(template)
        .map(|(slot, part)| match part {
            _ if !slot => Piece::Lit(part),
            "T" => Piece::Text,
            "B" => Piece::Base64,
            name => match name.strip_prefix('L') {
                Some(list) => Piece::List(unit(list)),
                None => Piece::Fixed(fixed(name, slots, rng, 0)),
            },
        })
        .collect()
}

fn item(out: &mut Vec<u8>, unit: &str, slots: &Slots, rng: &mut Rng, n: u64) {
    for (slot, part) in split(unit) {
        if slot {
            out.extend_from_slice(fixed(part, slots, rng, n).as_bytes());
        } else {
            out.extend_from_slice(part.as_bytes());
        }
    }
}

/// Render `template` into `out` as one line of `size` bytes, newline included. A line whose
/// fixed part is already longer keeps its fixed length.
pub(super) fn render(
    out: &mut Vec<u8>,
    template: &str,
    size: usize,
    slots: &Slots,
    filler: &Filler,
    rng: &mut Rng,
) {
    out.clear();
    let parts = pieces(template, slots, rng);
    let (mut used, mut pads) = (1, 0);
    for p in &parts {
        match p {
            Piece::Lit(s) => used += s.len(),
            Piece::Fixed(s) => used += s.len(),
            _ => pads += 1,
        }
    }
    let mut room = size.saturating_sub(used);
    let start = rng.next() as usize;
    for p in &parts {
        let (before, share) = (out.len(), room / pads.max(1));
        match p {
            Piece::Lit(s) => out.extend_from_slice(s.as_bytes()),
            Piece::Fixed(s) => out.extend_from_slice(s.as_bytes()),
            Piece::Text => filler.text(out, start, share),
            Piece::Base64 => filler.base64(out, start, share),
            Piece::List(unit) => list(out, unit, share, slots, rng),
        }
        if matches!(p, Piece::Text | Piece::Base64 | Piece::List(_)) {
            pads -= 1;
            room = room.saturating_sub(out.len() - before);
        }
    }
    out.push(b'\n');
}

/// As many comma-separated items as come nearest to `share` bytes.
fn list(out: &mut Vec<u8>, unit: &str, share: usize, slots: &Slots, rng: &mut Rng) {
    let mut one = Vec::new();
    item(&mut one, unit, slots, rng, 0);
    let count = (share + one.len() / 2) / (one.len() + 1);
    for n in 0..count {
        if n > 0 {
            out.push(b',');
        }
        item(out, unit, slots, rng, n as u64);
    }
}
