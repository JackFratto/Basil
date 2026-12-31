//! What an agent that calls Basil's functions does to the open project (ADR 0007). It proposes: the
//! change becomes the one option of a round, for the person to keep or not. Or it edits directly,
//! once the person allows that. Either way the change is worked out as an option is, and is one
//! undo step.

use super::{Design, Effects, MAX_STEPS, MAX_TITLE, Round, Step, Suggestion, Work, bounds};
use crate::Session;
use crate::phase::SequenceOrder;
use basil_core::{EntityId, GroupId, Vec3};
use serde::Serialize;
use serde_json::Value;

/// What became of an agent's change.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Outcome {
    /// Proposed, and the person hasn't chosen.
    Waiting,
    /// In the project.
    Kept,
    Discarded,
    /// Something it touches changed before the person chose.
    Outdated,
    /// It was in the project, and was undone.
    Undone,
    /// The agent took back its proposal.
    Withdrawn,
}

/// An agent's latest change.
#[derive(Clone, Debug, Serialize)]
pub struct Latest {
    #[serde(skip)]
    pub(super) id: u32,
    pub title: String,
    pub outcome: Outcome,
}

/// What a change does, for the agent that made it.
pub struct Proposed {
    pub effects: Effects,
    pub added: Vec<EntityId>,
    /// For a sequence, each group in order with its dates.
    pub order: Vec<Value>,
}

/// How an agent's changes are named in the undo history.
const BY: &str = "Agent: ";

impl Session {
    /// Whether an agent's changes go straight into the project.
    pub fn agent_edits(&self) -> bool {
        self.board.edits
    }

    /// The person lets their agent edit directly, or no longer. For a control that they press: no
    /// tool can do this. It is off again after [`Session::set_agent_connected`].
    pub fn set_agent_edits(&mut self, allowed: bool) {
        self.board.edits = allowed;
        self.outbox.changes.tool = true;
    }

    /// The latest change an agent made through its tools, and what became of it.
    pub fn agent_latest(&mut self) -> Option<&Latest> {
        self.settle_designs();
        self.board.latest.as_ref()
    }

    /// Propose `steps`, or make them if the person lets the agent edit. Places are in the
    /// project's own coordinates.
    ///
    /// # Errors
    ///
    /// When a step can't be done. The text says which and why, and nothing changes.
    pub fn agent_change(&mut self, title: &str, steps: Vec<Step>) -> Result<Proposed, String> {
        let title = title.trim();
        if title.is_empty() || title.chars().count() > MAX_TITLE {
            return Err(format!("the title is 1 to {MAX_TITLE} characters"));
        }
        if !(1..=MAX_STEPS).contains(&steps.len()) {
            return Err(format!("a change has 1 to {MAX_STEPS} steps"));
        }
        self.agent_does(Work::Steps(Suggestion {
            title: title.into(),
            steps,
        }))
    }

    /// Propose what [`Session::sequence`] does, or do it if the person lets the agent edit.
    ///
    /// # Errors
    ///
    /// When there is nothing to sequence, or links between elements say otherwise.
    pub fn agent_sequence(
        &mut self,
        group: Option<GroupId>,
        lag: i64,
        order: SequenceOrder,
    ) -> Result<Proposed, String> {
        let scene = self.engine.scene();
        let what = match group {
            Some(id) => &scene.group(id).ok_or_else(|| no_group(id))?.name,
            None => "the project",
        };
        self.agent_does(Work::Sequence {
            title: format!("Sequence {what}"),
            group,
            lag,
            order,
        })
    }

