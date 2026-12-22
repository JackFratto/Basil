#![cfg(not(target_arch = "wasm32"))]
#![expect(clippy::unwrap_used, reason = "a failed observation fails the test")]

use basil_core::{Command, EntityId, Vec3};
use basil_session::{Session, agent::MoveReply, project::save};

fn cafe() -> Session {
    let mut s = Session::new();
    let p = basil_sample::cafe_project(Vec3::ZERO);
    s.dispatch(&Command::UpsertGroups { groups: p.groups })
        .unwrap();
    s.dispatch(&Command::UpsertEntities {
        entities: p.entities,
    })
    .unwrap();
    s
}

#[test]
fn movement_requires_current_selection_ticket_and_manual_confirmation() {
    let mut s = cafe();
    let before = save(&s).unwrap();
    let sink = EntityId(8);
    s.select(Some(sink));
    assert!(s.request_agent_move().is_none());
    s.set_agent_connected(true);
    let first = s.request_agent_move().unwrap().id;
    let reply = |id| Some(MoveReply { id, delta: Vec3::X });
    s.set_agent_connected(false);
    s.set_agent_connected(true);
    let ticket = s.request_agent_move().unwrap().id;
    assert!(!s.receive_agent_move(first, reply(first)));
    assert!(s.receive_agent_move(ticket, reply(ticket)));
    assert!(!s.receive_agent_move(ticket, reply(ticket)));
    assert!(s.confirm_agent_move(first).is_err());
    assert_eq!(save(&s).unwrap(), before);
    assert!(!s.can_undo());
    s.select(None);
    s.select(Some(sink));
    assert!(s.confirm_agent_move(ticket).is_err());
    let ticket = s.request_agent_move().unwrap().id;
    assert!(s.receive_agent_move(ticket, reply(ticket)));
    s.confirm_agent_move(ticket).unwrap();
    assert!(s.confirm_agent_move(ticket).is_err());
    assert_eq!(s.broken_connections().len(), 1);
    assert!(s.undo().unwrap());
    assert_eq!(save(&s).unwrap(), before);
    assert!(!s.can_undo());
}

use basil_core::RouteSide;
use basil_session::{
    Action,
    agent::{Proposal, RepairReply},
};

fn move_counter(s: &mut Session) {
    s.edit(
        "Counter",
        &[Command::MoveEntities {
            ids: vec![EntityId(7), EntityId(8), EntityId(9)],
            delta: Vec3::X,
        }],
    )
    .unwrap();
}

fn suggestion(id: u32) -> RepairReply {
    RepairReply {
        id,
        bends: vec![Vec3::ZERO, Vec3::X],
    }
}

#[test]
fn repairs_are_scoped_to_connection_and_change_no_history() {
    let mut s = cafe();
    move_counter(&mut s);
    assert_eq!(s.broken_connections().len(), 2);
    let moved = save(&s).unwrap();
    assert!(s.repair_requests().is_empty());
    s.set_agent_connected(true);
    let old = s.repair_requests();
    assert_eq!(old.len(), 2);
    s.set_agent_connected(false);
    s.set_agent_connected(true);
    let requests = s.repair_requests();
    assert_eq!(requests.len(), 2);
    assert!(s.repair_requests().is_empty());
    assert!(!s.receive_repair(old[0].id, Some(suggestion(old[0].id))));
    let id = requests[0].id;
    assert!(s.receive_repair(id, Some(suggestion(id))));
    assert!(!s.receive_repair(id, None));
    let Some((_, Proposal::Ready(path))) = s.proposal(&s.broken_connections()[0]) else {
        panic!("missing preview")
    };
    assert_eq!(path.end.point, requests[0].target);
    assert_eq!(path.bends, [Vec3::ZERO, Vec3::X]);
    assert_eq!(path.end.attach.unwrap().entity, EntityId(8));
    assert!(!s.receive_repair(requests[1].id, None));
    assert!(matches!(
        s.proposal(&s.broken_connections()[1]),
        Some((_, Proposal::Unavailable))
    ));
    assert!(s.repair_requests().is_empty());
    assert_eq!(save(&s).unwrap(), moved);
    assert!(s.undo().unwrap());
    assert!(!s.can_undo());
    assert!(s.broken_connections().is_empty());
}

