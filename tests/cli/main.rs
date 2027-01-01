//! End-to-end CLI tests: drives the built binary against synthetic transcripts.
//! Shared harness + fixtures live in `harness`; tests are grouped by feature.

mod agents;
mod argv;
mod channel;
mod compaction;
mod contracts;
mod duplicates;
mod elicitation;
mod elicitation_verbatim;
mod files;
mod harness;
mod image;
mod ledger;
mod list;
mod live;
mod plan_audit;
mod plan_facts;
mod plan_whoami;
mod recover;
mod request_log;
mod search;
mod show;
mod spanning;
mod stats;
mod synth;
mod targeting;
mod verbatim;
mod whoami_lane;
