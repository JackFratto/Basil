//! Designing with a personal agent: a person asks in words, and flips through the options that
//! come back as ghosts in the scene before keeping one.
//!
//! An option is a list of ordinary [`Command`]s that already ran on a scratch engine holding the
//! same scene, so what the ghost shows is what keeping it does. Nothing reaches the project or its
//! history until then, and keeping is one undo step. The request and reply are part of the adapter
//! contract (`docs/personal-agent.md`).

mod propose;

pub(crate) use propose::no_group;
pub use propose::{Latest, Outcome, Proposed};

use crate::agent::MAX_REACH;
use crate::catalog::{self, Asset, CATALOG};
use crate::describe::{cost, date, money, parse_date};
use crate::phase::{SequenceOrder, sequenced};
use crate::{Kind, SelectMode, Session, new_element, resized};
use basil_core::sketch::Sketch;
use basil_core::{
    Aabb, Command, Engine, EngineError, Entity, EntityId, GroupId, Lifespan, Pose, Scene,
    Timestamp, Tool, Vec3,
};
use glam::DQuat;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// How many parts a request describes, nearest the selection first.
pub const MAX_PARTS: usize = 200;
const MAX_OPTIONS: usize = 3;
const MAX_STEPS: usize = 40;
const MAX_TITLE: usize = 40;
const MAX_WORDS: usize = 500;
const MAX_EARLIER: usize = 4;

// ---------------------------------------------------------------------------- the contract

#[derive(Clone, Debug, Serialize)]
#[serde(tag = "type", rename = "design")]
pub struct DesignRequest {
    pub id: u32,
    pub words: String,
    pub today: Timestamp,
    pub parts: Vec<Part>,
    pub connections: Vec<Connection>,
    pub catalog: Vec<Offer>,
    pub earlier: Vec<Earlier>,
}

/// A shown element, placed by the center of its underside.
#[derive(Clone, Debug, Serialize)]
pub struct Part {
    pub entity: EntityId,
    pub name: String,
    #[serde(rename = "type")]
    pub kind: &'static str,
    pub group: Option<String>,
    pub at: Vec3,
    pub size: Vec3,
    /// Degrees counterclockwise about the vertical.
    pub turn: f64,
    pub start: Option<Timestamp>,
    pub end: Option<Timestamp>,
    /// Whether an option may change it.
    pub change: bool,
}

/// A service run and the sent parts it joins.
#[derive(Clone, Debug, Serialize)]
pub struct Connection {
    pub run: EntityId,
    pub parts: Vec<EntityId>,
}

/// A catalog asset an option may add.
#[derive(Clone, Debug, Serialize)]
pub struct Offer {
    pub asset: &'static str,
    pub name: &'static str,
    pub size: Vec3,
}

/// A previous round of the conversation, and the option on screen when it ended.
#[derive(Clone, Debug, Serialize)]
pub struct Earlier {
    #[serde(skip)]
    round: u32,
    pub words: String,
    /// Whether the option is in the project: kept, and not undone since.
    pub kept: bool,
    pub option: Option<Suggestion>,
}

/// The options stay raw here, so a bad one can be dropped without losing the others.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DesignReply {
    pub id: u32,
    pub options: Vec<serde_json::Value>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Suggestion {
    pub title: String,
    pub steps: Vec<Step>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase", deny_unknown_fields)]
pub enum Step {
    Move {
        entities: Vec<EntityId>,
        delta: Vec3,
    },
    Turn {
        entities: Vec<EntityId>,
        degrees: f64,
    },
    Resize {
        entity: EntityId,
        size: Vec3,
    },
    Add {
        asset: String,
        at: Vec3,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        turn: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        size: Option<Vec3>,
    },
    Remove {
        entities: Vec<EntityId>,
    },
    /// Install on another day (`YYYY-MM-DD`), and come out as long after as before. Only for an
    /// agent's tools: a request in words is about the layout.
    Schedule {
        entities: Vec<EntityId>,
        installs: String,
    },
}

// ------------------------------------------------------------------------ rounds and options

/// What keeping an option would do, worked out by Basil rather than claimed by the agent.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Effects {
    pub changed: usize,
    pub added: usize,
    pub removed: usize,
    /// Parts that stay where they are and go in or come out on other days.
    pub rescheduled: usize,
    /// Groups that install after other groups than they did, or after another wait.
    pub relinked: usize,
    /// Connections that would break, and broken ones that would meet again.
    pub breaks: usize,
    pub mends: usize,
    /// Cost of the parts added less those removed, when they share a currency.
    pub cost: Option<(f64, String)>,
    /// Parts added or removed whose cost can't be counted: unpriced, or in another currency.
    pub uncosted: usize,
    /// How many days later the last part goes in (negative: earlier).
    pub finish_days: i64,
}

