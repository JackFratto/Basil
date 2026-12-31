//! What an agent's tools do to the open project: propose, edit once allowed, and undo their own.

#![expect(clippy::unwrap_used, reason = "a panic is a failed test")]

use basil_core::schedule::DAY;
use basil_core::{
    Command, Entity, EntityId, Group, GroupId, Lifespan, Predecessor, Timestamp, Vec3,
};
use basil_session::phase::SequenceOrder;
use basil_session::{Action, Session, project, tools};
use serde_json::{Value, json};

const RUN: u32 = 5;
const COUNTER: [EntityId; 3] = [EntityId(7), EntityId(8), EntityId(9)];

fn cafe_at(offset: Vec3) -> Session {
    let p = basil_sample::cafe_project(offset);
    let mut s = Session::new();
    s.dispatch(&Command::SetGroups { groups: p.groups })
        .unwrap();
    s.dispatch(&Command::UpsertEntities {
        entities: p.entities,
    })
    .unwrap();
    s
}

fn cafe() -> Session {
    cafe_at(Vec3::ZERO)
}

/// Two storeys, the upper one listed first and everything on one day.
fn house() -> Session {
    let group = |id, name: &str, elevation| Group {
        id: GroupId(id),
        name: name.into(),
        parent: None,
        elevation: Some(elevation),
        predecessors: vec![],
        note: String::new(),
    };
    let wall = |id, group, z| Entity {
        group: Some(GroupId(group)),
        lifespan: Lifespan::from(Timestamp(0)),
        ..Entity::boxed(
            id,
            format!("w{id}"),
            Vec3::new(0.0, 0.0, z),
            Vec3::ONE,
            [0.5; 3],
        )
    };
    let mut s = Session::new();
    let groups = vec![group(1, "Upper", 3.0), group(2, "Ground", 0.0)];
    s.dispatch(&Command::SetGroups { groups }).unwrap();
    let entities = vec![wall(1, 1, 3.5), wall(2, 2, 0.5)];
    s.dispatch(&Command::UpsertEntities { entities }).unwrap();
    s
}

fn slide(x: f64) -> Value {
    json!({
        "title": "Move counter",
        "steps": [{"type": "move", "entities": COUNTER, "delta": [x, 0, 0]}],
    })
}

fn call(s: &mut Session, tool: &str, arguments: &Value) -> Value {
    tools::call(s, tool, arguments).unwrap()
}

fn refused(s: &mut Session, tool: &str, arguments: &Value, why: &str) {
    let before = project::save(s).unwrap();
    let said = tools::call(s, tool, arguments).unwrap_err();
    assert!(said.contains(why), "{tool} {arguments}: {said}");
    assert_eq!(project::save(s).unwrap(), before, "{tool} {arguments}");
}

/// What the agent's next answer says became of its last change.
fn outcome(s: &mut Session) -> Value {
    call(s, "outline", &json!({}))["yourLastChange"]["outcome"].take()
}

fn allowed(mut s: Session) -> Session {
    s.set_agent_edits(true);
    s
}

#[test]
fn a_proposal_changes_nothing_until_the_person_keeps_it() {
    let mut s = cafe();
    assert_eq!(outcome(&mut s), Value::Null);
    let before = s.engine().scene().clone();
    let said = call(&mut s, "change", &slide(1.0));
    // Basil works out what it breaks.
    let effects = said["effects"].as_str().unwrap();
    assert!(effects.contains("Changes 3 parts"), "{effects}");
    assert!(effects.contains("breaks 2 connections"), "{effects}");
    assert!(said["next"].as_str().unwrap().contains("Nothing has"));
    assert_eq!(
        said["yourLastChange"],
        json!({"title": "Move counter", "outcome": "waiting"})
    );
    assert_eq!(s.engine().scene(), &before);
    assert!(!s.can_undo());
    let round = s.designs().unwrap();
    assert!(round.is_proposal());
    assert_eq!(round.options().unwrap()[0].ghosts().len(), 3);
    assert_eq!(outcome(&mut s), "waiting");

    s.perform(&Action::KeepOption).unwrap();
    assert_eq!(s.undo_label(), Some("Agent: Move counter"));
    assert_eq!(outcome(&mut s), "kept");

    // The same as by hand.
    let mut by_hand = cafe();
    let delta = Vec3::X;
    let ids = COUNTER.to_vec();
    by_hand
        .edit("Move", &[Command::MoveEntities { ids, delta }])
        .unwrap();
    assert_eq!(s.engine().scene(), by_hand.engine().scene());

    s.undo().unwrap();
    assert_eq!(s.engine().scene(), &before);
    assert!(!s.can_undo());
    assert_eq!(outcome(&mut s), "undone");
    s.redo().unwrap();
    assert_eq!(outcome(&mut s), "kept");
}

