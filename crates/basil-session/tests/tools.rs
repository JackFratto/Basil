//! What an agent is told about a project, from a file or from the one that is open.

#![expect(clippy::unwrap_used, reason = "a panic is a failed test")]

use basil_core::{Command, EntityId, GroupId, Vec3};
use basil_session::{SelectMode, Session, project, tools};
use serde_json::{Value, json};

fn cafe() -> Session {
    let p = basil_sample::cafe_project(glam::DVec3::ZERO);
    let mut s = Session::new();
    s.dispatch(&Command::SetGroups { groups: p.groups })
        .unwrap();
    s.dispatch(&Command::UpsertEntities {
        entities: p.entities,
    })
    .unwrap();
    s
}

fn id_of(s: &Session, name: &str) -> EntityId {
    let mut all = s.engine().scene().entities().iter();
    all.find(|e| e.name == name).unwrap().id
}

fn find(s: &mut Session, asked: &Value) -> Value {
    tools::call(s, "find", asked).unwrap()
}

fn names(found: &Value) -> Vec<&str> {
    let rows = found["elements"].as_array().unwrap().iter();
    rows.map(|e| e["name"].as_str().unwrap()).collect()
}

#[test]
fn an_outline_says_which_connections_are_broken() {
    let mut s = cafe();
    let whole = tools::call(&mut s, "outline", &json!({})).unwrap();
    assert_eq!(whole["brokenConnections"], json!([]));
    let sink = s.engine().scene().get(id_of(&s, "Sink")).unwrap().pose();
    let moved = basil_core::Pose {
        origin: sink.origin + Vec3::X,
        ..sink
    };
    let id = id_of(&s, "Sink");
    s.dispatch(&Command::SetPose { id, pose: moved }).unwrap();
    let broken = tools::call(&mut s, "outline", &json!({})).unwrap();
    let row = &broken["brokenConnections"][0];
    assert_eq!(row["component"], json!({"id": id, "name": "Sink"}));
    assert!(
        (row["gapMeters"].as_f64().unwrap() - 1.0).abs() < 0.01,
        "{row}"
    );

    // A saved project says the same.
    let mut reopened = project::load(&project::save(&s).unwrap()).unwrap();
    assert_eq!(
        tools::call(&mut reopened, "outline", &json!({})).unwrap(),
        broken
    );
}

#[test]
fn find_takes_a_name_a_type_a_group_or_the_selection() {
    let mut s = cafe();
    let all = s.engine().scene().entities().len();
    assert_eq!(find(&mut s, &json!({}))["matches"], all);
    assert_eq!(names(&find(&mut s, &json!({"name": "SINK"}))), ["Sink"]);
    let sink = id_of(&s, "Sink");
    let group = s.engine().scene().get(sink).unwrap().group.unwrap();
    let grouped = find(&mut s, &json!({"group": group}));
    let members = s.engine().scene().members(group).count();
    assert_eq!(grouped["matches"], members);
    // Every condition has to hold.
    let both = find(&mut s, &json!({"group": group, "name": "sink"}));
    assert_eq!(names(&both), ["Sink"]);
    let kind = both["elements"][0]["type"].clone();
    let typed = find(
        &mut s,
        &json!({"type": kind.as_str().unwrap().to_lowercase()}),
    );
    assert!(names(&typed).contains(&"Sink"));
    let rows = typed["elements"].as_array().unwrap();
    assert!(rows.iter().all(|e| e["type"] == kind));

    assert_eq!(find(&mut s, &json!({"selected": true}))["matches"], 0);
    s.select_many(&[sink], SelectMode::Replace);
    assert_eq!(names(&find(&mut s, &json!({"selected": true}))), ["Sink"]);
    // A selected group is everything in it.
    s.select_group(Some(group));
    assert_eq!(find(&mut s, &json!({"selected": true}))["matches"], members);
}

#[test]
fn an_element_has_its_place_size_dates_and_properties() {
    let mut s = cafe();
    let id = id_of(&s, "Sink");
    let sink = s.engine().scene().get(id).unwrap().clone();
    let asked = json!({"name": "sink", "properties": true});
    let found = find(&mut s, &asked)["elements"][0].take();
    assert_eq!(found["id"], json!(id));
    let near = |key: &str, i: usize, want: f64| {
        let got = found[key][i].as_f64().unwrap();
        assert!((got - want).abs() < 1e-3, "{key}[{i}] is {got}, not {want}");
    };
    near("at", 0, sink.origin.x);
    near("at", 2, sink.world_bounds().min.z);
    near("size", 2, sink.size().z);
    let start = basil_session::describe::date(sink.lifespan.start.unwrap());
    assert_eq!(
        (&found["installs"], &found["comesOut"]),
        (&json!(start), &Value::Null)
    );
    assert_eq!(
        found["properties"].as_object().unwrap().len(),
        sink.properties.iter().count()
    );
    // They are long in a real model, so only when asked for.
    assert!(
        find(&mut s, &json!({"name": "sink"}))["elements"][0]
            .get("properties")
            .is_none()
    );
    assert!(found.get("hidden").is_none());
    s.set_hidden(&[id], true).unwrap();
    assert_eq!(find(&mut s, &asked)["elements"][0]["hidden"], true);
}

#[test]
fn find_says_what_it_left_out_and_how_to_get_it() {
    let mut s = cafe();
    let all = s.engine().scene().entities().len();
    let mut seen = Vec::new();
    let mut asked = json!({"limit": 3});
    loop {
        let found = find(&mut s, &asked);
        seen.extend(names(&found).into_iter().map(String::from));
        let Some(more) = found["more"].as_str() else {
            break;
        };
        assert!(more.contains(&format!("skip {}", seen.len())), "{more}");
        asked["skip"] = json!(seen.len());
    }
    let every: Vec<_> = s
        .engine()
        .scene()
        .entities()
        .iter()
        .map(|e| e.name.clone())
        .collect();
    assert_eq!(seen, every);
    assert_eq!(names(&find(&mut s, &json!({"skip": all}))), [""; 0]);
}

#[test]
fn a_call_that_cant_work_says_what_would() {
    let mut s = cafe();
    let mut refused = |tool: &str, asked: &Value, why: &str| {
        let said = tools::call(&mut s, tool, asked).unwrap_err();
        assert!(said.contains(why), "{asked}: {said}");
    };
    // It names the types there are.
    refused("find", &json!({"type": "Spaceship"}), "Equipment");
    refused("find", &json!({"group": GroupId(9999)}), "outline lists");
    refused("find", &json!({"limit": 0}), "limit is 1 to 100");
    refused("find", &json!({"limit": 101}), "limit is 1 to 100");
    refused("find", &json!({"colour": "red"}), "unknown field");
    refused("outline", &json!({"group": 1}), "unknown field");
    refused("delete", &json!({}), "no tool");
}

#[test]
fn long_properties_come_a_part_at_a_time() {
    let mut s = cafe();
    let mut entities = s.engine().scene().entities().to_vec();
    for e in &mut entities {
        let value = "long ".repeat(3_000);
        let text = basil_core::PropertyValue::Text { value };
        e.properties.insert("Remarks".into(), text);
    }
    let all = entities.len();
    s.dispatch(&Command::UpsertEntities { entities }).unwrap();
    let mut seen = 0;
    while seen < all {
        let found = find(&mut s, &json!({"properties": true, "skip": seen}));
        assert!(found.to_string().len() < 45_000);
        let got = names(&found).len();
        assert!(got > 0);
        seen += got;
        assert_eq!(found["more"].is_string(), seen < all);
    }
}