impl Effects {
    fn between(before: &Scene, after: &Scene) -> Effects {
        let mut e = Effects::default();
        let mut costs: Vec<(f64, String)> = Vec::new();
        let mut price = |part: &Entity, sign: f64| {
            if let Some((amount, currency)) = cost(part) {
                costs.push((sign * amount, currency.into()));
            } else {
                e.uncosted += 1;
            }
        };
        for part in after.entities() {
            match before.get(part.id) {
                None => {
                    e.added += 1;
                    price(part, 1.0);
                }
                Some(old) if old.pose() != part.pose() => e.changed += 1,
                Some(old) if old.lifespan != part.lifespan => e.rescheduled += 1,
                Some(_) => {}
            }
        }
        for part in before.entities() {
            if after.get(part.id).is_none() {
                e.removed += 1;
                price(part, -1.0);
            }
        }
        let was = |id| before.group(id).map(|g| &g.predecessors);
        let groups = after.groups().iter();
        e.relinked = groups
            .filter(|g| was(g.id) != Some(&g.predecessors))
            .count();
        if let Some((_, currency)) = costs.first().cloned() {
            if costs.iter().all(|(_, c)| *c == currency) {
                let total = costs.iter().map(|(amount, _)| amount).sum();
                e.cost = (total != 0.0).then_some((total, currency));
            } else {
                e.uncosted += costs.len();
            }
        }
        let broken = |scene: &Scene| -> BTreeSet<_> {
            scene
                .broken_connections()
                .iter()
                .map(|b| (b.run, b.side == basil_core::RouteSide::Start))
                .collect()
        };
        let (was, is) = (broken(before), broken(after));
        e.breaks = is.difference(&was).count();
        e.mends = was.difference(&is).count();
        let finish = |scene: &Scene| {
            scene
                .entities()
                .iter()
                .filter_map(|p| p.lifespan.start)
                .max()
                .map(|t| t.0.div_euclid(86_400))
        };
        if let (Some(a), Some(b)) = (finish(before), finish(after)) {
            e.finish_days = b - a;
        }
        e
    }

    /// `"Changes 3 parts · breaks 2 connections · same cost · finishes the same day"`.
    pub fn describe(&self) -> String {
        let count = |n: usize, one: &str| format!("{n} {one}{}", if n == 1 { "" } else { "s" });
        let mut facts = Vec::new();
        for (verb, n, noun) in [
            ("changes", self.changed, "part"),
            ("adds", self.added, "part"),
            ("removes", self.removed, "part"),
            ("reschedules", self.rescheduled, "part"),
            ("changes the order of", self.relinked, "group"),
            ("breaks", self.breaks, "connection"),
            ("mends", self.mends, "connection"),
        ] {
            if n > 0 {
                facts.push(format!("{verb} {}", count(n, noun)));
            }
        }
        if let Some((amount, currency)) = &self.cost {
            let than = if *amount > 0.0 { "more" } else { "less" };
            facts.push(format!("{} {than}", money(amount.abs(), currency)));
        } else if self.uncosted == 0 {
            facts.push("same cost".into());
        }
        if self.uncosted > 0 {
            facts.push(format!("cost unknown for {}", count(self.uncosted, "part")));
        }
        let days = count(self.finish_days.unsigned_abs() as usize, "day");
        facts.push(match self.finish_days {
            0 => "finishes the same day".into(),
            d if d > 0 => format!("finishes {days} later"),
            _ => format!("finishes {days} earlier"),
        });
        crate::describe::label(&facts.join(" · "))
    }
}

