//! Line-level scanning: mmap, newline scan, syntax validation, malformed shapes.

use super::*;

#[test]
fn shape_malformed_needs_both_braces() {
    // Mutation pin: EACH missing brace alone marks the line malformed (crash-truncation
    // loses the trailing `}`; a torn head loses the leading `{`; free text has neither).
    assert!(line_shape_malformed(b"{\"a\":1")); // trailing brace lost
    assert!(line_shape_malformed(b"\"a\":1}")); // leading brace lost
    assert!(line_shape_malformed(b"free text garbage"));
    assert!(!line_shape_malformed(b"{\"a\":1}"));
    assert!(!line_shape_malformed(b"  ")); // blank is not malformed
    assert!(!line_shape_malformed(b"")); // empty is not malformed
}

#[test]
fn validate_line_syntax_counts_corruption_like_parse_line() {
    // Blank lines are fine for both (never counted).
    assert!(validate_line_syntax(b"").is_ok());
    assert!(validate_line_syntax(b"   \r").is_ok());
    // Valid JSON passes both.
    let ok = br#"{"type":"user","message":{"role":"user","content":"x"}}"#;
    assert!(validate_line_syntax(ok).is_ok());
    assert!(parse_line(ok).unwrap().is_some());
    // Real-world corruption (a torn tail write) fails BOTH the same way - the
    // parity `search`'s whole-file gate relies on for its malformed count.
    for torn in [
        br#"{"type":"user","message":{"role":"user","content":"tor"#.as_slice(),
        b"{ garbage not json".as_slice(),
        br#"{"role":"user""#.as_slice(),
    ] {
        assert!(validate_line_syntax(torn).is_err(), "{torn:?}");
        assert!(parse_line(torn).is_err(), "{torn:?}");
    }
}

