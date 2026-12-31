//! What an agent can call. Tools for files open the one they are given each time, and change the
//! project only through the session's actions, as a person does (ADR 0007). The ones that read
//! run on the project open in the viewer too, over there ([`crate::link`]).

use crate::link::Link;
use basil_core::schedule::DAY;
use basil_core::{GroupId, Scene, Timestamp};
use basil_session::describe::parse_date;
use basil_session::phase::{SequenceOrder, sequenced};
use basil_session::tools::{self, FIND_LIMIT, FIND_MOST, holding};
use basil_session::{Action, Kind, Session, import, project};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::io::Write;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

/// What the tools can reach.
pub struct Reach {
    pub folder: Folder,
    pub link: Arc<Link>,
}

/// Where the tools may read and write.
pub struct Folder(PathBuf);

impl Folder {
    pub fn new(path: &Path) -> std::io::Result<Folder> {
        path.canonicalize().map(Folder)
    }

    /// The file `name`, if it is in the folder, links followed. A name that leads out is refused
    /// before anything looks for it: on Windows it can be on another computer, and looking there
    /// signs in to it.
    fn find(&self, name: &str) -> Result<PathBuf, String> {
        let outside = || format!("{name:?} is outside the folder Basil was given");
        let inside = |c| matches!(c, Component::Normal(_) | Component::CurDir);
        if !Path::new(name).components().all(inside) {
            return Err(outside());
        }
        let path = self.0.join(name).canonicalize();
        let path = path.map_err(|e| format!("can't open {name:?}: {e}"))?;
        if !path.starts_with(&self.0) {
            return Err(outside());
        }
        Ok(path)
    }
}

/// The tools, as MCP describes them.
pub fn list() -> Value {
    let file = json!({
        "type": "string",
        "description": "A building model (.ifc) or Basil project (.json), relative to the folder.",
    });
    let or_open = json!({
        "type": "string",
        "description": "A building model (.ifc) or Basil project (.json), relative to the folder. \
            Leave it out for the project the person has open in Basil.",
    });
    let types: Vec<&str> = Kind::ALL.iter().map(|k| k.label()).collect();
    json!([
        {
            "name": "outline",
            "title": "Outline a building",
            "description": "List the groups in a model, such as its site, buildings and storeys: \
                what each is inside, how many elements it holds at any depth, when the first and \
                last of them install, and which groups it installs after. It also lists the pipes and \
                trays whose ends no longer meet what they connect to. Elements with no install \
                date are already there. An .ifc has no dates, so all of it shows as installed \
                today until it is sequenced.",
            "inputSchema": {
                "type": "object",
                "properties": {"file": or_open},
                "additionalProperties": false,
            },
            "annotations": {"readOnlyHint": true, "openWorldHint": false},
        },
        {
            "name": "find",
            "title": "Find elements",
            "description": "Look up elements such as walls, doors and pipes, by name, type, group \
                or what the person has selected. Every condition you give has to hold. Returns how \
                many match, and for each: its id, name, type and group, at (the center of its \
                underside, in meters, Z up), size (width, depth and height along its own axes), \
                turn (degrees counterclockwise seen from above), and the days it installs and \
                comes out. No install day means it is already there. hidden marks what the person \
                doesn't see. Ask for \"this\" or \"these\" with selected.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "file": or_open,
                    "name": {"type": "string", "description": "Part of the name, in any case."},
                    "type": {"type": "string", "enum": types},
                    "group": {
                        "type": "integer",
                        "description": "The id of a group, from outline. Groups inside it count.",
                    },
                    "selected": {
                        "type": "boolean", "default": false,
                        "description": "Only what the person has selected in Basil. Not for a file.",
                    },
                    "properties": {
                        "type": "boolean", "default": false,
                        "description": "Add each element's own properties, such as material, fire \
                            rating and cost. They can be long, so find the right elements first.",
                    },
                    "limit": {
                        "type": "integer", "minimum": 1, "maximum": FIND_MOST, "default": FIND_LIMIT,
                    },
                    "skip": {
                        "type": "integer", "minimum": 0, "default": 0,
                        "description": "How many matches to pass over, for the rest of a long list.",
                    },
                },
                "additionalProperties": false,
            },
            "annotations": {"readOnlyHint": true, "openWorldHint": false},
        },
        {
            "name": "sequence",
            "title": "Sequence a building",
            "description": "Install the groups inside a group one after another, such as a \
                building's storeys from the lowest up: each starts the given days after the last \
                install in the one before. Its elements keep their spacing, and what is already \
                there stays. Returns the order and dates. Without saveAs nothing is written, so \
                try it first. With saveAs the result becomes a new project; the file it came from \
                never changes.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "file": file,
                    "group": {
                        "type": "integer",
                        "description": "The id, from outline, of the group whose own groups to \
                            sequence. Leave it out for the whole project.",
                    },
                    "startDate": {
                        "type": "string",
                        "description": "The day an .ifc's first group installs, as YYYY-MM-DD. \
                            Give it: the default is today in UTC, which can be a day off where \
                            the person is. A project already has its dates, so leave it out.",
                    },
                    "daysBetween": {
                        "type": "integer", "minimum": 0, "maximum": u16::MAX, "default": 1,
                    },
                    "order": {
                        "type": "string",
                        "enum": [SequenceOrder::Height, SequenceOrder::Listed],
                        "default": SequenceOrder::Height,
                        "description": "height: the lowest first. listed: by what installs first \
                            now, which suits groups by trade.",
                    },
                    "saveAs": {
                        "type": "string",
                        "description": "The name of a new .json file, put beside the one it came \
                            from.",
                    },
                },
                "required": ["file"],
                "additionalProperties": false,
            },
            "annotations": {
                "readOnlyHint": false, "destructiveHint": false, "openWorldHint": false,
            },
        },
    ])
}