/// What an option does, to work it out again when the project changes.
#[derive(Clone, Debug)]
enum Work {
    Steps(Suggestion),
    /// As [`Session::sequence`].
    Sequence {
        title: String,
        group: Option<GroupId>,
        lag: i64,
        order: SequenceOrder,
    },
}

/// An option ready to look at.
#[derive(Clone, Debug)]
pub struct Design {
    work: Work,
    commands: Vec<Command>,
    /// The parts it changes and adds, as they would be.
    after: Vec<(EntityId, Pose)>,
    /// The parts it changes and removes, as they are.
    before: Vec<Pose>,
    effects: Effects,
    /// The groups a sequence puts in order, as [`crate::tools::stages`] tells an agent.
    order: Vec<serde_json::Value>,
    /// The new dates of groups or parts for the person, since they can't be drawn.
    detail: String,
}

impl Design {
    pub fn title(&self) -> &str {
        match &self.work {
            Work::Steps(suggestion) => &suggestion.title,
            Work::Sequence { title, .. } => title,
        }
    }

    /// When the groups or parts it reschedules would install. Empty if it sets no dates.
    pub fn detail(&self) -> &str {
        &self.detail
    }

    pub fn effects(&self) -> &Effects {
        &self.effects
    }

    /// The parts it changes and adds, as they would be.
    pub fn ghosts(&self) -> &[(EntityId, Pose)] {
        &self.after
    }
}

/// One ask and what came back.
pub struct Round {
    id: u32,
    words: String,
    /// Where the request's coordinates start from.
    frame: Vec3,
    /// The parts that may change, as they were when asked.
    sent: BTreeMap<EntityId, Pose>,
    /// The parts that may be rescheduled, with their dates when asked.
    dated: BTreeMap<EntityId, Lifespan>,
    /// The group new parts join.
    group: Option<GroupId>,
    today: Timestamp,
    options: Option<Vec<Design>>,
    shown: Option<usize>,
    /// An agent proposed it unasked, through its tools.
    proposed: bool,
}

impl Round {
    pub fn id(&self) -> u32 {
        self.id
    }

    pub fn words(&self) -> &str {
        &self.words
    }

    /// Whether an agent proposed this through its tools, rather than answering the person's words.
    pub fn is_proposal(&self) -> bool {
        self.proposed
    }

    /// `None` while the agent is thinking. Empty once later edits outdated every option.
    pub fn options(&self) -> Option<&[Design]> {
        self.options.as_deref()
    }

    /// The option drawn in the scene, or `None` for the layout as it is now.
    pub fn shown(&self) -> Option<usize> {
        self.shown
    }

    fn shown_design(&self) -> Option<&Design> {
        self.options.as_ref()?.get(self.shown?)
    }

