//! Files from other tools, once a reader has made groups and elements of them: as a project of
//! their own, or as part of the one that is open.

use crate::Session;
use basil_core::{
    Command, EngineError, EntityId, Group, GroupId, ImportIssue, ImportReport, ImportedModel,
    Timestamp,
};
use std::collections::BTreeSet;

/// A project of only `model`, for [`Session::open`]. It counts as saved, since the file has it.
///
/// # Errors
///
/// When the model isn't valid, such as an element in a group it doesn't have.
pub fn project(model: ImportedModel) -> Result<Session, EngineError> {
    let mut session = Session::new();
    session.dispatch(&Command::SetGroups {
        groups: model.groups,
    })?;
    session.dispatch(&Command::UpsertEntities {
        entities: model.entities,
    })?;
    session.set_hidden(&model.hidden, true)?;
    session.mark_saved();
    Ok(session)
}

/// What became of a file's products, in a line: "214 elements · 3 without a shape".
pub fn summary(model: &ImportedModel) -> String {
    let ImportReport {
        without_shape,
        failed,
        incomplete,
        ..
    } = &model.report;
    let shown = model.entities.len();
    let mut parts = vec![format!(
        "{shown} element{}",
        if shown == 1 { "" } else { "s" }
    )];
    let entities = || model.entities.iter().map(|e| e.lifespan);
    let existing = entities().filter(|l| l.start.is_none() && l.end.is_none());
    let removed = entities().filter(|l| l.start.is_none() && l.end.is_some());
    for (count, what) in [
        (existing.count(), "existing"),
        (removed.count(), "to come out"),
        (*without_shape, "without a shape"),
        (failed.len(), "couldn't be read"),
        (incomplete.len(), "incomplete"),
    ] {
        if count > 0 {
            parts.push(format!("{count} {what}"));
        }
    }
    parts.join(" · ")
}

/// Each problem in a file, in a line. Elements with the same name and problem share one.
pub fn details(report: &ImportReport) -> Vec<String> {
    let mut problems: Vec<(&ImportIssue, usize)> = Vec::new();
    for issue in report.failed.iter().chain(&report.incomplete) {
        let same = |(other, _): &&mut (&ImportIssue, usize)| {
            other.name == issue.name && other.reason == issue.reason
        };
        match problems.iter_mut().find(same) {
            Some((_, count)) => *count += 1,
            None => problems.push((issue, 1)),
        }
    }
    let mut lines: Vec<String> = problems
        .into_iter()
        .map(|(ImportIssue { name, reason, .. }, count)| match count {
            1 => format!("{name}: {reason}"),
            _ => format!("{name} ({count} of them): {reason}"),
        })
        .collect();
    if report.skipped_properties > 0 {
        lines.push(format!(
            "{} properties or materials are of a kind Basil can't read yet",
            report.skipped_properties
        ));
    }
    lines
}

impl Session {
    /// The day to install elements on that are imported now: the first of the schedule, so that
    /// they show all along it until they get dates of their own.
    pub fn first_day(&self) -> Timestamp {
        let entities = self.engine.scene().entities();
        self.schedule_range()
            .map(|(start, _)| start)
            .or_else(|| entities.iter().filter_map(|e| e.lifespan.start).min())
            .unwrap_or(self.engine.time())
    }

    /// Add `model` to the project in a group called `name`, as one undoable step, and frame
    /// what shows of it.
    ///
    /// # Errors
    ///
    /// When the model isn't valid or the project has no IDs left for it. Nothing changes then.
    pub fn import(&mut self, name: &str, model: ImportedModel) -> Result<(), EngineError> {
        let full = || EngineError::InvalidEdit {
            reason: "the project has no room for that many elements".into(),
        };
        // The model counts its own from 1.
        let scene = self.engine.scene();
        let before = scene.next_entity_id().ok_or_else(full)?.0 - 1;
        let entity = |id: EntityId| id.0.checked_add(before).map(EntityId).ok_or_else(full);
        let last = scene.groups().iter().map(|g| g.id.0).max().unwrap_or(0);
        let root = GroupId(last.checked_add(1).ok_or_else(full)?);
        let group = |id: GroupId| id.0.checked_add(root.0).map(GroupId).ok_or_else(full);

        let mut groups = vec![Group {
            id: root,
            name: name.into(),
            parent: None,
            elevation: None,
            predecessors: vec![],
            note: String::new(),
        }];
        for own in model.groups {
            groups.push(Group {
                id: group(own.id)?,
                parent: Some(own.parent.map_or(Ok(root), group)?),
                ..own
            });
        }
        let mut entities = model.entities;
        for own in &mut entities {
            own.id = entity(own.id)?;
            own.group = Some(own.group.map_or(Ok(root), group)?);
        }
        let hidden: BTreeSet<EntityId> = model
            .hidden
            .into_iter()
            .map(entity)
            .collect::<Result<_, _>>()?;
        let bounds = entities
            .iter()
            .filter(|e| !hidden.contains(&e.id))
            .map(|e| e.world_bounds())
            .reduce(|a, b| a.union(&b));

        self.edit(
            &format!("Import {name}"),
            &[
                Command::UpsertGroups { groups },
                Command::UpsertEntities { entities },
            ],
        )?;
        let hide = Command::SetHidden {
            ids: hidden.into_iter().collect(),
            hidden: true,
        };
        self.dispatch_view(&hide)?;
        // Redo adds them again, so it has to hide them again.
        if let Some(step) = self.history.undo.last_mut() {
            step.redo.push(hide);
        }
        if let Some(bounds) = bounds {
            self.dispatch(&Command::FrameBounds { bounds })?;
        }
        Ok(())
    }
}
