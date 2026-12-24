#![cfg(not(target_arch = "wasm32"))]
#![expect(clippy::unwrap_used, reason = "a failed observation fails the test")]
#![expect(clippy::needless_pass_by_value, reason = "tests pass json! literals")]

use basil_core::{Command, EntityId, Modifiers, PropertyValue, Timestamp, Vec3, props};
use basil_session::{
    Action, Session,
    design::{DesignReply, DesignRequest},
    project::{load, save},
};
use serde_json::{Value, json};

const FLOOR: EntityId = EntityId(1);
/// Everything in the café stands by now.
const TODAY: Timestamp = Timestamp(1_804_636_800);
const COUNTER: [EntityId; 3] = [EntityId(7), EntityId(8), EntityId(9)];

fn cafe_at(offset: Vec3) -> Session {
    let mut s = Session::new();
    let p = basil_sample::cafe_project(offset);
    s.dispatch(&Command::UpsertGroups { groups: p.groups })
        .unwrap();
    s.dispatch(&Command::UpsertEntities {
        entities: p.entities,
    })
    .unwrap();
    s.dispatch(&Command::SetTime { time: TODAY }).unwrap();
    s.set_agent_connected(true);
    s.select_many(&COUNTER, basil_session::SelectMode::Replace);
    s
}

fn cafe() -> Session {
    cafe_at(Vec3::ZERO)
}

fn ask(s: &mut Session) -> DesignRequest {
    s.request_designs("open up the entrance").unwrap()
}

fn option(title: &str, steps: Value) -> Value {
    json!({"title": title, "steps": steps})
}

fn slide(x: f64) -> Value {
    option(
        &format!("Slide {x}"),
        json!([{"type":"move","entities":[7,8,9],"delta":[x,0,0]}]),
    )
}

/// Ask, and answer with `options`.
fn offer(s: &mut Session, options: Value) -> bool {
    let id = ask(s).id;
    let reply: DesignReply = serde_json::from_value(json!({"id":id,"options":options})).unwrap();
    s.receive_designs(id, Some(reply))
}

fn titles(s: &Session) -> Vec<&str> {
    let options = s.designs().unwrap().options().unwrap();
    options.iter().map(|o| o.title()).collect()
}

fn facts(s: &Session) -> String {
    let round = s.designs().unwrap();
    let shown = &round.options().unwrap()[round.shown().unwrap()];
    shown.effects().describe()
}

#[test]
fn a_request_shares_the_parts_around_the_selection() {
    let mut s = cafe();
    assert!(s.request_designs("  ").is_none());
    assert_eq!(s.design_scope(), (3, 9));
    let r = serde_json::to_value(ask(&mut s)).unwrap();
    assert_eq!(
        (&r["type"], &r["words"]),
        (&json!("design"), &json!("open up the entrance"))
    );
    let parts = r["parts"].as_array().unwrap();
    let counter = parts.iter().find(|p| p["entity"] == 7).unwrap();
    assert_eq!(counter["name"], "Service counter");
    assert_eq!(counter["group"], "Counter assembly");
    assert_eq!(counter["at"], json!([-0.4, -0.2, 0.2]));
    assert_eq!(counter["size"], json!([2.8, 0.8, 0.9]));
    let change: Vec<_> = parts.iter().filter(|p| p["change"] == true).collect();
    assert_eq!(change.len(), 3);
    assert_eq!(r["connections"][0], json!({"run":5,"parts":[3,8]}));
    assert!(r["catalog"].as_array().unwrap().len() > 10);

    // Nothing selected: anything but a pipe or tray may change. Hidden parts aren't shared.
    s.select(None);
    assert_eq!(s.design_scope(), (7, 9));
    s.set_hidden(&[FLOOR], true).unwrap();
    assert_eq!(s.design_scope(), (6, 8));
    // On the first day only the floor stands. The rest is shared, to plan around.
    s.set_hidden(&[FLOOR], false).unwrap();
    let first = s.engine().scene().get(FLOOR).unwrap().lifespan.start;
    s.dispatch(&Command::SetTime {
        time: first.unwrap(),
    })
    .unwrap();
    assert_eq!(s.design_scope(), (1, 9));
    s.select_many(&COUNTER, basil_session::SelectMode::Replace);
    assert_eq!(s.design_scope(), (0, 9));
    assert!(s.request_designs("move it").is_none());
    s.set_agent_connected(false);
    assert!(s.request_designs("anything").is_none());
}