    /// Do the work on a copy of `scene`. The error says why it can't be done: it breaks a rule,
    /// changes nothing, or touches a part that has changed since the agent saw it.
    fn prepare(&self, scene: &Scene, work: Work) -> Result<Design, String> {
        let mut scratch = Engine::new();
        for command in crate::project::contents(scene) {
            scratch.dispatch(&command).map_err(|e| e.to_string())?;
        }
        let mut commands = Vec::new();
        let mut order = Vec::new();
        let detail;
        match &work {
            Work::Steps(suggestion) => {
                for (i, step) in suggestion.steps.iter().enumerate() {
                    let done = self.command(scene, scratch.scene(), step).and_then(|c| {
                        scratch.dispatch(&c).map_err(|e| e.to_string())?;
                        on_time(scratch.scene(), step)?;
                        Ok(c)
                    });
                    commands.push(done.map_err(|why| format!("step {}: {why}", i + 1))?);
                }
                let parts = self.dated.keys();
                let day = |id: &EntityId| {
                    let part = scratch.scene().get(*id)?;
                    Some((part.name.as_str(), part.lifespan.start?))
                };
                detail = days(parts.map(day));
            }
            Work::Sequence {
                group,
                lag,
                order: by,
                ..
            } => {
                let plan = sequenced(scene, *group, *lag, *by).map_err(|e| e.to_string())?;
                if plan.commands.is_empty() {
                    return Err("those groups already install in that order".into());
                }
                for command in &plan.commands {
                    scratch.dispatch(command).map_err(|e| e.to_string())?;
                }
                order = crate::tools::stages(scratch.scene(), &plan.groups);
                let scene = scratch.scene();
                let day = |id: &GroupId| {
                    let first = scene.members(*id).filter_map(|e| e.lifespan.start).min()?;
                    Some((scene.group(*id)?.name.as_str(), first))
                };
                detail = days(plan.groups.iter().map(day));
                commands = plan.commands;
            }
        }
        let result = scratch.scene();
        let after: Vec<_> = result
            .entities()
            .iter()
            .filter(|e| scene.get(e.id).is_none_or(|old| old.pose() != e.pose()))
            .map(|e| (e.id, e.pose()))
            .collect();
        let before: Vec<_> = scene
            .entities()
            .iter()
            .filter(|e| result.get(e.id).is_none_or(|new| new.pose() != e.pose()))
            .map(Entity::pose)
            .collect();
        let effects = Effects::between(scene, result);
        if order.is_empty() && after.is_empty() && before.is_empty() && effects.rescheduled == 0 {
            return Err("that changes nothing".into());
        }
        Ok(Design {
            work,
            commands,
            after,
            before,
            effects,
            order,
            detail,
        })
    }

    /// `ids` once each, if the agent may change them all and they are as it saw them.
    fn changeable(&self, scene: &Scene, ids: &[EntityId]) -> Result<Vec<EntityId>, String> {
        let unique: BTreeSet<_> = ids.iter().copied().collect();
        if unique.is_empty() {
            return Err("name at least one element".into());
        }
        for id in &unique {
            let part = scene.get(*id).ok_or_else(|| no_element(*id))?;
            let name = &part.name;
            match self.sent.get(id) {
                Some(seen) if *seen == part.pose() => {}
                Some(_) => return Err(format!("{name:?} has changed since")),
                None if part.route.is_some() => {
                    return Err(format!(
                        "{name:?} is a pipe or tray, and those can't be changed here. Leave it: \
                         Basil shows the person each end that no longer meets, to repair"
                    ));
                }
                None => return Err(format!("{name:?} may not be changed")),
            }
        }
        Ok(unique.into_iter().collect())
    }