/// Run a tool: what it found or what went wrong, both for the agent to read. `None` if there is no
/// tool with that name.
pub fn call(reach: &Reach, name: &str, arguments: &Value) -> Option<Result<Value, String>> {
    match name {
        "outline" | "find" => Some(look(reach, name, arguments)),
        "sequence" => Some(parse(arguments).and_then(|asked| sequence(&reach.folder, &asked))),
        _ => None,
    }
}

fn parse<T: DeserializeOwned>(arguments: &Value) -> Result<T, String> {
    T::deserialize(arguments).map_err(|e| e.to_string())
}

/// Run a tool that only reads, on the file it names or else on the open project.
fn look(reach: &Reach, name: &str, arguments: &Value) -> Result<Value, String> {
    // Some clients send nothing for a tool that needs nothing.
    let mut arguments = match arguments {
        Value::Null => json!({}),
        given => given.clone(),
    };
    let file = arguments.as_object_mut().and_then(|a| a.remove("file"));
    let Some(file) = file.filter(|f| !f.is_null()) else {
        return reach.link.call(name, &arguments);
    };
    let file = file.as_str().ok_or("file is the name of a file")?;
    if arguments["selected"] == true {
        return Err("selected is for the open project: leave out file".into());
    }
    let (session, notes) = open(&reach.folder.find(file)?, None)?;
    let mut found = tools::call(&session, name, &arguments)?;
    if let Some(notes) = notes.filter(|_| name == "outline") {
        found["import"] = json!(notes);
    }
    Ok(found)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Sequence {
    file: String,
    group: Option<GroupId>,
    start_date: Option<String>,
    #[serde(default = "one")]
    days_between: u16,
    #[serde(default)]
    order: SequenceOrder,
    save_as: Option<String>,
}

fn one() -> u16 {
    1
}

fn sequence(folder: &Folder, asked: &Sequence) -> Result<Value, String> {
    let from = folder.find(&asked.file)?;
    let to = asked.save_as.as_deref().map(|name| beside(&from, name));
    let to = to.transpose()?;
    let start = asked.start_date.as_deref().map(|day| {
        parse_date(day).ok_or_else(|| format!("startDate is a day as YYYY-MM-DD, not {day:?}"))
    });
    let (mut session, _) = open(&from, start.transpose()?)?;
    let scene = session.engine().scene();
    if let Some(id) = asked.group.filter(|id| scene.group(*id).is_none()) {
        return Err(format!("there is no group with id {}", id.0));
    }
    let (lag, order) = (i64::from(asked.days_between) * DAY, asked.order);
    let plan = sequenced(scene, asked.group, lag, order).map_err(|e| e.to_string())?;
    let action = Action::Sequence {
        group: asked.group,
        lag,
        order,
    };
    session.perform(&action).map_err(|e| e.to_string())?;

    let row = |scene: &Scene, id: &GroupId| {
        let mut row = holding(scene.members(*id));
        row["id"] = json!(id);
        row["name"] = json!(scene.group(*id).map(|g| &g.name));
        row
    };
    let scene = session.engine().scene();
    let order: Vec<Value> = plan.groups.iter().map(|id| row(scene, id)).collect();
    if let Some(to) = &to {
        let bytes = project::save(&session).map_err(|e| e.to_string())?;
        create(to, &bytes)?;
    }
    Ok(json!({"order": order, "saved": asked.save_as}))
}

/// The project in a file, and what became of the parts in it if another tool wrote it. Those
/// install on `start`, or today.
fn open(path: &Path, start: Option<Timestamp>) -> Result<(Session, Option<String>), String> {
    let is = |kind: &str| {
        path.extension()
            .is_some_and(|e| e.eq_ignore_ascii_case(kind))
    };
    let read = || std::fs::read(path).map_err(|e| format!("can't open it: {e}"));
    if is("ifc") {
        let start = start.unwrap_or_else(today);
        let model = basil_ifc::import(&read()?, start).map_err(|e| e.to_string())?;
        let notes = import::summary(&model);
        let session = import::project(model).map_err(|e| e.to_string())?;
        return Ok((session, Some(notes)));
    }
    if is("json") {
        if start.is_some() {
            return Err("startDate is for an .ifc: a project already has its dates".into());
        }
        return Ok((project::load(&read()?)?, None));
    }
    Err("Basil opens .ifc and .json files".into())
}

/// The day it is in UTC. The standard library doesn't know where the person is.
fn today() -> Timestamp {
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    let now = now.map_or(0, |t| t.as_secs() as i64);
    Timestamp(now - now % DAY)
}

/// The file `name` in the same folder as `from`.
fn beside(from: &Path, name: &str) -> Result<PathBuf, String> {
    let mut parts = Path::new(name).components();
    // A colon would write into another file on Windows.
    let plain = matches!(
        (parts.next(), parts.next()),
        (Some(Component::Normal(_)), None)
    ) && !name.contains([':', '/', '\\']);
    let to = from.with_file_name(name);
    if !plain || to.extension().is_none_or(|e| e != "json") {
        return Err("saveAs is the name of a .json file, with no folder".into());
    }
    Ok(to)
}

/// Write a file that doesn't exist yet.
fn create(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let mut file = std::fs::File::create_new(path).map_err(|e| match e.kind() {
        std::io::ErrorKind::AlreadyExists => {
            "saveAs names a file that exists. Choose another name".into()
        }
        _ => format!("can't save it: {e}"),
    })?;
    file.write_all(bytes).map_err(|e| {
        // Half a project is no use to anyone.
        let _ = std::fs::remove_file(path);
        format!("can't save it: {e}")
    })
}