#[test]
fn flipping_and_discarding_change_nothing() {
    let mut s = cafe();
    let before = save(&s).unwrap();
    assert!(offer(&mut s, json!([slide(1.0), slide(-0.5), slide(0.5)])));
    assert_eq!(titles(&s), ["Slide 1", "Slide -0.5", "Slide 0.5"]);
    let shown = |s: &Session| s.designs().unwrap().shown();
    let key = |s: &mut Session, code: &str| {
        let action = s.key_action(code, Modifiers::default(), false).unwrap();
        s.perform(&action).unwrap();
    };
    // The option is drawn, and gone again for the layout as it is now.
    let drawn = |s: &mut Session| s.frame().sketch.len();
    let with_ghosts = drawn(&mut s);
    s.perform(&Action::ShowOption { index: None }).unwrap();
    assert!(drawn(&mut s) < with_ghosts);
    s.perform(&Action::ShowOption { index: Some(0) }).unwrap();
    let mut seen = vec![shown(&s)];
    for _ in 0..4 {
        key(&mut s, "BracketRight");
        seen.push(shown(&s));
    }
    assert_eq!(seen, [Some(0), Some(1), Some(2), None, Some(0)]);
    key(&mut s, "BracketLeft");
    assert_eq!(shown(&s), None);
    // The layout as it is now has nothing to keep.
    key(&mut s, "KeyK");
    s.perform(&Action::ShowOption { index: Some(2) }).unwrap();
    assert!(s.perform(&Action::ShowOption { index: Some(3) }).is_err());
    // Looking elsewhere is fine.
    s.select(None);
    s.perform(&Action::FrameAll).unwrap();
    assert_eq!(shown(&s), Some(2));
    key(&mut s, "Escape");
    assert!(s.designs().is_none());
    assert_eq!(save(&s).unwrap(), before);
    assert!(!s.can_undo());
}

#[test]
fn keeping_is_one_undo_step_and_flags_the_services() {
    let mut s = cafe();
    let before = save(&s).unwrap();
    assert!(offer(&mut s, json!([slide(0.5), slide(1.0)])));
    s.perform(&Action::NextOption).unwrap();
    let ghosts = s.designs().unwrap().options().unwrap()[1].ghosts().to_vec();
    s.select(None);
    s.perform(&Action::KeepOption).unwrap();
    for (id, pose) in ghosts {
        assert_eq!(s.engine().scene().get(id).unwrap().pose(), pose);
    }
    assert_eq!(s.selected(), COUNTER);
    assert_eq!(s.undo_label(), Some("Slide 1"));
    assert!(s.designs().is_none());
    // The pipe and tray stay, so the agent is asked to repair both.
    assert_eq!(s.repair_requests().len(), 2);
    let after = save(&s).unwrap();
    assert!(s.undo().unwrap());
    assert_eq!(save(&s).unwrap(), before);
    assert!(!s.can_undo());
    assert!(s.redo().unwrap());
    assert_eq!(save(&s).unwrap(), after);
}

#[test]
fn every_kind_of_step_does_what_its_ghost_shows() {
    let mut s = cafe();
    let steps = json!([
        {"type":"turn","entities":[7,8,9],"degrees":90},
        {"type":"resize","entity":7,"size":[2.0,0.8,1.0]},
        {"type":"add","asset":"partition","at":[2.0,-1.5,0.2],"turn":90,"size":[1.5,0.12,1.2]},
        {"type":"add","asset":"partition","at":[-2.0,-1.5,0.2]},
        {"type":"remove","entities":[9]},
    ]);
    assert!(offer(&mut s, json!([option("All at once", steps)])));
    s.perform(&Action::KeepOption).unwrap();
    let scene = s.engine().scene();
    assert!(scene.get(EntityId(9)).is_none());
    let b = scene.get(EntityId(7)).unwrap().world_bounds();
    // Turned about the assembly's middle, and resized from its underside.
    assert!((b.max.y - b.min.y - 2.0).abs() < 1e-9 && (b.min.z - 0.2).abs() < 1e-9);
    assert!((b.center().x + 0.4).abs() < 1e-9 && (b.center().y + 0.2).abs() < 1e-9);
    let screens: Vec<_> = scene.entities().iter().filter(|e| e.id.0 > 9).collect();
    assert_eq!(screens.len(), 2);
    assert_ne!(screens[0].name, screens[1].name);
    assert_eq!(screens[0].group, scene.get(EntityId(7)).unwrap().group);
    let b = screens[0].world_bounds();
    assert!((b.min.z - 0.2).abs() < 1e-9 && (b.max.y - b.min.y - 1.5).abs() < 1e-9);
    assert!(screens[0].property(props::COST).is_some());
    let reopened = load(&save(&s).unwrap()).unwrap();
    assert_eq!(reopened.engine().scene(), scene);
}