#[test]
fn a_proposal_can_be_discarded_replaced_or_outdated() {
    let mut s = cafe();
    let before = s.engine().scene().clone();
    call(&mut s, "change", &slide(1.0));
    s.perform(&Action::DiscardOptions).unwrap();
    assert_eq!(outcome(&mut s), "discarded");
    assert!(s.designs().is_none());

    // A press meant for one proposal never keeps another that took its place.
    let look = Action::ShowOption { index: Some(0) };
    call(&mut s, "change", &slide(1.0));
    call(&mut s, "change", &slide(3.0));
    s.perform(&Action::KeepOption).unwrap();
    assert_eq!(s.engine().scene(), &before);
    s.perform(&look).unwrap();
    call(&mut s, "undo", &json!({}));
    call(&mut s, "change", &slide(2.0));
    s.perform(&Action::KeepOption).unwrap();
    assert_eq!(s.engine().scene(), &before);
    assert_eq!(outcome(&mut s), "waiting");
    s.perform(&look).unwrap();
    s.perform(&Action::KeepOption).unwrap();
    let sink = |scene: &basil_core::Scene| scene.get(COUNTER[1]).unwrap().origin.x;
    assert!((sink(s.engine().scene()) - sink(&before) - 2.0).abs() < 1e-9);
    s.undo().unwrap();

    // An edit elsewhere leaves it, one to its own parts doesn't.
    let nudge = |id| Command::MoveEntities {
        ids: vec![id],
        delta: Vec3::Y,
    };
    call(&mut s, "change", &slide(1.0));
    s.edit("Move", &[nudge(EntityId(2))]).unwrap();
    assert_eq!(outcome(&mut s), "waiting");
    s.edit("Move", &[nudge(COUNTER[1])]).unwrap();
    assert_eq!(outcome(&mut s), "outdated");
    s.perform(&Action::DiscardOptions).unwrap();
    assert_eq!(outcome(&mut s), "outdated");
}

#[test]
fn a_proposal_that_replaces_options_asked_for_in_words_is_looked_at_first() {
    let mut s = cafe();
    let last = s.engine().scene().entities().iter();
    let time = last.filter_map(|e| e.lifespan.start).max().unwrap();
    s.dispatch(&Command::SetTime { time }).unwrap();
    s.set_agent_connected(true);
    let before = s.engine().scene().clone();
    let id = s.request_designs("make room").unwrap().id;
    let reply = json!({"id": id, "options": [slide(1.0)]});
    let reply = serde_json::from_value(reply).unwrap();
    assert!(s.receive_designs(id, Some(reply)));
    call(&mut s, "change", &slide(3.0));
    s.perform(&Action::KeepOption).unwrap();
    assert_eq!(s.engine().scene(), &before);
}

