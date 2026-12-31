//! What an agent can call. Tools for files open the one they are given each time, and change the
//! project only through the session's actions, as a person does (ADR 0007). Without a file they
//! run on the project open in the viewer, over there ([`crate::link`]).

use crate::link::Link;
use basil_core::schedule::DAY;
use basil_core::{GroupId, Timestamp};
use basil_session::catalog::CATALOG;
use basil_session::describe::{date, parse_date};
use basil_session::drawings::{Drawings, Options, Paper, Split};
use basil_session::phase::{SequenceOrder, sequenced};
use basil_session::tools::{self, FIND_LIMIT, FIND_MOST};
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
    let or_open = json!({
        "type": "string",
        "description": "A building model (.ifc) or Basil project (.json), relative to the folder. \
            Leave it out for the project the person has open in Basil.",
    });
    let types: Vec<&str> = Kind::ALL.iter().map(|k| k.label()).collect();
    // A change can move and remove things. The person can undo it, but it isn't only additions.
    let writes = json!({"readOnlyHint": false, "destructiveHint": true, "openWorldHint": false});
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
                install in the one before. Its elements keep their spacing. What is already \
                there stays, or comes out with the work around it. Returns the order and dates. On the open project it is proposed, as \
                by change, which can also date single elements. On a file, without saveAs nothing is written, so try it first. With \
                saveAs the result becomes a new project; the file it came from never changes.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "file": or_open,
                    "group": {
                        "type": "integer",
                        "description": "The id, from outline, of the group whose own groups to \
                            sequence. Leave it out for the whole project.",
                    },
                    "startDate": {
                        "type": "string",
                        "description": "The day an .ifc file's first group installs, as YYYY-MM-DD. \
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
                            from. Only with file.",
                    },
                },
                "additionalProperties": false,
            },
            "annotations": writes,
        },
        {
            "name": "drawings",
            "title": "Draw the phases of a building",
            "description": "Make phase drawings: a cover with the program, a storyboard, and a \
                sheet for each phase with its plans to scale, what goes in and comes out, \
                quantities, cost and notes. Returns every sheet with its dates and quantities, \
                and checks: what the person should look at before the drawings go out. Tell them \
                the checks. Phases need dates, so sequence the model first. Without saveAs \
                nothing is written. With saveAs the set becomes a new PDF.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "file": {
                        "type": "string",
                        "description": "A building model (.ifc) or Basil project (.json), \
                            relative to the folder. It can't be the open project: the person \
                            draws that with Drawings in Basil.",
                    },
                    "sheetPer": {
                        "type": "string",
                        "enum": [Split::Phases, Split::Months, Split::Weeks],
                        "default": Split::Phases,
                        "description": "What each sheet covers. Months or weeks suit phases that \
                            overlap.",
                    },
                    "paper": {
                        "type": "string",
                        "enum": Paper::ALL,
                        "default": Paper::default(),
                        "description": "tabloid is 11 x 17 in and archD is 24 x 36 in, both in \
                            feet and inches.",
                    },
                    "blackAndWhite": {"type": "boolean", "default": false},
                    "removalApart": {
                        "type": "boolean",
                        "default": false,
                        "description": "Draw what comes out and what goes in on separate sheets, \
                            in phases that have both. Common for renovations.",
                    },
                    "issueDate": {
                        "type": "string",
                        "description": "The date in the title block, as YYYY-MM-DD. The default is \
                            today in UTC.",
                    },
                    "titleBlock": {
                        "type": "object",
                        "description": "What the title block says where the project doesn't. Only \
                            in this PDF. Leave out what you don't know; don't make it up.",
                        "properties": {
                            "name": {"type": "string"},
                            "address": {"type": "string"},
                            "client": {"type": "string"},
                            "architect": {"type": "string"},
                            "number": {"type": "string"},
                            "status": {"type": "string", "description": "Such as For review."},
                            "revision": {"type": "string"},
                        },
                        "additionalProperties": false,
                    },
                    "notes": {
                        "type": "array",
                        "description": "What the sheet of a phase says, instead of the note the \
                            project has for it. Only in this PDF.",
                        "items": {
                            "type": "object",
                            "properties": {
                                "group": {
                                    "type": "integer",
                                    "description": "The phase's id, from outline.",
                                },
                                "text": {"type": "string"},
                            },
                            "required": ["group", "text"],
                            "additionalProperties": false,
                        },
                    },
                    "saveAs": {
                        "type": "string",
                        "description": "The name of a new .pdf file, put beside the model.",
                    },
                },
                "required": ["file"],
                "additionalProperties": false,
            },
            "annotations": {
                "readOnlyHint": false, "destructiveHint": false, "openWorldHint": false,
            },
        },
        {
            "name": "change",
            "title": "Change the open project",
            "description": "Move, turn, resize, add, remove or reschedule elements in the project the person \
                has open. It is all or nothing, and one undo step. Basil shows it to the person as \
                a proposal, and nothing changes until they keep it. If they let you edit directly \
                it is made at once. The answer says which, and what it would do: connections it \
                breaks or mends, cost and finish date. Get ids and places from find first. What \
                stands on an element doesn't follow it, so move that too. Pipes and trays can \
                only be rescheduled. To try something else, call it again: that replaces a proposal that \
                still waits.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "title": {
                        "type": "string", "maxLength": 40,
                        "description": "What it does, for the person and their undo history, such \
                            as \"Move counter\".",
                    },
                    "steps": {
                        "type": "array", "minItems": 1, "maxItems": 40,
                        "description": "Done in order.",
                        "items": {"oneOf": steps()},
                    },
                },
                "required": ["title", "steps"],
                "additionalProperties": false,
            },
            "annotations": writes,
        },
        {
            "name": "undo",
            "title": "Take back your last change",
            "description": "Take back your own last change to the open project: withdraw a \
                proposal that still waits, or undo an edit if the person lets you edit directly. \
                It never undoes what the person did, and refuses if anything changed since.",
            "inputSchema": {"type": "object", "properties": {}, "additionalProperties": false},
            "annotations": writes,
        },
    ])
}