#[test]
fn a_bad_option_is_dropped_and_the_good_ones_stay() {
    let step = |v: Value| option("Bad", json!([v]));
    let bad = [
        step(json!({"type":"move","entities":[1],"delta":[1,0,0]})),
        step(json!({"type":"move","entities":[5],"delta":[1,0,0]})),
        step(json!({"type":"move","entities":[70],"delta":[1,0,0]})),
        step(json!({"type":"move","entities":[],"delta":[1,0,0]})),
        step(json!({"type":"move","entities":[7],"delta":[2000,0,0]})),
        step(json!({"type":"move","entities":[7],"delta":[0,0,0]})),
        step(json!({"type":"move","entities":[7],"delta":[1,0,0],"lag":1})),
        step(json!({"type":"resize","entity":7,"size":[0,1,1]})),
        step(json!({"type":"add","asset":"espresso-machine","at":[0,0,0]})),
        step(json!({"type":"add","asset":"block","at":[5000,0,0]})),
        step(json!({"type":"link","from":5,"to":7})),
        option("", json!([{"type":"remove","entities":[9]}])),
        option(
            &"long ".repeat(9),
            json!([{"type":"remove","entities":[9]}]),
        ),
        option("Nothing", json!([])),
        json!({"title":"Extra","steps":[{"type":"remove","entities":[9]}],"accept":true}),
        json!("Slide it"),
    ];
    for bad in bad {
        let mut s = cafe();
        let before = save(&s).unwrap();
        assert!(offer(&mut s, json!([bad.clone(), slide(1.0)])), "{bad}");
        assert_eq!(titles(&s), ["Slide 1"], "{bad}");
        assert!(!offer(&mut s, json!([bad.clone()])), "{bad}");
        assert!(s.designs().is_none());
        assert_eq!(save(&s).unwrap(), before);
    }
    let mut s = cafe();
    assert!(!offer(
        &mut s,
        json!([slide(1.), slide(2.), slide(3.), slide(4.)])
    ));
}

#[test]
fn only_the_round_being_waited_for_is_answered() {
    let mut s = cafe();
    let reply = |id| serde_json::from_value(json!({"id":id,"options":[slide(1.0)]})).ok();
    let first = ask(&mut s).id;
    let second = ask(&mut s).id;
    assert!(!s.receive_designs(first, reply(first)));
    assert!(!s.receive_designs(second, reply(first)));
    let third = ask(&mut s).id;
    s.perform(&Action::DiscardOptions).unwrap();
    assert!(!s.receive_designs(third, reply(third)));
    let fourth = ask(&mut s).id;
    s.set_agent_connected(false);
    s.set_agent_connected(true);
    assert!(!s.receive_designs(fourth, reply(fourth)));
    let fifth = ask(&mut s).id;
    assert!(s.receive_designs(fifth, reply(fifth)));
    assert!(!s.receive_designs(fifth, reply(fifth)));
    // Another project has other parts.
    let other = load(&save(&s).unwrap()).unwrap();
    s.open(&other).unwrap();
    assert!(s.designs().is_none());
}

#[test]
fn working_while_the_agent_thinks_only_costs_the_options_it_touches() {
    let nudge = |s: &mut Session, id: EntityId| {
        s.edit(
            "Nudge",
            &[Command::MoveEntities {
                ids: vec![id],
                delta: Vec3::Y * -0.1,
            }],
        )
        .unwrap();
        s.take_outbox();
    };
    let sink = option(
        "Sink",
        json!([{"type":"move","entities":[8],"delta":[0.1,0,0]}]),
    );
    let outlet = option(
        "Outlet",
        json!([{"type":"move","entities":[9],"delta":[0.1,0,0]}]),
    );
    // Before the reply.
    let mut s = cafe();
    let id = ask(&mut s).id;
    nudge(&mut s, EntityId(4));
    nudge(&mut s, EntityId(8));
    let reply = serde_json::from_value(json!({"id":id,"options":[sink, outlet]})).ok();
    assert!(s.receive_designs(id, reply));
    assert_eq!(titles(&s), ["Outlet"]);

    // After it: the option on screen stays on screen.
    let mut s = cafe();
    assert!(offer(&mut s, json!([sink, outlet])));
    s.perform(&Action::NextOption).unwrap();
    nudge(&mut s, EntityId(4));
    assert_eq!(titles(&s), ["Sink", "Outlet"]);
    nudge(&mut s, EntityId(8));
    assert_eq!(titles(&s), ["Outlet"]);
    assert_eq!(s.designs().unwrap().shown(), Some(0));
    nudge(&mut s, EntityId(9));
    assert!(titles(&s).is_empty());
    s.perform(&Action::KeepOption).unwrap();
    assert_eq!(s.undo_label(), Some("Nudge"));
}