#[test]
fn a_sequence_is_proposed_with_its_dates() {
    let mut s = house();
    let before = s.engine().scene().clone();
    let asked = json!({"daysBetween": 2});
    let said = call(&mut s, "sequence", &asked);
    let days = said["order"].as_array().unwrap().iter();
    let days: Vec<_> = days.map(|g| (&g["name"], &g["first"])).collect();
    assert_eq!(
        days,
        [
            (&json!("Ground"), &json!("1970-01-01")),
            (&json!("Upper"), &json!("1970-01-03"))
        ]
    );
    let effects = said["effects"].as_str().unwrap();
    assert!(effects.contains("Reschedules 1 part"), "{effects}");
    assert!(effects.contains("finishes 2 days later"), "{effects}");
    assert_eq!(s.engine().scene(), &before);
    let shown = &s.designs().unwrap().options().unwrap()[0];
    assert_eq!(shown.detail(), "Ground 1970-01-01 · Upper 1970-01-03");
    assert_eq!(shown.title(), "Sequence the project");

    // An answer to look at doesn't take the selection away.
    s.select(Some(EntityId(1)));
    s.perform(&Action::KeepOption).unwrap();
    assert_eq!(s.selection(), Some(EntityId(1)));
    let mut by_hand = house();
    by_hand
        .perform(&Action::Sequence {
            group: None,
            lag: 2 * DAY,
            order: SequenceOrder::Height,
        })
        .unwrap();
    assert_eq!(s.engine().scene(), by_hand.engine().scene());
    refused(&mut s, "sequence", &asked, "already install in that order");
    s.undo().unwrap();
    assert_eq!(s.engine().scene(), &before);
}

#[test]
fn edits_are_the_persons_to_allow_and_end_with_the_connection() {
    let mut s = cafe();
    assert!(!s.agent_edits());
    // No tool turns them on.
    for tool in ["change", "sequence", "undo", "find", "outline"] {
        let mut asked = if tool == "change" {
            slide(1.0)
        } else {
            json!({})
        };
        asked["direct"] = json!(true);
        refused(&mut s, tool, &asked, "unknown field");
    }
    s.set_agent_edits(true);
    let before = s.engine().scene().clone();
    let said = call(&mut s, "change", &slide(1.0));
    assert_eq!(said["yourLastChange"]["outcome"], "kept");
    assert!(s.designs().is_none());
    assert_ne!(s.engine().scene(), &before);
    assert_eq!(s.undo_label(), Some("Agent: Move counter"));
    s.undo().unwrap();
    assert_eq!(s.engine().scene(), &before);

    s.set_agent_connected(false);
    assert!(!s.agent_edits());
    s.set_agent_edits(true);
    let other = cafe();
    s.open(&other).unwrap();
    assert!(!s.agent_edits());
}

#[test]
fn undo_takes_back_only_the_agents_own_last_change() {
    let mut s = allowed(cafe());
    refused(&mut s, "undo", &json!({}), "no change of yours");
    let before = s.engine().scene().clone();
    call(&mut s, "change", &slide(1.0));
    let first = s.engine().scene().clone();
    call(&mut s, "change", &slide(0.5));
    let said = call(&mut s, "undo", &json!({}));
    assert_eq!(said["projectChanged"], true);
    assert_eq!(
        said["yourLastChange"],
        json!({"title": "Move counter", "outcome": "undone"})
    );
    assert_eq!(s.engine().scene(), &first);
    call(&mut s, "undo", &json!({}));
    assert_eq!(s.engine().scene(), &before);
    refused(&mut s, "undo", &json!({}), "no change of yours");

    // Brought back by the person, it is the agent's last once more.
    call(&mut s, "change", &slide(1.0));
    call(&mut s, "undo", &json!({}));
    s.redo().unwrap();
    call(&mut s, "undo", &json!({}));
    assert_eq!(s.engine().scene(), &before);

    // Something of the person's on top stays.
    call(&mut s, "change", &slide(1.0));
    let delta = Vec3::Y;
    let ids = vec![EntityId(2)];
    s.edit("Move", &[Command::MoveEntities { ids, delta }])
        .unwrap();
    refused(&mut s, "undo", &json!({}), "only the person can undo");
    // Once they undo that, the agent's is the last again. And one they undo is gone already.
    s.undo().unwrap();
    s.undo().unwrap();
    refused(&mut s, "undo", &json!({}), "person already took");
    s.redo().unwrap();
    call(&mut s, "undo", &json!({}));
    assert_eq!(s.engine().scene(), &before);

    // What the person did first is never the agent's to undo.
    let ids = vec![EntityId(2)];
    s.edit("Move", &[Command::MoveEntities { ids, delta }])
        .unwrap();
    refused(&mut s, "undo", &json!({}), "no change of yours");
}

