use super::{SEED, TAIL};
use crate::windows::recovery::instrument::STAGES;
use anyhow::{Result, ensure};
use std::collections::BTreeSet;

type Name = &'static str;

#[derive(Clone, Copy)]
pub struct Case {
    pub mode: Name,
    pub stage: Name,
    pub first: Name,
    pub outcome: Name,
    pub change: Name,
    pub hold: bool,
}

impl Case {
    pub fn name(self) -> String {
        format!(
            "{}-{}-{}-{}{}",
            self.mode,
            self.stage,
            self.first,
            self.change,
            if self.hold { "-hold" } else { "" }
        )
    }
    pub fn existing(self) -> bool {
        self.mode == "to"
    }
    pub fn lock(self) -> bool {
        matches!(self.change, "busy" | "exclusive")
    }
    pub fn staging(self) -> bool {
        matches!(self.stage, "stage" | "saved")
    }
    pub fn published(self) -> bool {
        matches!(self.stage, "published" | "created")
    }
    pub fn planned(self) -> &'static [u8] {
        if self.existing() {
            b"seed\ntail-data"
        } else {
            TAIL
        }
    }
    pub fn durable(self) -> Name {
        match self.stage {
            "prepared" | "stage" | "saved" | "published" | "created" => "prepared",
            "done" => "done",
            _ => "writing",
        }
    }
    pub fn stopped(self) -> Option<&'static [u8]> {
        match self.stage {
            "prepared" | "stage" | "saved" => self.existing().then_some(SEED),
            "published" | "created" | "writing" => Some(if self.existing() { SEED } else { b"" }),
            "partial" => Some(if self.existing() {
                b"seed\ntail"
            } else {
                b"tail"
            }),
            _ => Some(self.planned()),
        }
    }
    pub fn restart(self) -> Option<&'static [u8]> {
        match self.change {
            "edit" => Some(if self.stage == "prepared" {
                b"edit"
            } else {
                b"seed\ntail-edit"
            }),
            "restore" => Some(SEED),
            "delete" => None,
            "occupy" => Some(b"other"),
            "busy" | "exclusive" if self.stopped().is_none() => Some(b"other"),
            "identical" | "recreate" => Some(self.planned()),
            _ => self.stopped(),
        }
    }
    pub fn resumable(self) -> bool {
        matches!(self.stage, "prepared" | "stage") && self.change == "none"
    }
    pub fn independent(self) -> bool {
        self.change == "edit" && self.outcome != "blocked"
    }
    pub fn held_replacement(self) -> bool {
        self.hold && self.change == "replace" && self.outcome != "blocked"
    }

    fn check(self) -> Result<()> {
        let c = self;
        if c.change == "move" {
            ensure!(
                c.stopped().is_some() && (c.first == "candidate") == (c.outcome == "done"),
                "rename expectation"
            );
            return Ok(());
        }
        let expected = if c.change == "exclude" {
            match c.stage {
                "prepared" => "cancelled",
                "partial" => "blocked",
                "flushed" | "done" => "done",
                _ => anyhow::bail!("scope expectation"),
            }
        } else {
            match c.durable() {
                "prepared" if !c.existing() => {
                    if c.restart().is_none() && matches!(c.stage, "stage" | "prepared") {
                        "done"
                    } else {
                        "blocked"
                    }
                }
                "prepared" => {
                    if c.restart() == Some(SEED) && c.change != "replace" {
                        "done"
                    } else {
                        "cancelled"
                    }
                }
                "writing" => {
                    if c.restart() == Some(c.planned())
                        && !matches!(c.change, "replace" | "recreate")
                    {
                        "done"
                    } else {
                        "blocked"
                    }
                }
                _ => "done",
            }
        };
        ensure!(c.outcome == expected, "expected state {}", c.name());
        if c.stage == "partial" {
            let n = if c.existing() { SEED.len() } else { 0 };
            let planned = c.planned();
            ensure!(
                c.stopped() == Some(&planned[..n + (planned.len() - n) / 2])
                    && c.stopped() != Some(planned),
                "partial bytes"
            );
        }
        if c.change == "replace" {
            ensure!(c.restart() == c.stopped(), "replacement bytes");
        }
        Ok(())
    }
}