    /// The command for `step`, after the steps already applied to `draft`.
    fn command(&self, scene: &Scene, draft: &Scene, step: &Step) -> Result<Command, String> {
        let near = |v: Vec3| {
            if v.is_finite() && v.length() <= MAX_REACH {
                return Ok(());
            }
            Err(format!("that is more than {MAX_REACH} m away"))
        };
        let fits = |size: Vec3| {
            if size.min_element() > 0.0 && near(size).is_ok() {
                return Ok(());
            }
            Err(format!("a size is more than 0 and at most {MAX_REACH} m"))
        };
        let angle = |degrees: f64| {
            let known = degrees.is_finite().then_some(degrees);
            known.ok_or_else(|| "a turn is a number of degrees".to_owned())
        };
        let gone = || "an earlier step removed it".to_owned();
        Ok(match step {
            Step::Move { entities, delta } => {
                near(*delta)?;
                Command::MoveEntities {
                    ids: self.changeable(scene, entities)?,
                    delta: *delta,
                }
            }
            Step::Turn { entities, degrees } => {
                let ids = self.changeable(scene, entities)?;
                let parts = ids.iter().filter_map(|id| draft.get(*id));
                Command::RotateEntities {
                    pivot: bounds(parts).ok_or_else(gone)?.center(),
                    ids,
                    axis: Vec3::Z,
                    angle: angle(*degrees)?.to_radians(),
                }
            }
            Step::Resize { entity, size } => {
                fits(*size)?;
                self.changeable(scene, &[*entity])?;
                let part = draft.get(*entity).ok_or_else(gone)?;
                if !part.is_resizable() {
                    return Err(format!("{:?} has a shape that can't be resized", part.name));
                }
                Command::SetPose {
                    id: *entity,
                    pose: resized(part, *size),
                }
            }
            Step::Add {
                asset,
                at,
                turn,
                size,
            } => {
                near(*at)?;
                size.map_or(Ok(()), fits)?;
                let asset = catalog::asset_by_id(asset)
                    .ok_or_else(|| format!("there is no asset {asset:?} in the catalog"))?;
                let turn = angle(turn.unwrap_or(0.0))?;
                let pose = standing(asset, self.frame + *at, turn, *size);
                let part = new_element(draft, asset, pose, self.group, self.today);
                Command::UpsertEntities {
                    entities: vec![part.ok_or("the project has no room for another element")?],
                }
            }
            Step::Remove { entities } => Command::RemoveEntities {
                ids: self.changeable(scene, entities)?,
            },
            Step::Schedule { entities, installs } => {
                let day = parse_date(installs)
                    .ok_or_else(|| format!("installs is a day as YYYY-MM-DD, not {installs:?}"))?;
                if entities.is_empty() {
                    return Err("name at least one element".into());
                }
                let mut parts = Vec::new();
                for id in entities.iter().collect::<BTreeSet<_>>() {
                    let was = scene.get(*id).ok_or_else(|| no_element(*id))?;
                    if self.dated.get(id) != Some(&was.lifespan) {
                        return Err(format!("the dates of {:?} may not be changed", was.name));
                    }
                    let mut part = draft.get(*id).ok_or_else(gone)?.clone();
                    let Lifespan { start, end } = part.lifespan;
                    let by = start.map_or(0, |start| day.0.saturating_sub(start.0));
                    part.lifespan = Lifespan {
                        start: Some(day),
                        end: end.map(|end| Timestamp(end.0.saturating_add(by))),
                    };
                    parts.push(part);
                }
                Command::UpsertEntities { entities: parts }
            }
        })
    }
}

fn no_element(id: EntityId) -> String {
    format!("there is no element with id {}. find lists them", id.0)
}

/// An error if links pushed what `step` rescheduled past the day it asked for.
fn on_time(scene: &Scene, step: &Step) -> Result<(), String> {
    let Step::Schedule { entities, installs } = step else {
        return Ok(());
    };
    let mut parts = entities.iter().filter_map(|id| scene.get(*id));
    let late = parts.find(|e| e.lifespan.start != parse_date(installs));
    late.map_or(Ok(()), |e| {
        let earliest = e.lifespan.start.map(date).unwrap_or_default();
        Err(format!(
            "{:?} installs after something else, so {earliest} is the earliest it can. Schedule \
             what comes before it first",
            e.name
        ))
    })
}

/// The first few names with their days: `"Ground 2027-03-01 · Upper 2027-03-03"`.
fn days<'a>(rows: impl Iterator<Item = Option<(&'a str, Timestamp)>>) -> String {
    const LISTED: usize = 6;
    let rows: Vec<_> = rows.flatten().collect();
    let listed = rows.iter().take(LISTED);
    let mut text: Vec<_> = listed
        .map(|(name, t)| format!("{name} {}", date(*t)))
        .collect();
    if rows.len() > LISTED {
        text.push(format!("{} more", rows.len() - LISTED));
    }
    text.join(" · ")
}

/// `asset` with the center of its underside at `at`, turned `degrees` about the vertical.
fn standing(asset: &Asset, at: Vec3, degrees: f64, size: Option<Vec3>) -> Pose {
    let pose = Pose {
        origin: at,
        rotation: DQuat::from_rotation_z(degrees.to_radians()) * asset.rotation(),
        size: size.unwrap_or_else(|| asset.size()),
    };
    let placed = asset.entity(EntityId(0), "", pose).world_bounds();
    let lift = at.z - placed.min.z;
    Pose {
        origin: at + Vec3::Z * lift,
        ..pose
    }
}