#[test]
fn manual_repair_then_undo_never_revives_a_ticket() {
    let mut s = cafe();
    s.set_agent_connected(true);
    move_counter(&mut s);
    let jobs = s.repair_requests();
    let (waste, tray) = (jobs[0].id, jobs[1].id);
    assert!(s.receive_repair(tray, Some(suggestion(tray))));
    s.perform(&Action::PreviewRouteRepair {
        run: EntityId(5),
        side: RouteSide::End,
    })
    .unwrap();
    s.perform(&Action::ReconnectRoute).unwrap();
    assert!(!s.receive_repair(waste, Some(suggestion(waste))));
    assert!(s.repair_requests().is_empty());
    assert_eq!(s.broken_connections().len(), 1);
    assert_eq!(s.proposal(&s.broken_connections()[0]).unwrap().0, tray);
    assert!(s.undo().unwrap());
    assert!(!s.receive_repair(waste, Some(suggestion(waste))));
    let fresh = s.repair_requests();
    assert_eq!(fresh.len(), 1);
    assert_ne!(fresh[0].id, waste);
    s.dispatch(&Command::RemoveEntities {
        ids: vec![EntityId(8)],
    })
    .unwrap();
    assert!(!s.receive_repair(fresh[0].id, Some(suggestion(fresh[0].id))));
    assert!(s.repair_requests().is_empty());
    assert_eq!(s.broken_connections()[0].gap, None);
}

