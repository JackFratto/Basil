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