pub fn cases() -> Result<Vec<Case>> {
    let mut matrix = vec![];
    let mut add = |mode, stage, first, outcome, change, hold| {
        matrix.push(Case {
            mode,
            stage,
            first,
            outcome,
            change,
            hold,
        })
    };
    let modes = ["new", "to"];
    let routes = ["scan", "add"];
    for mode in modes {
        for first in routes {
            for &stage in &STAGES[..6] {
                add(
                    mode,
                    stage,
                    first,
                    if matches!(stage, "writing" | "partial") {
                        "blocked"
                    } else {
                        "done"
                    },
                    "none",
                    false,
                );
            }
        }
    }
    add("to", "prepared", "scan", "cancelled", "edit", false);
    for hold in [false, true] {
        add("to", "prepared", "add", "cancelled", "replace", hold);
        add("to", "done", "scan", "done", "replace", hold);
    }
    for first in routes {
        for change in ["occupy", "identical"] {
            add("new", "prepared", first, "blocked", change, false);
        }
    }
    for (mode, stage, first, change) in [
        ("to", "writing", "scan", "edit"),
        ("to", "partial", "add", "edit"),
        ("to", "flushed", "add", "edit"),
        ("to", "flushed", "scan", "restore"),
        ("to", "flushed", "scan", "delete"),
        ("to", "flushed", "add", "replace"),
        ("new", "db_in_progress", "scan", "replace"),
    ] {
        add(mode, stage, first, "blocked", change, false);
    }
    add("to", "done", "scan", "done", "edit", false);
    for (first, change) in [
        ("add", "none"),
        ("scan", "none"),
        ("scan", "edit"),
        ("scan", "identical"),
        ("add", "replace"),
    ] {
        add("new", "created", first, "blocked", change, false);
    }
    for lock in ["busy", "exclusive"] {
        for first in routes {
            add("new", "created", first, "blocked", lock, false);
            add("new", "prepared", first, "blocked", lock, false);
            add("to", "flushed", first, "done", lock, false);
        }
    }
    for when in ["immediate", "held"] {
        for (mode, stage) in [
            ("new", "created"),
            ("new", "writing"),
            ("new", "partial"),
            ("to", "writing"),
            ("to", "partial"),
        ] {
            add(mode, stage, when, "blocked", "move", false);
        }
    }
    add("new", "created", "locked", "blocked", "move", false);
    add("to", "done", "candidate", "done", "move", true);
    for mode in modes {
        for (stage, terminal) in [
            ("prepared", "cancelled"),
            ("partial", "blocked"),
            ("flushed", "done"),
            ("done", "done"),
        ] {
            add(mode, stage, "scope", terminal, "exclude", false);
        }
    }
    for first in routes {
        add("new", "stage", first, "done", "none", false);
        add("new", "saved", first, "blocked", "none", false);
        add("new", "published", first, "blocked", "none", false);
        add("new", "published", first, "blocked", "delete", false);
    }
    for when in ["immediate", "held", "locked", "recent", "recreated"] {
        add("new", "published", when, "blocked", "move", false);
    }
    for (mode, stage) in [
        ("new", "published"),
        ("new", "flushed"),
        ("to", "partial"),
        ("to", "flushed"),
    ] {
        add(mode, stage, "scan", "blocked", "recreate", false);
    }
    for (stage, outcome) in [
        ("published", "blocked"),
        ("flushed", "done"),
        ("done", "done"),
    ] {
        add("new", stage, "scan", outcome, "recent", false);
    }
    ensure!(
        matrix.len() == 98
            && matrix
                .iter()
                .map(|c| c.name())
                .collect::<BTreeSet<_>>()
                .len()
                == 98,
        "case matrix"
    );
    for case in &matrix {
        case.check()?;
    }
    for mode in modes {
        for first in routes {
            for &stage in &STAGES[..6] {
                ensure!(
                    matrix.iter().any(|c| c.mode == mode
                        && c.stage == stage
                        && c.change == "none"
                        && c.first == first),
                    "base coverage"
                );
            }
        }
    }
    Ok(matrix)
}