fn bounds<'a>(parts: impl Iterator<Item = &'a Entity>) -> Option<Aabb> {
    parts.map(Entity::world_bounds).reduce(|a, b| a.union(&b))
}

/// Millimetres are plenty, and shorter to read.
fn rounded(v: Vec3) -> Vec3 {
    (v * 1e3).round() / 1e3
}

pub(crate) fn part(scene: &Scene, e: &Entity, frame: Vec3, change: bool) -> Part {
    let underside = Vec3::new(e.origin.x, e.origin.y, e.world_bounds().min.z);
    let ahead = e.rotation * Vec3::X;
    Part {
        entity: e.id,
        name: e.name.clone(),
        kind: Kind::of(e).label(),
        group: scene.group_of(e).map(|g| g.name.clone()),
        at: rounded(underside - frame),
        size: rounded(e.size()),
        turn: (ahead.y.atan2(ahead.x).to_degrees() * 10.0).round() / 10.0,
        start: e.lifespan.start,
        end: e.lifespan.end,
        change,
    }
}

// ---------------------------------------------------------------------------------- session

/// The conversation with the connected agent.
#[derive(Default)]
pub(super) struct Board {
    round: Option<Round>,
    earlier: Vec<Earlier>,
    /// The scene changed since the options were worked out.
    stale: bool,
    /// The person lets an agent's tools change the project without asking.
    edits: bool,
    /// The last thing an agent did through its tools.
    latest: Option<Latest>,
    /// Its changes in the project that it hasn't taken back, oldest first.
    own: Vec<u32>,
}

impl Board {
    pub(super) fn outdate(&mut self) {
        self.stale = self.round.is_some();
    }

    /// Finish the round, remembering what was on screen.
    fn close(&mut self, kept: bool) {
        self.stale = false;
        let Some(round) = self.round.take() else {
            return;
        };
        if round.proposed {
            let latest = self.latest.as_mut().filter(|l| l.id == round.id);
            if let Some(latest) = latest.filter(|l| l.outcome == Outcome::Waiting) {
                latest.outcome = if kept {
                    Outcome::Kept
                } else {
                    Outcome::Discarded
                };
            }
            return;
        }
        if round.options.is_none() {
            return; // Cancelled before anything came back.
        }
        self.earlier.push(Earlier {
            round: round.id,
            option: round.shown_design().and_then(|d| match &d.work {
                Work::Steps(suggestion) => Some(suggestion.clone()),
                Work::Sequence { .. } => None,
            }),
            words: round.words,
            kept,
        });
        if self.earlier.len() > MAX_EARLIER {
            self.earlier.remove(0);
        }
    }
}

impl Board {
    /// The option kept from `round` was undone, or redone.
    pub(super) fn set_kept(&mut self, round: Option<u32>, kept: bool) {
        for e in &mut self.earlier {
            if Some(e.round) == round {
                e.kept = kept;
            }
        }
        if let Some(latest) = self.latest.as_mut().filter(|l| Some(l.id) == round) {
            latest.outcome = if kept { Outcome::Kept } else { Outcome::Undone };
            // Redone by the person after the agent took it back, it is the agent's last again.
            if kept && !self.own.contains(&latest.id) {
                self.own.push(latest.id);
            }
        }
    }
}

impl Session {
    /// The parts a request would send, those that may change first, then the nearest. The agent
    /// sees parts of any date, so it can plan around them, but changes only what stands today.
    fn design_parts(&self) -> Vec<(&Entity, bool)> {
        let scene = self.engine.scene();
        let picked = |e: &Entity| match self.selected_group() {
            Some(g) => e.group.is_some_and(|of| scene.is_within(of, g)),
            None => self.selected.is_empty() || self.selected.contains(&e.id),
        };
        let mut parts: Vec<_> = scene
            .entities()
            .iter()
            .filter(|e| !self.engine.is_hidden(e.id))
            // A run's path has its own review, so an option never changes one.
            .map(|e| {
                let standing = e.lifespan.contains(self.engine.time());
                (e, standing && picked(e) && e.route.is_none())
            })
            .collect();
        if parts.len() > MAX_PARTS
            && let Some(focus) = bounds(parts.iter().filter(|p| p.1).map(|p| p.0))
        {
            let gap = |e: &Entity| {
                let b = e.world_bounds();
                (b.min - focus.max)
                    .max(focus.min - b.max)
                    .max(Vec3::ZERO)
                    .length()
            };
            parts.sort_by_cached_key(|(e, change)| (!change, (gap(e) * 1e3) as u64));
            parts.truncate(MAX_PARTS);
        }
        parts
    }