/// The steps of a change, as JSON Schema.
fn steps() -> Value {
    let point = |what: &str| {
        json!({
            "type": "array", "items": {"type": "number"}, "minItems": 3, "maxItems": 3,
            "description": what,
        })
    };
    let entities = json!({
        "type": "array", "items": {"type": "integer"}, "minItems": 1,
        "description": "Ids, from find.",
    });
    let assets: Vec<&str> = CATALOG.iter().map(|a| a.id).collect();
    let step = |kind: &str, optional: &[&str], mut fields: Value| {
        let names = fields.as_object().into_iter().flat_map(|f| f.keys());
        let needed = names.filter(|name| !optional.contains(&name.as_str()));
        let needed: Vec<String> = needed.cloned().chain(["type".into()]).collect();
        fields["type"] = json!({"const": kind});
        json!({
            "type": "object", "properties": fields, "required": needed,
            "additionalProperties": false,
        })
    };
    json!([
        step(
            "move",
            &[],
            json!({
                "entities": entities,
                "delta": point("How far, in meters: east, north, up."),
            })
        ),
        step(
            "turn",
            &[],
            json!({
                "entities": entities,
                "degrees": {
                    "type": "number",
                    "description": "Counterclockwise seen from above, about the middle of them all.",
                },
            })
        ),
        step(
            "resize",
            &[],
            json!({
                "entity": {"type": "integer"},
                "size": point("Width, depth and height along its own axes, in meters. The center of \
                    its underside stays."),
            })
        ),
        step(
            "add",
            &["turn", "size"],
            json!({
                "asset": {"type": "string", "enum": assets, "description": "From Basil's catalog."},
                "at": point("The center of its underside, in meters, as find gives it."),
                "turn": {"type": "number", "description": "Degrees counterclockwise from above."},
                "size": point("Leave it out for the asset's usual size."),
            })
        ),
        step("remove", &[], json!({"entities": entities})),
        step(
            "schedule",
            &[],
            json!({
                "entities": entities,
                "installs": {
                    "type": "string",
                    "description": "The day they install, as YYYY-MM-DD. What installs after them is \
                        pushed later if it must be. Pipes and trays can be scheduled too.",
                },
            })
        ),
    ])
}

