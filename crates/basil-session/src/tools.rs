//! What an agent can ask about a project, and do to the one that is open. A host calls these on
//! the session a person has open, or to read, on one it opened from a file, so both give the same
//! answers (ADR 0007).

use crate::describe::{date, property};
use crate::design::{Outcome, Proposed, Step, no_group, part};
use crate::phase::{SequenceOrder, lag_text};
use crate::{Kind, Session};
use basil_core::schedule::DAY;
use basil_core::{Entity, EntityId, GroupId, Scene, Timestamp, Vec3};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::collections::{BTreeSet, HashSet};

/// Elements in an answer from `find`, unless the agent asks for another number.
pub const FIND_LIMIT: usize = 20;
/// The most it can ask for. An agent reads all of an answer, and a building has thousands.
pub const FIND_MOST: usize = 100;
/// The most text in an answer. Properties can be long, and agents cut off what they can't take:
/// Claude Code at 25,000 tokens, about twice this.
const FIND_TEXT: usize = 40_000;

/// Run the tool called `name`: what it found or what went wrong, both for the agent to read. One
/// that changes the project only proposes it, unless the person lets the agent edit
/// ([`Session::set_agent_edits`]). Once an agent has proposed or changed something, each answer
/// says what became of it.
///
/// # Errors
///
/// When there is no such tool, or the arguments ask for something the project doesn't have. The
/// text says what would work.
pub fn call(session: &mut Session, name: &str, arguments: &Value) -> Result<Value, String> {
    let mut answer = match name {
        "outline" => {
            let Nothing {} = parse(arguments)?;
            outline(session)
        }
        "find" => find(session, &parse(arguments)?)?,
        "sequence" => {
            let asked: Sequence = parse(arguments)?;
            let lag = i64::from(asked.days_between) * DAY;
            let done = session.agent_sequence(asked.group, lag, asked.order)?;
            told(session, &done)
        }
        "change" => {
            let Change { title, steps } = parse(arguments)?;
            let done = session.agent_change(&title, steps)?;
            told(session, &done)
        }
        "undo" => {
            let Nothing {} = parse(arguments)?;
            json!({"projectChanged": session.agent_undo()?})
        }
        _ => return Err(format!("there is no tool {name:?} for the open project")),
    };
    if let Some(latest) = session.agent_latest() {
        answer["yourLastChange"] = json!(latest);
    }
    Ok(answer)
}

/// What a change does and what comes next, for the agent that made it.
fn told(session: &mut Session, done: &Proposed) -> Value {
    let latest = session.agent_latest();
    let waits = latest.is_some_and(|l| l.outcome == Outcome::Waiting);
    let mut answer = json!({
        "effects": done.effects.describe(),
        "next": if waits {
            "Nothing has changed yet. The person sees this in Basil and keeps or discards it there, \
             so tell them. yourLastChange in your next answer says what they chose. Another \
             proposal replaces this one."
        } else {
            "It is in the project, as one undo step. undo takes it back."
        },
    });
    if !done.added.is_empty() && !waits {
        answer["added"] = json!(done.added);
    }
    if !done.order.is_empty() {
        answer["order"] = json!(done.order);
    }
    answer
}

/// Each of `groups` with what it holds and when that installs.
pub fn stages(scene: &Scene, groups: &[GroupId]) -> Vec<Value> {
    let row = |id: &GroupId| {
        let mut row = holding(scene.members(*id));
        row["id"] = json!(id);
        row["name"] = json!(scene.group(*id).map(|g| &g.name));
        row
    };
    groups.iter().map(row).collect()
}

fn parse<T: DeserializeOwned>(arguments: &Value) -> Result<T, String> {
    T::deserialize(arguments).map_err(|e| e.to_string())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Nothing {}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Sequence {
    group: Option<GroupId>,
    #[serde(default = "one")]
    days_between: u16,
    #[serde(default)]
    order: SequenceOrder,
}

fn one() -> u16 {
    1
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Change {
    title: String,
    steps: Vec<Step>,
}

fn outline(session: &Session) -> Value {
    let scene = session.engine().scene();
    let groups = scene.groups().iter().map(|g| {
        let after = g.predecessors.iter();
        let mut row = holding(scene.members(g.id));
        row["id"] = json!(g.id);
        row["name"] = json!(g.name);
        row["inside"] = json!(g.parent);
        row["elevation"] = json!(g.elevation);
        row["after"] = after
            .map(|p| json!({"group": p.id, "wait": lag_text(p.lag)}))
            .collect();
        row
    });
    let groups: Vec<Value> = groups.collect();
    let named = |id: EntityId| json!({"id": id, "name": scene.get(id).map(|e| &e.name)});
    let broken = scene.broken_connections().into_iter().map(|b| {
        json!({
            "run": named(b.run),
            "side": b.side,
            "component": named(b.component),
            "gapMeters": b.gap.map(|gap| (gap * 1e3).round() / 1e3),
        })
    });
    let broken: Vec<Value> = broken.collect();
    let mut found = holding(scene.entities().iter());
    found["groups"] = json!(groups);
    found["brokenConnections"] = json!(broken);
    found
}

/// How many elements there are, how many of them are already there, and when the first and last
/// of the rest install.
pub fn holding<'a>(elements: impl Iterator<Item = &'a Entity>) -> Value {
    let starts: Vec<Option<Timestamp>> = elements.map(|e| e.lifespan.start).collect();
    let dated = || starts.iter().flatten().copied();
    json!({
        "elements": starts.len(),
        "alreadyThere": starts.len() - dated().count(),
        "first": dated().min().map(date),
        "last": dated().max().map(date),
    })
}

#[derive(Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Find {
    name: Option<String>,
    #[serde(rename = "type")]
    kind: Option<String>,
    group: Option<GroupId>,
    selected: bool,
    properties: bool,
    limit: usize,
    skip: usize,
}