    /// How many parts asking now would let the agent change, and how many it would see.
    pub fn design_scope(&self) -> (usize, usize) {
        let parts = self.design_parts();
        (parts.iter().filter(|p| p.1).count(), parts.len())
    }

    /// The person asked for options in words. Replaces a round still open.
    pub fn request_designs(&mut self, words: &str) -> Option<DesignRequest> {
        let words: String = words.trim().chars().take(MAX_WORDS).collect();
        if words.is_empty() || !self.agent_connected() || self.building() || self.is_editing() {
            return None;
        }
        let id = self.next_ticket()?;
        let scene = self.engine.scene();
        let parts = self.design_parts();
        let change = || parts.iter().filter(|p| p.1).map(|p| p.0);
        // A survey origin can be thousands of kilometres off. Send coordinates near zero.
        let frame = (bounds(change())?.center() / 1e3).round() * 1e3;
        let sent: BTreeSet<_> = parts.iter().map(|p| p.0.id).collect();
        let group = change().next().and_then(|e| e.group);
        let round = Round {
            id,
            words: words.clone(),
            frame,
            sent: change().map(|e| (e.id, e.pose())).collect(),
            dated: BTreeMap::new(),
            group: group.filter(|_| change().all(|e| e.group == group)),
            today: self.engine.time(),
            options: None,
            shown: None,
            proposed: false,
        };
        let connections = parts
            .iter()
            .filter_map(|(e, _)| {
                let r = e.route.as_deref()?;
                let ends = [r.start.attach, r.end.attach].into_iter().flatten();
                Some(Connection {
                    run: e.id,
                    parts: ends
                        .map(|a| a.entity)
                        .filter(|id| sent.contains(id))
                        .collect(),
                })
            })
            .collect();
        let parts = parts
            .iter()
            .map(|(e, change)| part(scene, e, frame, *change))
            .collect();
        self.board.close(false);
        self.board.round = Some(round);
        self.designs_changed();
        Some(DesignRequest {
            id,
            words,
            today: self.engine.time(),
            parts,
            connections,
            catalog: CATALOG
                .iter()
                .map(|a| Offer {
                    asset: a.id,
                    name: a.name,
                    size: a.size(),
                })
                .collect(),
            earlier: self.board.earlier.clone(),
        })
    }

    /// Show the usable options of a reply, starting with the first. False if there are none,
    /// which ends the round, or if nobody is waiting for this one.
    pub fn receive_designs(&mut self, ticket: u32, reply: Option<DesignReply>) -> bool {
        let scene = self.engine.scene();
        let Some(round) = self
            .board
            .round
            .as_mut()
            .filter(|r| r.id == ticket && r.options.is_none())
        else {
            return false;
        };
        let options: Vec<_> = reply
            .filter(|r| r.id == ticket && r.options.len() <= MAX_OPTIONS)
            .into_iter()
            .flat_map(|r| r.options)
            .filter_map(|raw| {
                let suggestion: Suggestion = serde_json::from_value(raw).ok()?;
                let title = suggestion.title.trim();
                let usable = !title.is_empty()
                    && title.chars().count() <= MAX_TITLE
                    && (1..=MAX_STEPS).contains(&suggestion.steps.len());
                let work = usable.then_some(Work::Steps(suggestion))?;
                round.prepare(scene, work).ok()
            })
            .collect();
        let usable = !options.is_empty();
        if usable {
            round.options = Some(options);
            round.shown = Some(0);
            self.board.stale = false;
        } else {
            self.board.round = None;
        }
        self.designs_changed();
        usable
    }