/// Run a tool: what it found or what went wrong, both for the agent to read. `None` if there is no
/// tool with that name.
pub fn call(reach: &Reach, name: &str, arguments: &Value) -> Option<Result<Value, String>> {
    match name {
        "outline" | "find" => Some(look(reach, name, arguments)),
        "sequence" => Some(sequence_either(reach, arguments)),
        "change" | "undo" => Some(reach.link.call(name, &given(arguments))),
        "drawings" => Some(parse(arguments).and_then(|asked| drawings(&reach.folder, &asked))),
        _ => None,
    }
}

fn parse<T: DeserializeOwned>(arguments: &Value) -> Result<T, String> {
    T::deserialize(arguments).map_err(|e| e.to_string())
}

/// Some clients send nothing for a tool that needs nothing.
fn given(arguments: &Value) -> Value {
    match arguments {
        Value::Null => json!({}),
        given => given.clone(),
    }
}

/// Sequence the file it names, or else propose it for the open project.
fn sequence_either(reach: &Reach, arguments: &Value) -> Result<Value, String> {
    let mut arguments = given(arguments);
    if !arguments["file"].is_null() {
        return sequence(&reach.folder, &parse(&arguments)?);
    }
    if let Some(fields) = arguments.as_object_mut() {
        fields.retain(|_, value| !value.is_null());
        for only in ["startDate", "saveAs"] {
            if fields.contains_key(only) {
                return Err(format!(
                    "{only} is for a file: name one, or leave out {only} for the open project"
                ));
            }
        }
    }
    reach.link.call("sequence", &arguments)
}

