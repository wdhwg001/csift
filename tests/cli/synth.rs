//! The synthetic session generator, checked against csift's own reading of what it wrote.

use crate::harness::*;
use serde_json::Value;

/// A few megabytes: every shape occurs, and the whole tree is written in well under a second.
const SMALL: Spec = Spec {
    seed: 7,
    main_bytes: 3 << 20,
    lanes: 30,
    lane_bytes: 60 << 10,
};

/// Every file below `dir` with its content, in path order.
fn files_under(dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut found = Vec::new();
    let mut open = vec![dir.to_path_buf()];
    while let Some(d) = open.pop() {
        for entry in std::fs::read_dir(d).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                open.push(path);
            } else {
                let bytes = std::fs::read(&path).unwrap();
                found.push((path.strip_prefix(dir).unwrap().to_path_buf(), bytes));
            }
        }
    }
    found.sort();
    found
}

fn rows(h: &Home, args: &[&str]) -> Vec<Value> {
    let out = h.run(args);
    assert!(out.success, "{args:?}: {}", out.stderr);
    out.stdout
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect()
}

#[test]
fn the_same_spec_writes_the_same_bytes_and_another_seed_does_not() {
    let (a, b, c) = (Home::new(), Home::new(), Home::new());
    let other = Spec { seed: 8, ..SMALL };
    for (h, spec) in [(&a, SMALL), (&b, SMALL), (&c, other)] {
        write_tree(&h.root.join(".claude"), spec).unwrap();
    }
    let first = files_under(&a.projects());
    assert!(first == files_under(&b.projects()), "same spec, same tree");
    assert!(
        first != files_under(&c.projects()),
        "the seed reaches the files"
    );
}

#[test]
fn csift_counts_what_the_generator_says_it_wrote() {
    let h = Home::new();
    let wrote = write_tree(&h.root.join(".claude"), SMALL).unwrap();
    let said = wrote.json();
    let target = at(SYNTH_SESSION);

    // The whole chain is crossed, so a rewound turn above a compaction is told from a live
    // one: the generator knows both, and the default budget would stop short of the first.
    let all = ["--cross-compactions", "all", "--format", "json"];
    let main = &rows(
        &h,
        &[&["stats", &target, "--no-subagents"], &all[..]].concat(),
    )[1];
    let m = &said["main"];
    assert_eq!(main["line_types"], m["line_types"]);
    for key in [
        "lines",
        "turns",
        "rewound_turns",
        "compactions",
        "replay_copies",
    ] {
        assert_eq!(main[key], m[key], "{key}");
        assert!(
            m[key].as_u64() > Some(0),
            "the fixture exercises {key}: {m}"
        );
    }
    assert_eq!(main["skipped_lines"], 0);
    // The request log stores pictures and calls a second time; neither is conversation.
    let pictures = rows(
        &h,
        &["image", &target, "--no-subagents", "--format", "json"],
    );
    let listed = pictures.iter().filter(|r| r["kind"] == "image").count();
    assert_eq!(m["images"], listed);
    let status = rows(
        &h,
        &["status", &target, "--no-subagents", "--format", "json"],
    );
    let verdict = status.iter().find(|r| r["kind"] == "verdict").unwrap();
    assert_ne!(
        verdict["verdict"], "running",
        "the last reply ended its turn"
    );

    let spanned = rows(&h, &[&["stats", &target], &all[..]].concat());
    let lanes: Vec<&Value> = spanned
        .iter()
        .filter(|r| r["kind"] == "session" && r["is_subagent"] == true)
        .collect();
    assert_eq!(lanes.len(), SMALL.lanes);
    let sum = |key: &str| lanes.iter().filter_map(|r| r[key].as_u64()).sum::<u64>();
    for key in ["lines", "turns", "compactions"] {
        assert_eq!(said["lanes"][key], sum(key), "lanes: {key}");
    }
    let summary = spanned.last().unwrap();
    assert_eq!(summary["skipped_lines"], 0);
    for (ty, n) in summary["line_types"].as_object().unwrap() {
        let part = |who: &str| said[who]["line_types"][ty].as_u64().unwrap_or(0);
        assert_eq!(n.as_u64().unwrap(), part("main") + part("lanes"), "{ty}");
    }

    let tree = rows(&h, &["agents", &target, "--format", "json"]);
    let session = tree.iter().find(|r| r["kind"] == "session").unwrap();
    assert_eq!(session["agents"], SMALL.lanes);
    assert_eq!(session["runs"], wrote.runs);
    let linked = tree
        .iter()
        .filter(|r| r["kind"] == "agent" && r["spawn_tool"] == "Agent")
        .count();
    assert_eq!(linked, wrote.linked_lanes);
}

/// Writes a tree of any size for a benchmark and prints what it holds. `CSIFT_SYNTH_OUT` is
/// the directory to hand to `--claude-home`; the sizes come from `CSIFT_SYNTH_MAIN_BYTES`,
/// `CSIFT_SYNTH_LANES` and `CSIFT_SYNTH_LANE_BYTES`.
#[test]
#[ignore = "writes as many bytes as the environment asks for"]
fn write_a_tree_where_the_environment_says() {
    let number = |name: &str| -> u64 {
        let text = std::env::var(name).unwrap_or_else(|_| panic!("{name} is not set"));
        text.parse()
            .unwrap_or_else(|_| panic!("{name} is not a number: {text}"))
    };
    let out = std::env::var_os("CSIFT_SYNTH_OUT").expect("CSIFT_SYNTH_OUT is not set");
    let spec = Spec {
        seed: 7,
        main_bytes: number("CSIFT_SYNTH_MAIN_BYTES"),
        lanes: number("CSIFT_SYNTH_LANES") as usize,
        lane_bytes: number("CSIFT_SYNTH_LANE_BYTES"),
    };
    let manifest = write_tree(Path::new(&out), spec).unwrap();
    println!("{:#}", manifest.json());
}