/// A `message` is conversation on a `user` or `assistant` line, on a line with no type and on
/// csift's own elicitation marker. On every other type it is the line's payload.
#[test]
fn a_message_is_kept_only_where_it_is_conversation() {
    let msg = r#""message":{"role":"user","content":"x"}"#;
    for (head, kept) in [
        (r#""type":"user","#, true),
        (r#""type":"assistant","#, true),
        ("", true),
        (r#""type":"system","csift":"elicitation-marker-v1","#, true),
        (r#""type":"system","#, false),
        (r#""type":"api-request-blob","#, false),
        (r#""type":"some-later-type","#, false),
    ] {
        for line in [
            format!("{{{head}{msg}}}"),
            format!("{{{msg},{}}}", head.trim_end_matches(',')).replace(",}", "}"),
        ] {
            let rec = parse_line(line.as_bytes()).unwrap().unwrap();
            assert_eq!(rec.message.is_some(), kept, "{line}");
            assert!(payload_message(line.as_bytes()).is_some(), "{line}");
        }
    }
}

/// The scan-side skip reads a LEADING type only, and never takes a line whose parse would
/// have failed: that line has to stay a candidate to be counted.
#[test]
fn a_payload_copy_is_told_by_its_leading_type() {
    let blob = br#" { "type" : "api-request-blob", "message":{"role":"user","content":"x"}}"#;
    assert!(line_is_payload_copy(blob));
    assert!(!line_has_role_marker(blob));
    for other in [
        r#"{"type":"user","message":{"role":"user","content":"x"}}"#,
        r#"{"type":"assistant","message":{"role":"assistant","content":"x"}}"#,
        r#"{"type":"attachment","attachment":{"role":"user"}}"#,
        r#"{"type":"system","message":{"role":"user"}}"#,
        r#"{"type":"last-prompt","message":{"role":"user"}}"#,
        r#"{"type":"some-later-type","uuid":"u1","message":{"role":"user","content":"x"}}"#,
        r#"{"message":{"role":"user","content":"x"},"type":"api-request-blob"}"#,
        r#"{"type":"api-request-blob","message":{"role":"user","content":broken}}"#,
    ] {
        assert!(!line_is_payload_copy(other.as_bytes()), "{other}");
        assert!(line_has_role_marker(other.as_bytes()), "{other}");
    }
    for no_role in [
        r#"{"type":"last-prompt","leafUuid":"u1"}"#,
        r#"{"type":7,"role":1}"#,
        r#"{"type":"torn"#,
        "[1]",
        "",
    ] {
        assert!(!line_is_payload_copy(no_role.as_bytes()), "{no_role}");
    }
}

#[test]
fn empty_file_is_safe() {
    let f = tempfile_path::TempJsonl::empty();
    let s = tail_records(f.path(), 0, |_| true).expect("tail empty");
    assert_eq!(s, 0);
    let (s, consumed) = head_records(f.path(), |_| true).expect("head empty");
    assert_eq!(s, 0);
    assert_eq!(consumed, 0);
}

// -- Branch-completeness --

#[test]
fn mmap_open_error_surfaces_context() {
    // A path that does not exist -> the `File::open` error context arm of mmap_file. The
    // tree is this run's own, so nothing can have left a file at that name.
    let (_dir, missing) = Scratch::file("missing", "missing.jsonl");
    let err = mmap_bytes(&missing).unwrap_err();
    assert!(
        err.to_string().contains("cannot open")
            || err.to_string().contains(&missing.display().to_string()),
        "expected open-context error, got: {err:#}"
    );
    // head/tail over a missing file surface the same open error.
    assert!(head_records(&missing, |_| true).is_err());
    assert!(tail_records(&missing, 0, |_| true).is_err());
}

#[test]
fn mmap_bytes_some_for_nonempty_none_for_empty() {
    let f = tmp_jsonl(&[r#"{"type":"user","message":{"role":"user","content":"x"}}"#]);
    assert!(mmap_bytes(f.path()).unwrap().is_some());
    let e = tempfile_path::TempJsonl::empty();
    assert!(mmap_bytes(e.path()).unwrap().is_none());
}

#[test]
fn scan_lines_bytes_visits_every_line_including_torn_tail() {
    // A trailing fragment with NO newline must still be visited (the
    // `start < bytes.len()` true arm).
    let mut seen: Vec<String> = Vec::new();
    scan_lines_bytes(b"aa\nbb\ncc", |line| {
        seen.push(String::from_utf8_lossy(line).into_owned());
    })
    .unwrap();
    assert_eq!(seen, vec!["aa", "bb", "cc"]);
    // A slice ending exactly on a newline does NOT emit a trailing empty line
    // (the `start < bytes.len()` false arm).
    let mut seen2: Vec<String> = Vec::new();
    scan_lines_bytes(b"aa\nbb\n", |line| {
        seen2.push(String::from_utf8_lossy(line).into_owned());
    })
    .unwrap();
    assert_eq!(seen2, vec!["aa", "bb"]);
}

#[test]
fn scan_lines_parallel_chunked_matches_serial_for_any_chunk_count() {
    // A mix of candidate lines, blank lines (counted in line numbering, never kept) and a
    // malformed candidate (parsed -> skipped). The (kept line_no list, skip count) must be
    // IDENTICAL across every chunk split - that is the contract that lets recover/search/
    // files swap in the parallel scan with zero behaviour change.
    let mut raw = String::new();
    for i in 0..60 {
        if i % 7 == 0 {
            raw.push('\n'); // blank line: counts as a line, visitor ignores it
        }
        raw.push_str(&format!(
                r#"{{"type":"user","uuid":"u{i}","timestamp":"2026-06-07T05:00:0{}.000Z","message":{{"role":"user","content":"keep {i}"}}}}"#,
                i % 10
            ));
        raw.push('\n');
        if i % 11 == 5 {
            raw.push_str("{ broken json keep but unparseable\n"); // candidate -> skip
        }
    }
    let bytes = raw.as_bytes();
    // Visitor keeps each parseable "keep" line's NUMBER; a malformed "keep" line -> Skip.
    let visit = |line: &[u8], line_no: usize| -> LineVerdict<usize> {
        if !line.windows(4).any(|w| w == b"keep") {
            return LineVerdict::Ignore;
        }
        match parse_line(line) {
            Ok(Some(_)) => LineVerdict::Keep(line_no),
            Ok(None) => LineVerdict::Ignore,
            Err(_) => LineVerdict::Skip,
        }
    };

    let (serial, serial_skip) = scan_lines_parallel_chunked(bytes, &visit, 1);
    assert!(
        !serial.is_empty() && serial_skip > 0,
        "fixture exercises both arms"
    );
    // Line numbers strictly ascending (1:1 with the file, no duplicates/reordering).
    assert!(serial.windows(2).all(|w| w[0] < w[1]));

    for chunks in [2usize, 3, 5, 9, 17, 60, 500] {
        let (got, skip) = scan_lines_parallel_chunked(bytes, &visit, chunks);
        assert_eq!(got, serial, "line numbers diverge at chunks={chunks}");
        assert_eq!(skip, serial_skip, "skip count diverges at chunks={chunks}");
    }
}

#[test]
fn scan_lines_bytes_empty_slice_visits_nothing() {
    let mut n = 0;
    scan_lines_bytes(b"", |_| n += 1).unwrap();
    assert_eq!(n, 0);
}

#[test]
fn role_marker_is_serialization_tolerant() {
    // The needle law: the compact wire form and every JSON-whitespace variant are the SAME
    // record - all must be candidates.
    for ok in [
        br#"{"message":{"role":"user","content":"x"}}"#.as_slice(),
        br#"{"message":{"role": "user","content":"x"}}"#.as_slice(),
        br#"{"message":{"role" : "user","content":"x"}}"#.as_slice(),
        b"{\"message\":{\"role\":\t\"assistant\",\"content\":[]}}".as_slice(),
        br#"{"message":{"role": "assistant"}}"#.as_slice(),
    ] {
        assert!(
            line_has_role_marker(ok),
            "{:?}",
            String::from_utf8_lossy(ok)
        );
    }
    // Non-markers: other role values, keyless mentions, and content-embedded
    // (escaped-quote) forms must NOT be admitted.
    for no in [
        br#"{"input":{"role":"admin"}}"#.as_slice(),
        br#"{"text":"the role of the user"}"#.as_slice(),
        br#"{"text":"quoted {\"role\": \"user\"} in prose"}"#.as_slice(),
        br#"{"role":}"#.as_slice(),
        br#"{"role"}"#.as_slice(),
    ] {
        assert!(
            !line_has_role_marker(no),
            "{:?}",
            String::from_utf8_lossy(no)
        );
    }
    // The user-only variant (files/recover) rejects assistant markers.
    assert!(line_has_user_role_marker(
        br#"{"message":{"role": "user"}}"#
    ));
    assert!(!line_has_user_role_marker(
        br#"{"message":{"role": "assistant"}}"#
    ));
    // The assistant-only variant, and the AskUserQuestion call line files/recover admit:
    // the tool name AND the assistant role, never either alone.
    assert!(line_has_assistant_role_marker(
        br#"{"message":{"role": "assistant"}}"#
    ));
    assert!(!line_has_assistant_role_marker(
        br#"{"message":{"role": "user"}}"#
    ));
    assert!(line_may_carry_ask_call(
        br#"{"message":{"role":"assistant","content":[{"type":"tool_use","name":"AskUserQuestion"}]}}"#
    ));
    assert!(!line_may_carry_ask_call(
        br#"{"message":{"role":"assistant","content":[{"type":"text","text":"ask"}]}}"#
    ));
    assert!(!line_may_carry_ask_call(
        br#"{"type":"attachment","content":"AskUserQuestion"}"#
    ));
    // A later valid marker after an earlier false hit is still found.
    assert!(line_has_role_marker(
        br#"{"a":{"role":"admin"},"message":{"role": "user"}}"#
    ));
}

#[test]
fn read_range_and_read_tail_are_plain_reads_that_tolerate_a_shrink() {
    // The live-file readers: a positional read past a shrunk end returns fewer
    // bytes instead of faulting; `end` is clamped, a start past the end is empty.
    let f = tmp_jsonl(&["0123456789", "abcdef"]);
    let p = f.path().to_path_buf();
    assert_eq!(read_range(&p, 11, 18).unwrap(), b"abcdef\n");
    assert_eq!(
        read_range(&p, 11, 1000).unwrap(),
        b"abcdef\n",
        "end is clamped"
    );
    assert!(
        read_range(&p, 500, 600).unwrap().is_empty(),
        "start past the end"
    );
    let (tail, start) = read_tail(&p, 7).unwrap();
    assert_eq!((tail.as_slice(), start), (&b"abcdef\n"[..], 11));
    let (whole, start) = read_tail(&p, 10_000).unwrap();
    assert_eq!(
        (whole.len(), start),
        (18, 0),
        "a short file is returned whole"
    );
    // another writer shrinks the file below a previous read's end
    std::fs::File::options()
        .write(true)
        .open(&p)
        .unwrap()
        .set_len(4)
        .unwrap();
    assert_eq!(read_range(&p, 0, 18).unwrap(), b"0123");
    assert!(read_range(&p, 11, 18).unwrap().is_empty());
    // a missing file is an error with the path in its context, never a fault. The tree is
    // this run's own, so nothing can have left a file at that name (a fixed name under the
    // bare temp dir could be occupied by anything, which is the whole adoption hazard one
    // level down - see crate::testfs).
    let (_missing_dir, missing) = Scratch::file("read-range-missing", "missing.jsonl");
    let e = read_range(&missing, 0, 10).unwrap_err();
    assert!(format!("{e:#}").contains("cannot open"), "{e:#}");
    let e = read_tail(&missing, 10).unwrap_err();
    assert!(format!("{e:#}").contains("cannot stat"), "{e:#}");
}

/// A line whose BYTES are not valid UTF-8 still parses, and the undecodable byte lands as
/// a replacement character.
///
/// csift reads and renders such a line lossily on every other path, so dropping the record
/// here would lose the text on the same line to a byte in a field nothing reads. The retry
/// is gated on the payload being invalid UTF-8, which is why the two assertions below are
/// a pair: a line that is merely BAD JSON takes the ordinary single-parse path and still
/// reports an error.
#[test]
fn an_undecodable_byte_costs_the_byte_and_not_the_record() {
    let mut line: Vec<u8> = br#"{"type":"user","uuid":"u-1","messageId":"al"#.to_vec();
    line.push(0xff);
    line.extend_from_slice(br#"pha","message":{"role":"user","content":"hello"}}"#);
    let rec = parse_line(&line)
        .expect("an undecodable byte is not a parse failure")
        .expect("a non-blank line yields a record");
    assert_eq!(rec.uuid.as_deref(), Some("u-1"));
    assert!(
        rec.is_genuine_user(),
        "the text on the line survives the byte and still reads as the human's"
    );

    // Bad JSON carrying an undecodable byte is still bad JSON.
    let mut broken: Vec<u8> = br#"{"type":"user","uuid":"u-2","x":"a"#.to_vec();
    broken.push(0xff);
    broken.extend_from_slice(br#"b""#);
    assert!(
        parse_line(&broken).is_err(),
        "an unterminated object is malformed however its bytes decode"
    );
}