#[test]
fn without_direct_edits_undo_only_withdraws_a_proposal() {
    let mut s = cafe();
    call(&mut s, "change", &slide(1.0));
    let said = call(&mut s, "undo", &json!({}));
    assert_eq!(said["projectChanged"], false);
    assert_eq!(said["yourLastChange"]["outcome"], "withdrawn");
    assert!(s.designs().is_none());

    call(&mut s, "change", &slide(1.0));
    s.perform(&Action::ShowOption { index: Some(0) }).unwrap();
    s.perform(&Action::KeepOption).unwrap();
    refused(&mut s, "undo", &json!({}), "ask them to press Undo");
}

#[test]
fn a_change_that_cant_be_made_says_which_step_and_why() {
    let mut s = allowed(cafe());
    let steps = |steps: Value| json!({"title": "Try", "steps": steps});
    let good = json!({"type": "move", "entities": [7], "delta": [1, 0, 0]});
    for (step, why) in [
        (
            json!({"type": "move", "entities": [99], "delta": [1, 0, 0]}),
            "step 2: there is no element with id 99",
        ),
        (
            json!({"type": "remove", "entities": [RUN]}),
            "is a pipe or tray",
        ),
        (
            json!({"type": "move", "entities": [], "delta": [1, 0, 0]}),
            "at least one",
        ),
        (
            json!({"type": "move", "entities": [7], "delta": [2000, 0, 0]}),
            "1000 m",
        ),
        (
            json!({"type": "resize", "entity": 7, "size": [0, 1, 1]}),
            "more than 0",
        ),
        (
            json!({"type": "add", "asset": "spaceship", "at": [0, 0, 0]}),
            "no asset",
        ),
        (json!({"type": "explode"}), "unknown variant"),
    ] {
        // The good step before it isn't left behind.
        refused(&mut s, "change", &steps(json!([good, step])), why);
    }
    let removed = json!([
        {"type": "remove", "entities": [7]},
        {"type": "turn", "entities": [7], "degrees": 90},
    ]);
    refused(&mut s, "change", &steps(removed), "step 2: an earlier step");
    let still = json!([{"type": "move", "entities": [7], "delta": [0, 0, 0]}]);
    refused(&mut s, "change", &steps(still), "changes nothing");
    refused(&mut s, "change", &steps(json!([])), "1 to 40 steps");
    let untitled = json!({"title": " ", "steps": [good]});
    refused(&mut s, "change", &untitled, "title is");
    refused(&mut s, "sequence", &json!({"group": 99}), "outline lists");
    assert!(!s.can_undo());
    assert_eq!(outcome(&mut s), Value::Null);
}

/// SCH-002: no link may close a loop.
#[test]
fn a_sequence_that_links_forbid_is_refused() {
    let mut s = allowed(house());
    let mut ground = s.engine().scene().get(EntityId(2)).unwrap().clone();
    ground.predecessors = vec![Predecessor {
        id: EntityId(1),
        lag: 0,
    }];
    let entities = vec![ground];
    s.dispatch(&Command::UpsertEntities { entities }).unwrap();
    refused(&mut s, "sequence", &json!({}), "another order");
}