impl Default for Find {
    fn default() -> Self {
        Find {
            name: None,
            kind: None,
            group: None,
            selected: false,
            properties: false,
            limit: FIND_LIMIT,
            skip: 0,
        }
    }
}

fn find(session: &Session, asked: &Find) -> Result<Value, String> {
    let scene = session.engine().scene();
    if !(1..=FIND_MOST).contains(&asked.limit) {
        return Err(format!("limit is 1 to {FIND_MOST}"));
    }
    if let Some(id) = asked.group.filter(|id| scene.group(*id).is_none()) {
        return Err(no_group(id));
    }
    let kind = asked.kind.as_deref().map(|label| kind(scene, label));
    let kind = kind.transpose()?;
    let name = asked.name.as_deref().map(str::to_lowercase);
    let selected = asked.selected.then(|| selection(session));
    let matches = |e: &&Entity| {
        name.as_ref()
            .is_none_or(|n| e.name.to_lowercase().contains(n))
            && kind.is_none_or(|k| Kind::of(e) == k)
            && asked
                .group
                .is_none_or(|g| e.group.is_some_and(|own| scene.is_within(own, g)))
            && selected.as_ref().is_none_or(|ids| ids.contains(&e.id))
    };
    let found: Vec<&Entity> = scene.entities().iter().filter(matches).collect();
    let mut elements: Vec<Value> = Vec::new();
    let mut text = 0;
    for e in found.iter().skip(asked.skip).take(asked.limit) {
        let row = element(session, e, asked.properties);
        text += row.to_string().len();
        // One at least, or asking for the rest would never end.
        if text > FIND_TEXT && !elements.is_empty() {
            break;
        }
        elements.push(row);
    }
    let next = asked.skip.saturating_add(elements.len());
    let mut answer = json!({"matches": found.len(), "elements": elements});
    if next < found.len() {
        answer["more"] = json!(format!(
            "{} more match. Narrow the search, or ask again with skip {next}.",
            found.len() - next
        ));
    }
    Ok(answer)
}

/// The type called `label`, or which ones the project has.
fn kind(scene: &Scene, label: &str) -> Result<Kind, String> {
    let known = Kind::ALL.into_iter();
    let mut known = known.filter(|k| k.label().eq_ignore_ascii_case(label.trim()));
    known.next().ok_or_else(|| {
        let types = scene.entities().iter().map(|e| Kind::of(e).label());
        let types: BTreeSet<&str> = types.collect();
        let types: Vec<&str> = types.into_iter().collect();
        format!(
            "there is no type {label:?}. This project has: {}",
            types.join(", ")
        )
    })
}

/// What the person has selected: elements, or everything in a group.
fn selection(session: &Session) -> HashSet<EntityId> {
    match session.selected_group() {
        Some(group) => {
            let members = session.engine().scene().members(group);
            members.map(|e| e.id).collect()
        }
        None => session.selected().iter().copied().collect(),
    }
}

fn element(session: &Session, e: &Entity, properties: bool) -> Value {
    let scene = session.engine().scene();
    // Placed as in a design request, so an agent has one way to say where something is.
    let placed = part(scene, e, Vec3::ZERO, false);
    let mut row = json!({
        "id": e.id,
        "name": e.name,
        "type": placed.kind,
        "group": scene.group_of(e).map(|g| json!({"id": g.id, "name": g.name})),
        "at": placed.at,
        "size": placed.size,
        "turn": placed.turn,
        "installs": e.lifespan.start.map(date),
        "comesOut": e.lifespan.end.map(date),
    });
    if session.engine().is_hidden(e.id) {
        row["hidden"] = json!(true);
    }
    if properties {
        let own = e.properties.iter();
        row["properties"] = own
            .map(|(key, v)| (key.clone(), json!(property(v))))
            .collect();
    }
    row
}