#[test]
fn repair_rejects_invalid_bends_extra_actions_and_mismatched_replies() {
    assert!(serde_json::from_str::<RepairReply>(r#"{"id":1,"bends":[],"action":"undo"}"#).is_err());
    let mut s = cafe();
    move_counter(&mut s);
    let before = save(&s).unwrap();
    for bends in [
        vec![Vec3::NAN],
        vec![Vec3::ZERO; 2],
        vec![Vec3::Y; 65],
        vec![Vec3::Y * 0.6],
        vec![Vec3::X * 1e30],
        vec![Vec3::ZERO, Vec3::X * 1_100.],
    ] {
        s.set_agent_connected(true);
        let jobs = s.repair_requests();
        let id = jobs[0].id;
        assert!(!s.receive_repair(id, Some(RepairReply { id, bends })));
        assert!(!s.receive_repair(jobs[1].id, Some(suggestion(id))));
        assert!(s.repair_requests().is_empty());
        assert_eq!(save(&s).unwrap(), before);
        assert_eq!(s.undo_label(), Some("Counter"));
    }
}

fn review(s: &mut Session) -> u32 {
    s.set_agent_connected(true);
    let ticket = s.repair_requests()[0].id;
    assert!(s.receive_repair(ticket, Some(suggestion(ticket))));
    let action = serde_json::to_vec(&Action::ReviewRepair { ticket }).unwrap();
    s.perform(&serde_json::from_slice(&action).unwrap())
        .unwrap();
    ticket
}

#[test]
fn decline_keeps_the_move_and_a_single_undo_step() {
    let mut s = cafe();
    let before = save(&s).unwrap();
    move_counter(&mut s);
    let moved = save(&s).unwrap();
    let ticket = review(&mut s);
    assert_eq!(save(&s).unwrap(), moved);
    assert!(s.perform(&Action::ReconnectRoute).is_err());
    s.perform(&Action::DeclineRepair { ticket }).unwrap();
    assert!(s.perform(&Action::AcceptRepair { ticket }).is_err());
    assert!(s.repair_requests().is_empty());
    assert_eq!(save(&s).unwrap(), moved);
    assert_eq!(s.broken_connections().len(), 2);
    assert!(s.undo().unwrap());
    assert_eq!(save(&s).unwrap(), before);
}

#[test]
fn only_the_current_review_can_commit_and_undo_preserves_the_other_service() {
    let mut s = cafe();
    move_counter(&mut s);
    let moved = save(&s).unwrap();
    let tray = s.engine().scene().get(EntityId(6)).unwrap().clone();
    let ticket = review(&mut s);
    assert!(
        s.perform(&Action::AcceptRepair { ticket: ticket + 1 })
            .is_err()
    );
    s.perform(&Action::AcceptRepair { ticket }).unwrap();
    assert_eq!(s.broken_connections().len(), 1);
    assert_eq!(s.broken_connections()[0].run, tray.id);
    assert_eq!(s.engine().scene().get(tray.id), Some(&tray));
    assert!(s.undo().unwrap());
    assert_eq!(save(&s).unwrap(), moved);
    assert_eq!(s.broken_connections().len(), 2);
    assert!(s.perform(&Action::AcceptRepair { ticket }).is_err());
    assert_eq!(s.undo_label(), Some("Counter"));
}

#[test]
fn changing_a_bend_or_switching_collaborators_cancels_review_even_after_undo() {
    let mut s = cafe();
    move_counter(&mut s);
    let ticket = review(&mut s);
    let id = EntityId(5);
    let mut path = *s.engine().scene().get(id).unwrap().route.clone().unwrap();
    path.bends[0].x += 0.2;
    s.edit(
        "Manual bend",
        &[Command::SetRoute {
            id,
            route: Some(path),
        }],
    )
    .unwrap();
    let edited = save(&s).unwrap();
    assert!(s.route_tool().is_none());
    assert!(s.perform(&Action::AcceptRepair { ticket }).is_err());
    assert_eq!(save(&s).unwrap(), edited);
    s.undo().unwrap();
    assert!(s.perform(&Action::ReviewRepair { ticket }).is_err());
    let ticket = review(&mut s);
    s.perform(&Action::AdjustRepair { index: 0 }).unwrap();
    assert!(s.perform(&Action::AcceptRepair { ticket }).is_err());
    s.set_agent_connected(false);
    assert!(s.route_tool().is_none());
    assert!(s.perform(&Action::AcceptRepair { ticket }).is_err());
    assert_eq!(s.broken_connections().len(), 2);
}

#[test]
fn a_move_out_of_reach_is_rejected() {
    let mut s = cafe();
    s.set_agent_connected(true);
    s.select(Some(EntityId(8)));
    for (metres, usable) in [
        (1e30, false),
        (1_001., false),
        (f64::NAN, false),
        (999., true),
    ] {
        let id = s.request_agent_move().unwrap().id;
        let delta = Vec3::X * metres;
        assert_eq!(
            s.receive_agent_move(id, Some(MoveReply { id, delta })),
            usable
        );
        assert_eq!(s.agent_move().is_some(), usable);
    }
    assert!(!s.can_undo());
}

#[test]
fn a_failed_suggestion_can_be_requested_again_without_touching_the_other() {
    let mut s = cafe();
    move_counter(&mut s);
    let before = save(&s).unwrap();
    s.set_agent_connected(true);
    let jobs = s.repair_requests();
    let (waste, tray) = (jobs[0].id, jobs[1].id);
    let retry = |s: &mut Session, ticket| s.perform(&Action::RetryRepair { ticket });
    assert!(retry(&mut s, waste).is_err(), "still waiting");
    assert!(!s.receive_repair(waste, None));
    assert!(s.receive_repair(tray, Some(suggestion(tray))));
    assert!(retry(&mut s, tray).is_err(), "already has a suggestion");
    retry(&mut s, waste).unwrap();
    let fresh = s.repair_requests();
    assert_eq!(fresh.len(), 1);
    assert_eq!(fresh[0].run, jobs[0].run);
    assert_ne!(fresh[0].id, waste);
    assert!(!s.receive_repair(waste, Some(suggestion(waste))));
    assert!(s.receive_repair(fresh[0].id, Some(suggestion(fresh[0].id))));
    assert_eq!(s.proposal(&s.broken_connections()[1]).unwrap().0, tray);
    assert_eq!(save(&s).unwrap(), before);
}

use basil_session::{agent::OrderReply, routes::RouteTool};

/// Ask for a path on the selected run and receive `bends`.
fn ask_path(s: &mut Session, bends: Vec<Vec3>) -> (u32, bool) {
    let id = s.request_agent_path().unwrap().id;
    (
        id,
        s.receive_agent_path(id, Some(RepairReply { id, bends })),
    )
}

#[test]
fn an_asked_path_is_reviewed_and_keeps_both_ends() {
    let mut s = cafe();
    let run = EntityId(5);
    let before = save(&s).unwrap();
    let route = s.engine().scene().get(run).unwrap().route.clone().unwrap();
    s.select(Some(run));
    assert!(s.request_agent_path().is_none(), "not connected");
    s.set_agent_connected(true);
    let bends = vec![Vec3::X * 0.3, Vec3::X * 0.6];
    for unusable in [
        route.bends.clone(),
        vec![Vec3::NAN],
        vec![Vec3::Y * 0.6],
        vec![Vec3::X * 1_100.],
    ] {
        assert!(!ask_path(&mut s, unusable).1);
        assert!(s.route_tool().is_none() && s.agent_ask().is_none());
    }

    let (declined, usable) = ask_path(&mut s, bends.clone());
    assert!(usable);
    assert!(matches!(
        s.route_tool(),
        Some(RouteTool::Review { warning: None, .. })
    ));
    assert!(s.request_agent_path().is_none(), "one review at a time");
    s.perform(&Action::DeclineRepair { ticket: declined })
        .unwrap();
    assert!(
        s.perform(&Action::AcceptRepair { ticket: declined })
            .is_err()
    );
    assert_eq!(save(&s).unwrap(), before);
    assert!(!s.can_undo());

    s.select(Some(run));
    let (ticket, _) = ask_path(&mut s, bends.clone());
    assert!(
        s.perform(&Action::AcceptRepair { ticket: declined })
            .is_err()
    );
    s.perform(&Action::AcceptRepair { ticket }).unwrap();
    let edited = s.engine().scene().get(run).unwrap().route.clone().unwrap();
    assert_eq!(edited.bends, bends);
    assert_eq!((edited.start, edited.end), (route.start, route.end));
    assert_eq!(s.undo_label(), Some("Accept service path"));
    assert!(s.undo().unwrap());
    assert_eq!(save(&s).unwrap(), before);
}

#[test]
fn a_late_path_never_interrupts_other_work() {
    let mut s = cafe();
    s.set_agent_connected(true);
    let reply = |id| {
        Some(RepairReply {
            id,
            bends: vec![Vec3::X],
        })
    };
    s.select(Some(EntityId(5)));
    let id = s.request_agent_path().unwrap().id;
    s.select(Some(EntityId(6)));
    assert!(!s.receive_agent_path(id, reply(id)), "another selection");
    let id = s.request_agent_path().unwrap().id;
    s.perform(&Action::SketchRoute).unwrap();
    assert!(!s.receive_agent_path(id, reply(id)), "a sketch is open");
    assert_eq!(s.route_tool(), Some(&RouteTool::Start));
    s.perform(&Action::CancelRoute).unwrap();
    let id = s.request_agent_path().unwrap().id;
    s.set_agent_connected(false);
    assert!(!s.receive_agent_path(id, reply(id)), "disconnected");
    s.select(Some(EntityId(7)));
    s.set_agent_connected(true);
    assert!(s.request_agent_path().is_none(), "a counter has no path");
}

#[test]
fn an_asked_order_only_adds_links_to_offered_services() {
    let mut s = cafe();
    let (waste, tray, counter) = (EntityId(5), EntityId(6), EntityId(7));
    s.unlink(tray, counter).unwrap();
    let before = save(&s).unwrap();
    let steps = s.undo_label().map(str::to_owned);
    s.select(Some(EntityId(1)));
    s.set_agent_connected(true);
    assert!(
        s.request_agent_order().is_none(),
        "no service meets a floor"
    );
    s.select(Some(tray));
    assert!(s.request_agent_order().is_none(), "a run is a service");
    s.select(Some(counter));

    let request = s.request_agent_order().unwrap();
    let offered: Vec<_> = request
        .services
        .iter()
        .map(|x| (x.entity, x.linked))
        .collect();
    assert_eq!(offered, [(waste, true), (tray, false)]);
    let sent = serde_json::to_value(&request).unwrap();
    assert_eq!(sent["type"], "order");
    assert!(sent["services"][0].get("properties").is_none());
    s.dismiss_agent_ask();

    // Something it wasn't offered, only a link that exists, nothing, or another request's ID.
    for (after, echo) in [
        (vec![EntityId(3)], 0),
        (vec![waste], 0),
        (vec![], 0),
        (vec![tray], 1),
    ] {
        let id = s.request_agent_order().unwrap().id;
        let reply = OrderReply {
            id: id + echo,
            after,
        };
        assert!(!s.receive_agent_order(id, Some(reply)));
        assert!(s.confirm_agent_order(id).is_err());
    }
    assert!(serde_json::from_str::<OrderReply>(r#"{"id":1,"after":[],"start":0}"#).is_err());

    let id = s.request_agent_order().unwrap().id;
    let reply = OrderReply {
        id,
        after: vec![tray, waste, tray],
    };
    assert!(s.receive_agent_order(id, Some(reply)));
    assert_eq!(save(&s).unwrap(), before);
    assert_eq!(s.undo_label().map(str::to_owned), steps);
    assert!(s.confirm_agent_move(id).is_err());
    s.confirm_agent_order(id).unwrap();
    assert!(s.confirm_agent_order(id).is_err());
    let links = &s.engine().scene().get(counter).unwrap().predecessors;
    assert_eq!(
        links.iter().map(|p| p.id).collect::<Vec<_>>(),
        [waste, tray]
    );
    assert!(s.undo().unwrap());
    assert_eq!(save(&s).unwrap(), before);
}