/// Run a tool that only reads, on the file it names or else on the open project.
fn look(reach: &Reach, name: &str, arguments: &Value) -> Result<Value, String> {
    let mut arguments = given(arguments);
    let file = arguments.as_object_mut().and_then(|a| a.remove("file"));
    let Some(file) = file.filter(|f| !f.is_null()) else {
        return reach.link.call(name, &arguments);
    };
    let file = file.as_str().ok_or("file is the name of a file")?;
    if arguments["selected"] == true {
        return Err("selected is for the open project: leave out file".into());
    }
    let (mut session, notes) = open(&reach.folder.find(file)?, None)?;
    let mut found = tools::call(&mut session, name, &arguments)?;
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
    let to = asked.save_as.as_deref();
    let to = to.map(|name| beside(&from, name, "json"));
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

    let order = tools::stages(session.engine().scene(), &plan.groups);
    if let Some(to) = &to {
        let bytes = project::save(&session).map_err(|e| e.to_string())?;
        create(to, &bytes)?;
    }
    Ok(json!({"order": order, "saved": asked.save_as}))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Draw {
    file: String,
    #[serde(default)]
    sheet_per: Split,
    #[serde(default)]
    paper: Paper,
    #[serde(default)]
    black_and_white: bool,
    #[serde(default)]
    removal_apart: bool,
    issue_date: Option<String>,
    #[serde(default)]
    title_block: TitleBlock,
    #[serde(default)]
    notes: Vec<Note>,
    save_as: Option<String>,
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct TitleBlock {
    name: Option<String>,
    address: Option<String>,
    client: Option<String>,
    architect: Option<String>,
    number: Option<String>,
    status: Option<String>,
    revision: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Note {
    group: GroupId,
    text: String,
}

fn drawings(folder: &Folder, asked: &Draw) -> Result<Value, String> {
    let from = folder.find(&asked.file)?;
    let to = asked.save_as.as_deref();
    let to = to.map(|name| beside(&from, name, "pdf")).transpose()?;
    let issued = asked.issue_date.as_deref().map(|day| {
        parse_date(day).ok_or_else(|| format!("issueDate is a day as YYYY-MM-DD, not {day:?}"))
    });
    let issued = issued.transpose()?.unwrap_or_else(today);
    let (mut session, _) = open(&from, None)?;

    let mut info = session.engine().scene().info().clone();
    let block = &asked.title_block;
    for (own, given) in [
        (&mut info.name, &block.name),
        (&mut info.address, &block.address),
        (&mut info.client, &block.client),
        (&mut info.architect, &block.architect),
        (&mut info.number, &block.number),
        (&mut info.status, &block.status),
        (&mut info.revision, &block.revision),
    ] {
        if let Some(given) = given {
            own.clone_from(given);
        }
    }
    let changed = session.set_project_info(info);
    changed.map_err(|e| e.to_string())?;
    for Note { group, text } in &asked.notes {
        if session.engine().scene().group(*group).is_none() {
            return Err(format!("there is no group with id {}", group.0));
        }
        let noted = session.set_group_note(*group, text);
        noted.map_err(|e| e.to_string())?;
    }

    let set = session.drawings(Options {
        paper: asked.paper,
        split: asked.sheet_per,
        removal_apart: asked.removal_apart,
        mono: asked.black_and_white,
        issued: Some(issued),
    });
    if set.sheets().is_empty() {
        return Err(set.checks().join(" "));
    }
    if let Some(to) = &to {
        create(to, &set.pdf())?;
    }
    let sheets: Vec<Value> = (0..set.sheets().len()).map(|i| sheet(&set, i)).collect();
    Ok(json!({"sheets": sheets, "checks": set.checks(), "saved": asked.save_as}))
}

/// What a sheet says, for an agent that can't see it.
fn sheet(set: &Drawings, index: usize) -> Value {
    let sheet = &set.sheets()[index];
    let mut row = json!({"number": sheet.number, "title": sheet.title});
    let Some(i) = sheet.step() else { return row };
    let step = &set.steps()[i];
    row["group"] = json!(step.group);
    row["first"] = json!(date(step.from));
    row["last"] = json!(date(step.to));
    let money = |(amount, currency): (f64, String)| json!({"amount": amount, "currency": currency});
    row["cost"] = set.cost_on(index).map_or(Value::Null, money);
    let changes = set.work_on(index).into_iter().map(|r| {
        let quantity = r
            .quantity
            .map(|(n, unit)| json!({"amount": n, "unit": unit}));
        json!({
            "change": r.part.label(),
            "type": r.kind.label(),
            "material": r.material,
            "count": r.count,
            "quantity": quantity,
        })
    });
    row["changes"] = changes.collect();
    let left_out = set.left_out(index);
    if !left_out.is_empty() {
        row["floorsWithoutPlan"] = json!(left_out);
    }
    row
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

/// The file `name` in the same folder as `from`, if it ends in `kind`.
fn beside(from: &Path, name: &str, kind: &str) -> Result<PathBuf, String> {
    let mut parts = Path::new(name).components();
    // A colon would write into another file on Windows.
    let plain = matches!(
        (parts.next(), parts.next()),
        (Some(Component::Normal(_)), None)
    ) && !name.contains([':', '/', '\\']);
    let to = from.with_file_name(name);
    if !plain || to.extension().is_none_or(|e| e != kind) {
        return Err(format!(
            "saveAs is the name of a .{kind} file, with no folder"
        ));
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
        // Half a file is no use to anyone.
        let _ = std::fs::remove_file(path);
        format!("can't save it: {e}")
    })
}
