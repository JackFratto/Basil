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
