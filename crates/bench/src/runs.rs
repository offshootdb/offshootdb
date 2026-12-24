//! The named runs `bench` can start, and what a gate's verdict looks like.

use crate::record::{Machine, RunRecord};
use crate::{baseline, gate1};
use base::Result;
use std::path::PathBuf;

/// What a run is started with.
#[derive(Clone, Debug, Default)]
pub struct RunArgs {
    pub seed: u64,
    /// `None`: the run's own default.
    pub scale: Option<u64>,
    /// Full runs. A gate metric needs at least 3.
    pub runs: u32,
    pub rehearsal: bool,
    /// Scratch space and saved progress.
    pub work_dir: PathBuf,
    /// One folder per dataset.
    pub datasets_dir: PathBuf,
    /// `lab/results` of the repository. A run writes into the folder of its name, and the
    /// repository that holds this is the one whose commit the run measures.
    pub out_dir: PathBuf,
    pub postgres_bin: PathBuf,
    pub machine: Machine,
}

/// How a gate judges the records of its run.
pub type Judge = fn(&[RunRecord]) -> Result<Verdict>;

#[derive(Clone, Copy)]
pub struct RunDef {
    pub name: &'static str,
    pub about: &'static str,
    /// Returns the result files it wrote.
    pub run: fn(&RunArgs) -> Result<Vec<PathBuf>>,
    pub judge: Option<Judge>,
}

/// What a gate says about a set of records.
#[derive(Clone, Debug, PartialEq)]
pub struct Verdict {
    pub gate: String,
    pub conditions: Vec<Condition>,
    /// What keeps the gate from being judged at all.
    pub blocked: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Condition {
    pub dataset: String,
    pub rule: String,
    /// `None`: not measured, which never passes.
    pub measured: Option<f64>,
    pub limit: f64,
    pub unit: String,
    pub passed: bool,
}

impl Verdict {
    /// Whether the gate passed: there is something judged, all of it passed and nothing blocks.
    pub fn passed(&self) -> bool {
        self.blocked.is_empty()
            && !self.conditions.is_empty()
            && self.conditions.iter().all(|c| c.passed)
    }
}

pub const RUNS: &[RunDef] = &[
    RunDef {
        name: "baseline",
        about: "Every rival on seeded rows: load, size, scan and point reads",
        run: baseline::run,
        judge: None,
    },
    RunDef {
        name: gate1::RUN,
        about: "Gate 1: size, decode speed and point reads of our format and the rivals",
        run: gate1::run,
        judge: Some(gate1::verdict::judge),
    },
    RunDef {
        name: "gate1-questions",
        about: "The open format questions of spec section 13",
        run: gate1::questions::run,
        judge: None,
    },
];

pub fn find(name: &str) -> Option<&'static RunDef> {
    RUNS.iter().find(|run| run.name == name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn run_names_are_unique_and_safe_in_a_path() {
        let names: BTreeSet<&str> = RUNS.iter().map(|run| run.name).collect();
        assert_eq!(names.len(), RUNS.len());
        for name in names {
            assert!(
                name.bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-'),
                "{name}"
            );
        }
    }

    #[test]
    fn baseline_is_there() {
        assert!(find("baseline").is_some());
        assert!(find("gate9").is_none());
    }

    #[test]
    fn gate1_has_a_judge_and_its_questions_have_none() {
        assert!(find("gate1").is_some_and(|run| run.judge.is_some()));
        assert!(find("gate1-questions").is_some_and(|run| run.judge.is_none()));
        let args = RunArgs::default();
        let questions = find("gate1-questions").map(|run| (run.run)(&args));
        assert_eq!(questions, Some(Err(base::Error::NotSupported("M04-S5"))));
    }

    #[test]
    fn a_verdict_passes_only_with_every_condition_and_no_block() {
        let condition = Condition {
            dataset: "d".into(),
            rule: "r".into(),
            measured: Some(1.0),
            limit: 2.0,
            unit: "bytes".into(),
            passed: true,
        };
        let mut verdict = Verdict {
            gate: "g".into(),
            conditions: vec![condition.clone()],
            blocked: vec![],
        };
        assert!(verdict.passed());
        verdict.blocked.push("no signature".into());
        assert!(!verdict.passed());
        verdict.blocked.clear();
        verdict.conditions.push(Condition {
            passed: false,
            ..condition
        });
        assert!(!verdict.passed());
        verdict.conditions.clear();
        assert!(!verdict.passed(), "nothing judged is not a pass");
    }
}