    fn agent_does(&mut self, mut work: Work) -> Result<Proposed, String> {
        self.free_for_agent()?;
        let scene = self.engine.scene();
        // As in a request, places are kept near zero, wherever the survey origin is.
        let middle = bounds(scene.entities().iter()).map_or(Vec3::ZERO, |b| b.center());
        let frame = (middle / 1e3).round() * 1e3;
        let (mut touched, mut rescheduled) = (Vec::new(), Vec::new());
        if let Work::Steps(suggestion) = &mut work {
            for step in &mut suggestion.steps {
                match step {
                    Step::Add { at, .. } => *at -= frame,
                    Step::Move { entities, .. }
                    | Step::Turn { entities, .. }
                    | Step::Remove { entities } => touched.extend_from_slice(entities),
                    Step::Resize { entity, .. } => touched.push(*entity),
                    Step::Schedule { entities, .. } => rescheduled.extend_from_slice(entities),
                }
            }
        }
        let touched = touched.into_iter().filter_map(|id| scene.get(id));
        let sent = touched
            // A run's path has its own review, so a change never moves one.
            .filter(|e| e.route.is_none())
            .map(|e| (e.id, e.pose()))
            .collect();
        let dated = rescheduled.into_iter().filter_map(|id| scene.get(id));
        let dated = dated.map(|e| (e.id, e.lifespan)).collect();
        let mut round = Round {
            id: 0,
            words: String::new(),
            frame,
            sent,
            dated,
            group: None,
            today: self.engine.time(),
            options: None,
            shown: None,
            proposed: true,
        };
        let design = round.prepare(scene, work)?;
        let added = design.after.iter().map(|(id, _)| *id);
        let done = Proposed {
            effects: design.effects.clone(),
            added: added.filter(|id| scene.get(*id).is_none()).collect(),
            order: design.order.clone(),
        };
        round.id = self.next_ticket().ok_or("restart Basil first")?;
        let (id, title) = (round.id, design.title().to_owned());
        let outcome = if self.board.edits {
            self.record_for_agent(id, &design)?;
            self.board.round = None;
            Outcome::Kept
        } else {
            round.options = Some(vec![design]);
            // The person may be about to keep the one before. They look at this one first.
            let undecided = self.board.round.is_some()
                || self.board.latest.as_ref().is_some_and(|l| {
                    use Outcome::{Outdated, Waiting, Withdrawn};
                    matches!(l.outcome, Waiting | Outdated | Withdrawn)
                });
            round.shown = (!undecided).then_some(0);
            self.board.round = Some(round);
            Outcome::Waiting
        };
        self.board.stale = false;
        self.board.latest = Some(Latest { id, title, outcome });
        self.designs_changed();
        Ok(done)
    }

    /// Put an agent's change in the project as one undo step that carries its name.
    pub(super) fn record_for_agent(&mut self, id: u32, design: &Design) -> Result<(), String> {
        self.edit(&format!("{BY}{}", design.title()), &design.commands)
            .map_err(|e| e.to_string())?;
        if let Some(change) = self.history.undo.last_mut() {
            change.design = Some(id);
        }
        self.board.own.push(id);
        Ok(())
    }

    /// Take back the agent's own last change: a proposal that waits, or an edit if the person lets
    /// the agent edit. Returns whether the project changed.
    ///
    /// # Errors
    ///
    /// When there is none, or something else changed since. Then only the person can undo.
    pub fn agent_undo(&mut self) -> Result<bool, String> {
        self.free_for_agent()?;
        if self.board.round.take_if(|r| r.proposed).is_some() {
            if let Some(latest) = &mut self.board.latest {
                latest.outcome = Outcome::Withdrawn;
            }
            self.designs_changed();
            return Ok(false);
        }
        let history = &self.history;
        let known = |id: &u32| {
            let mut all = history.undo.iter().chain(&history.redo);
            all.any(|c| c.design == Some(*id))
        };
        self.board.own.retain(known);
        let Some(&id) = self.board.own.last() else {
            return Err("there is no change of yours to take back".into());
        };
        if !self.board.edits {
            return Err(
                "the person decides what stays in the project: ask them to press Undo in Basil, \
                 or propose the opposite"
                    .into(),
            );
        }
        if self.history.undo.last().and_then(|c| c.design) != Some(id) {
            let undone = self.history.redo.iter().any(|c| c.design == Some(id));
            return Err(if undone {
                "the person already took your last change back".into()
            } else {
                "the project changed after your last change, so only the person can undo".into()
            });
        }
        self.undo().map_err(|e| e.to_string())?;
        self.board.own.pop();
        let label = self.redo_label().unwrap_or_default();
        self.board.latest = Some(Latest {
            id,
            title: label.strip_prefix(BY).unwrap_or(label).into(),
            outcome: Outcome::Undone,
        });
        Ok(true)
    }

    /// An agent never cuts off what the person is doing.
    fn free_for_agent(&mut self) -> Result<(), String> {
        if self.building() || self.is_editing() {
            return Err(
                "the person is in the middle of drawing or moving something. Try again when they \
                 have finished"
                    .into(),
            );
        }
        self.settle_designs();
        Ok(())
    }
}

pub(crate) fn no_group(id: GroupId) -> String {
    format!("there is no group with id {}. outline lists them", id.0)
}