#[test]
fn consequences_are_counted_not_claimed() {
    let mut s = cafe();
    let price = |s: &Session, id: u32| match s
        .engine()
        .scene()
        .get(EntityId(id))
        .unwrap()
        .property(props::COST)
    {
        Some(PropertyValue::Money { amount, .. }) => *amount,
        other => panic!("no cost: {other:?}"),
    };
    assert_eq!(price(&s, 9), 80.0);
    let add = json!([{"type":"add","asset":"doorway","at":[2,-2,0.2]}]);
    let remove = json!([{"type":"remove","entities":[9]}]);
    assert!(offer(
        &mut s,
        json!([slide(1.0), option("Add", add), option("Remove", remove)])
    ));
    assert_eq!(
        facts(&s),
        "Changes 3 parts · breaks 2 connections · same cost · finishes the same day"
    );
    s.perform(&Action::NextOption).unwrap();
    let added = facts(&s);
    assert!(
        added.starts_with("Adds 1 part · $") && added.contains(" more · "),
        "{added}"
    );
    s.perform(&Action::NextOption).unwrap();
    assert_eq!(
        facts(&s),
        "Removes 1 part · breaks 1 connection · $80 less · finishes the same day"
    );
    // A plain block has no price, so the cost isn't "the same".
    let block = json!([{"type":"add","asset":"block","at":[2,-2,0.2]}]);
    assert!(offer(&mut s, json!([option("Block", block), slide(1.0)])));
    assert_eq!(
        facts(&s),
        "Adds 1 part · cost unknown for 1 part · finishes the same day"
    );
    // Sliding back mends what sliding away broke.
    s.perform(&Action::ShowOption { index: Some(1) }).unwrap();
    s.perform(&Action::KeepOption).unwrap();
    assert!(offer(&mut s, json!([slide(-1.0)])));
    assert_eq!(
        facts(&s),
        "Changes 3 parts · mends 2 connections · same cost · finishes the same day"
    );
}

#[test]
fn the_next_ask_remembers_what_was_on_screen() {
    let mut s = cafe();
    assert!(offer(&mut s, json!([slide(0.5), slide(1.0)])));
    s.perform(&Action::NextOption).unwrap();
    let r = serde_json::to_value(ask(&mut s)).unwrap();
    assert_eq!(
        r["earlier"],
        json!([{"words":"open up the entrance","kept":false,"option":{
            "title":"Slide 1","steps":[{"type":"move","entities":[7,8,9],"delta":[1.0,0.0,0.0]}]}}])
    );
    for _ in 0..5 {
        assert!(offer(&mut s, json!([slide(0.1)])));
        s.perform(&Action::KeepOption).unwrap();
    }
    let r = serde_json::to_value(ask(&mut s)).unwrap();
    assert_eq!(r["earlier"].as_array().unwrap().len(), 4);
    assert_eq!(r["earlier"][3]["kept"], true);
}

#[test]
fn an_undone_option_no_longer_counts_as_kept() {
    let mut s = cafe();
    let kept = |s: &mut Session| -> Vec<bool> {
        let r = ask(s);
        r.earlier.iter().map(|e| e.kept).collect()
    };
    for x in [0.5, 1.0] {
        assert!(offer(&mut s, json!([slide(x)])));
        s.perform(&Action::KeepOption).unwrap();
    }
    assert_eq!(kept(&mut s), [true, true]);
    s.perform(&Action::Undo).unwrap();
    assert_eq!(kept(&mut s), [true, false]);
    s.perform(&Action::Undo).unwrap();
    assert_eq!(kept(&mut s), [false, false]);
    s.perform(&Action::Redo).unwrap();
    assert_eq!(kept(&mut s), [true, false]);
    // An edit by hand leaves no way to redo the second, and it stays undone.
    let delta = Vec3::X;
    s.edit(
        "Nudge",
        &[Command::MoveEntities {
            ids: COUNTER.to_vec(),
            delta,
        }],
    )
    .unwrap();
    assert_eq!(kept(&mut s), [true, false]);
}

#[test]
fn a_surveyed_site_is_sent_near_zero_and_kept_in_place() {
    let offset = Vec3::new(500_000.0, 4_000_000.0, 0.0);
    let mut s = cafe_at(offset);
    let r = serde_json::to_value(ask(&mut s)).unwrap();
    let counter = r["parts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["entity"] == 7);
    assert_eq!(counter.unwrap()["at"], json!([-0.4, -0.2, 0.2]));
    let add = json!([{"type":"add","asset":"block","at":[1,-1.5,0.2],"size":[1,1,1]}]);
    assert!(offer(&mut s, json!([option("Add", add)])));
    s.perform(&Action::KeepOption).unwrap();
    let block = s.engine().scene().get(EntityId(10)).unwrap();
    assert!((block.origin - offset - Vec3::new(1.0, -1.5, 0.7)).length() < 1e-6);
}