#[test]
fn an_agent_reschedules_single_elements() {
    let mut s = cafe();
    let before = s.engine().scene().clone();
    let on = |id: u32, day: &str| {
        json!({"title": "Later run", "steps": [
            {"type": "schedule", "entities": [id], "installs": day},
        ]})
    };
    // A run has a date like anything else.
    let said = call(&mut s, "change", &on(RUN, "2027-04-01"));
    let effects = said["effects"].as_str().unwrap();
    assert!(effects.contains("Reschedules"), "{effects}");
    let shown = &s.designs().unwrap().options().unwrap()[0];
    assert_eq!(shown.detail(), "Waste run 2027-04-01");
    assert_eq!(s.engine().scene(), &before);
    s.select(Some(EntityId(2)));
    s.perform(&Action::KeepOption).unwrap();
    assert_eq!(s.selection(), Some(EntityId(2)));
    let found = call(&mut s, "find", &json!({"name": "waste run"}));
    assert_eq!(found["elements"][0]["installs"], "2027-04-01");
    s.undo().unwrap();
    assert_eq!(s.engine().scene(), &before);

    // It doesn't overwrite a date the person set since.
    call(&mut s, "change", &on(RUN, "2027-04-01"));
    let theirs = basil_core::EntityPatch {
        lifespan: Some(Lifespan::from(Timestamp(1_800_000_000))),
        ..Default::default()
    };
    s.update_entity(EntityId(RUN), theirs).unwrap();
    assert_eq!(outcome(&mut s), "outdated");

    refused(&mut s, "change", &on(RUN, "April 1"), "YYYY-MM-DD");
    refused(&mut s, "change", &on(99, "2027-04-01"), "no element");
}

#[test]
fn a_date_that_links_push_is_refused_with_the_earliest() {
    let mut s = house();
    let mut upper = s.engine().scene().get(EntityId(1)).unwrap().clone();
    upper.predecessors = vec![Predecessor {
        id: EntityId(2),
        lag: 2 * DAY,
    }];
    let entities = vec![upper];
    s.dispatch(&Command::UpsertEntities { entities }).unwrap();
    let step = |id: u32, day: &str| json!({"type": "schedule", "entities": [id], "installs": day});
    let asked = |steps: Value| json!({"title": "Earlier", "steps": steps});
    let early = asked(json!([step(1, "1970-01-02")]));
    refused(&mut s, "change", &early, "1970-01-03 is the earliest");
    // With what comes before it moved first, it fits.
    let both = asked(json!([step(2, "1969-12-31"), step(1, "1970-01-02")]));
    call(&mut s, "change", &both);
}

#[test]
fn an_added_element_stands_where_the_agent_says_at_survey_coordinates() {
    let survey = Vec3::new(4_500_000.0, 5_200_000.0, 30.0);
    let mut s = allowed(cafe_at(survey));
    let at = survey + Vec3::new(1.5, -1.0, 0.2);
    let asked = json!({
        "title": "Add a screen",
        "steps": [{"type": "add", "asset": "partition", "at": at, "turn": 90}],
    });
    let said = call(&mut s, "change", &asked);
    let id = said["added"][0].as_u64().unwrap();
    let found = call(&mut s, "find", &json!({"name": "Partition"}));
    let row = &found["elements"][0];
    assert_eq!(row["id"], id);
    // find gives places as change takes them.
    let there: Vec3 = serde_json::from_value(row["at"].clone()).unwrap();
    assert!(there.distance(at) < 2e-3, "{there} is not {at}");
    call(&mut s, "undo", &json!({}));
    assert_eq!(s.engine().scene(), cafe_at(survey).engine().scene());
}

#[test]
fn an_agent_waits_while_the_person_is_drawing() {
    let mut s = allowed(cafe());
    call(&mut s, "change", &slide(1.0));
    s.perform(&Action::Insert).unwrap();
    for (tool, asked) in [
        ("change", slide(1.0)),
        ("undo", json!({})),
        ("sequence", json!({})),
    ] {
        refused(&mut s, tool, &asked, "in the middle of");
    }
    // Reading is fine.
    call(&mut s, "outline", &json!({}));
    s.perform(&Action::ClearSelection).unwrap();
    call(&mut s, "undo", &json!({}));
}