    /// The open round, if the person has asked for something.
    pub fn designs(&self) -> Option<&Round> {
        self.board.round.as_ref()
    }

    /// Work the options out again after an edit. One whose own parts changed is dropped.
    pub(super) fn settle_designs(&mut self) {
        if !self.board.stale || self.is_editing() {
            return;
        }
        self.board.stale = false;
        let scene = self.engine.scene();
        let Some(round) = &mut self.board.round else {
            return;
        };
        let Some(old) = round.options.take() else {
            return;
        };
        let mut shown = None;
        let mut options = Vec::new();
        for (i, design) in old.into_iter().enumerate() {
            if let Ok(design) = round.prepare(scene, design.work) {
                if round.shown == Some(i) {
                    shown = Some(options.len());
                }
                options.push(design);
            }
        }
        if round.proposed
            && options.is_empty()
            && let Some(latest) = &mut self.board.latest
        {
            latest.outcome = Outcome::Outdated;
        }
        round.options = Some(options);
        round.shown = shown;
        self.designs_changed();
    }

    fn designs_changed(&mut self) {
        self.outbox.changes.tool = true;
        self.request_redraw();
    }

    pub(super) fn show_option(&mut self, index: Option<usize>) -> Result<(), EngineError> {
        self.settle_designs();
        let Some(round) = &mut self.board.round else {
            return Err(crate::routes::invalid("Ask for options first"));
        };
        if index.is_some_and(|i| round.options.as_ref().is_none_or(|o| i >= o.len())) {
            return Err(crate::routes::invalid("No such option"));
        }
        round.shown = index;
        self.designs_changed();
        Ok(())
    }

    /// Step through the options and the layout as it is now, round and round.
    pub(super) fn step_option(&mut self, forward: bool) -> Result<(), EngineError> {
        self.settle_designs();
        let Some((shown, n)) = self
            .designs()
            .and_then(|r| Some((r.shown, r.options()?.len())))
        else {
            return Ok(());
        };
        // Slot 0 is the layout as it is now.
        let slot = shown.map_or(0, |i| i + 1);
        let next = (slot + if forward { 1 } else { n }) % (n + 1);
        self.show_option(next.checked_sub(1))
    }

    /// Apply the option on screen as one undo step, and select what it changed.
    pub(super) fn keep_option(&mut self) -> Result<(), EngineError> {
        self.settle_designs();
        let Some(design) = self.designs().and_then(Round::shown_design).cloned() else {
            return Ok(());
        };
        if self.building() || self.is_editing() {
            return Err(crate::routes::invalid("Finish what you're drawing first"));
        }
        let round = self.designs().map(|r| (r.id, r.proposed));
        if let Some((id, true)) = round {
            self.record_for_agent(id, &design)
                .map_err(|why| crate::routes::invalid(&why))?;
        } else {
            self.edit(design.title(), &design.commands)?;
            if let Some(change) = self.history.undo.last_mut() {
                change.design = round.map(|(id, _)| id);
            }
        }
        self.board.close(true);
        if design.after.is_empty() && !design.detail.is_empty() {
            // New dates leave nothing to go on moving.
            self.designs_changed();
            return Ok(());
        }
        let ids: Vec<_> = design.after.iter().map(|(id, _)| *id).collect();
        self.select_many(&ids, SelectMode::Replace);
        self.set_tool(Tool::Move);
        self.designs_changed();
        Ok(())
    }

    /// Put the options away, or stop waiting for them. The project stays as it is.
    pub fn discard_options(&mut self) {
        if self.board.round.is_some() {
            self.board.close(false);
            self.designs_changed();
        }
    }

    /// The option on screen: ghosts where parts would be, and a faint outline where they are.
    pub(super) fn sketch_designs(&self, s: &mut Sketch<'_>) {
        let palette = &self.view.palette;
        if let Some(design) = self.designs().and_then(Round::shown_design) {
            for pose in &design.before {
                crate::box_outline(s, pose, palette.ink, 0.0, 0.35);
            }
            for (_, pose) in &design.after {
                crate::preview_box(s, pose, palette.annotation);
            }
        }
    }
}
