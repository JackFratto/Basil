//! Open and import an architect's IFC file through the File menu. The measurements are in
//! `crates/basil-ifc/tests/data/README.md`.
use super::*;
use basil_core::{Entity, PropertyValue, props};
use std::fmt::Write as _;

pub(super) fn sample(name: &str) -> PathBuf {
    let data = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../crates/basil-ifc/tests/data");
    let path = std::fs::canonicalize(data).unwrap().join(name);
    // Chrome can't take the verbatim prefix canonicalize adds on Windows.
    let plain = path.to_str().unwrap().trim_start_matches(r"\\?\");
    PathBuf::from(plain)
}

/// Walls of `count` different lengths, each with a window opening: slow to read for its size.
fn walls(folder: &Path, count: usize) -> PathBuf {
    let mut file = String::from(
        "ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION((''),'2;1');\nFILE_NAME('','',(''),(''),'','','');\n\
         FILE_SCHEMA(('IFC4'));\nENDSEC;\nDATA;\n#1=IFCCARTESIANPOINT((0.,0.,0.));\n\
         #2=IFCAXIS2PLACEMENT3D(#1,$,$);\n#3=IFCDIRECTION((0.,0.,1.));\n\
         #4=IFCGEOMETRICREPRESENTATIONCONTEXT($,'Model',3,0.001,#2,$);\n\
         #5=IFCSIUNIT(*,.LENGTHUNIT.,.MILLI.,.METRE.);\n#6=IFCUNITASSIGNMENT((#5));\n\
         #7=IFCPROJECT('0Walls0000000000000001',$,'P',$,$,$,$,(#4),#6);\n#10=IFCLOCALPLACEMENT($,#2);\n\
         #11=IFCRECTANGLEPROFILEDEF(.AREA.,$,$,1200.,400.);\n#12=IFCEXTRUDEDAREASOLID(#11,#2,#3,1000.);\n\
         #13=IFCSHAPEREPRESENTATION(#4,'Body','SweptSolid',(#12));\n#14=IFCPRODUCTDEFINITIONSHAPE($,$,(#13));\n\
         #15=IFCCARTESIANPOINT((0.,0.,900.));\n#16=IFCAXIS2PLACEMENT3D(#15,$,$);\n",
    );
    for i in 0..count {
        let id = |n: usize| 1000 + i * 20 + n;
        let (x, y, length) = (i % 100 * 9000, i / 100 * 4000, 3000 + i);
        write!(
            file,
            "#{}=IFCCARTESIANPOINT(({x}.,{y}.,0.));\n#{}=IFCAXIS2PLACEMENT3D(#{},$,$);\n\
             #{}=IFCLOCALPLACEMENT(#10,#{});\n#{}=IFCRECTANGLEPROFILEDEF(.AREA.,$,$,{length}.,200.);\n\
             #{}=IFCEXTRUDEDAREASOLID(#{},#2,#3,3000.);\n\
             #{}=IFCSHAPEREPRESENTATION(#4,'Body','SweptSolid',(#{}));\n\
             #{}=IFCPRODUCTDEFINITIONSHAPE($,$,(#{}));\n\
             #{}=IFCWALL('0W{i:020}',$,'Wall {i}',$,$,#{},#{},$,.STANDARD.);\n\
             #{}=IFCLOCALPLACEMENT(#{},#16);\n\
             #{}=IFCOPENINGELEMENT('0O{i:020}',$,'O',$,$,#{},#14,$,.OPENING.);\n\
             #{}=IFCRELVOIDSELEMENT('0R{i:020}',$,$,$,#{},#{});\n",
            id(0), id(1), id(0), id(2), id(1), id(3), id(4), id(3), id(5), id(4), id(6), id(5),
            id(7), id(2), id(6), id(8), id(2), id(9), id(8), id(10), id(7), id(9),
        )
        .unwrap();
    }
    file.push_str("ENDSEC;\nEND-ISO-10303-21;\n");
    std::fs::create_dir_all(folder).unwrap();
    let path = folder.join(format!("walls-{count}.ifc"));
    std::fs::write(&path, file).unwrap();
    path
}

impl Page {
    pub(super) async fn element(&self, name: &str) -> Entity {
        serde_json::from_value(self.await_run(name).await).unwrap()
    }

    /// Wait for the panel about a file being read, or read, to say `needle`.
    pub(super) async fn reading_says(&self, needle: &str) {
        for _ in 0..600 {
            if !self.hidden("reading").await && self.text("reading").await.contains(needle) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!(
            "expected “{needle}” about the file, saw “{}”",
            self.text("reading").await
        );
    }

    /// Click the middle of the view of `at`, and return the name of what that selects.
    async fn click_at(&self, at: DVec3) -> Value {
        // The tool of what is selected could be in the way.
        self.press("\u{E00C}").await;
        let (x, y) = self.screen_of_point(at).await;
        self.click_canvas(x, y).await;
        self.frames(3).await;
        self.hook("selectionName()").await
    }

    /// The longest time between two frames since this was last asked, in milliseconds.
    pub(super) async fn longest_stall(&self) -> f64 {
        self.js("if (!window.__stall) { \
               const s = window.__stall = { longest: 0, last: performance.now() }; \
               requestAnimationFrame(function step() { \
                 const now = performance.now(); s.longest = Math.max(s.longest, now - s.last); \
                 s.last = now; requestAnimationFrame(step); }); \
             } \
             const longest = window.__stall.longest; window.__stall.longest = 0; return longest")
            .await
            .as_f64()
            .unwrap()
    }

    /// Orbit for a moment with Alt and the mouse, and return how far the camera went.
    async fn orbit(&self) -> f64 {
        let before = self.observe().await.eye;
        let (x, y) = self.center().await;
        self.actions(json!([
            { "type": "key", "id": "keyboard", "actions": [
                { "type": "keyDown", "value": "\u{E00A}" }, { "type": "pause", "duration": 0 },
                { "type": "pause", "duration": 0 }, { "type": "pause", "duration": 500 },
                { "type": "pause", "duration": 0 }, { "type": "keyUp", "value": "\u{E00A}" }
            ]},
            { "type": "pointer", "id": "mouse", "parameters": { "pointerType": "mouse" }, "actions": [
                { "type": "pause", "duration": 0 }, { "type": "pointerMove", "duration": 0, "x": x, "y": y },
                { "type": "pointerDown", "button": 0 },
                { "type": "pointerMove", "duration": 500, "x": x + 160, "y": y + 30 },
                { "type": "pointerUp", "button": 0 }, { "type": "pause", "duration": 0 }
            ]}
        ]))
        .await;
        self.frames(2).await;
        dist3(before, self.observe().await.eye)
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "browser e2e: run with cargo xtask test --browser"]
async fn an_architects_model_opens_with_its_storeys_and_measurements() {
    let page = open_at("?sample=cafe", "1560,1100").await;
    page.pick_file(&sample("TwoStoreys.ifc")).await;
    page.reading_says("2 elements").await;
    page.no_dialog().await;
    assert_eq!(page.run_data("Sink").await, Value::Null);
    assert_eq!(page.count().await, 2);
    assert!(page.disabled("undo").await);

    for (name, min, max) in [
        ("Lobby wall", [0.0, 0.0, 0.0], [4.0, 0.2, 2.8]),
        ("Gallery wall", [0.5, 1.0, 3.0], [3.5, 1.2, 5.6]),
    ] {
        let bounds = page.element(name).await.world_bounds();
        assert!(dist3(bounds.min, min.into()) < 0.001, "{name}: {bounds:?}");
        assert!(dist3(bounds.max, max.into()) < 0.001, "{name}: {bounds:?}");
    }
    let lobby = page.click_at(DVec3::new(2.0, 0.0, 1.4)).await;
    assert_eq!(lobby, json!("Lobby wall"));
    assert_eq!(page.field(props::STOREY).await, "Ground");
    assert_eq!(page.field("Pset_WallCommon.FireRating").await, "REI60");
    page.save_screenshot("ifc-opened.png").await;

    // Save writes a project of its own, not an IFC file.
    let saved = page.save_as("TwoStoreys.json").await;
    assert!(saved.is_file());
    page.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "browser e2e: run with cargo xtask test --browser"]
async fn every_part_is_shown_or_accounted_for_and_openings_are_open() {
    let page = open_at("", "1560,1100").await;
    page.pick_file(&sample("TwoStoreys.ifc")).await;
    page.reading_says("2 elements").await;
    // Nothing of the first file is left once another opens.
    page.pick_file(&sample("TurnedStudio.ifc")).await;
    page.reading_says("9 elements · 1 without a shape · 1 couldn't be read · 3 incomplete")
        .await;
    assert_eq!(page.run_data("Lobby wall").await, Value::Null);
    // The air in the room is there, but hidden.
    assert_eq!(page.element("Room 1").await.name, "Room 1");
    assert_eq!(page.count().await, 9);
    assert_eq!(page.hook("hiddenCount()").await, json!(1));
    page.click_css("#reading summary").await;
    page.reading_says("Broken beam: ").await;
    page.save_screenshot("ifc-report.png").await;
    page.click_css("#reading-close").await;
    assert!(page.hidden("reading").await);

    // The worker gives exactly what the reader does here, in the same order.
    let saved = page.save_as("TurnedStudio.json").await;
    let opened = basil_session::project::load(&std::fs::read(&saved).unwrap()).unwrap();
    let opened = opened.engine().scene();
    let installed = opened.entities()[0].lifespan.start.unwrap();
    let file = std::fs::read(sample("TurnedStudio.ifc")).unwrap();
    let model = basil_ifc::import(&file, installed).unwrap();
    assert_eq!(opened.entities(), model.entities);
    assert_eq!(opened.groups(), model.groups);

    // Look straight at the wall, 5 m long and turned 30° about (10, 5).
    let turn = glam::DQuat::from_rotation_z(30f64.to_radians());
    let on_wall =
        |along: f64, up: f64| DVec3::new(10.0, 5.0, up) + turn * DVec3::new(along, 0.0, 0.0);
    assert_eq!(
        page.click_at(on_wall(1.0, 1.4)).await,
        json!("North window")
    );
    assert_eq!(page.click_at(on_wall(-1.2, 1.0)).await, json!("Front door"));
    assert_eq!(page.click_at(on_wall(0.0, 1.0)).await, json!("Turned wall"));

    // The room is still hidden once the saved project opens.
    page.pick_file(&sample("TwoStoreys.ifc")).await;
    page.reading_says("2 elements").await;
    assert_eq!(page.hook("hiddenCount()").await, json!(0));
    page.pick_file(&saved).await;
    page.await_run("Room 1").await;
    assert_eq!(page.hook("hiddenCount()").await, json!(1));
    page.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "browser e2e: run with cargo xtask test --browser"]
async fn an_import_joins_the_project_and_one_undo_takes_it_out() {
    let page = open_at("?sample=cafe", "1560,1100").await;
    page.move_counter_one_metre().await;
    let moved = page.run_data("Sink").await;
    let count = page.count().await;
    let day = page.hook("time()").await;

    page.pick("import-input", &sample("TwoStoreys.ifc")).await;
    page.reading_says("2 elements").await;
    // It adds to the work, so there is nothing to confirm.
    page.no_dialog().await;
    assert_eq!(page.count().await, count + 2);
    assert_eq!(page.run_data("Sink").await, moved);
    assert_eq!(page.hook("time()").await, day);
    // It is in its own group, and in view.
    assert!(page.text("entity-list").await.contains("TwoStoreys.ifc"));
    for corner in [DVec3::ZERO, DVec3::new(4.0, 0.2, 5.6)] {
        let (x, y) = page.screen_of_point(corner).await;
        let area: [f64; 4] = serde_json::from_value(page.hook("freeArea()").await).unwrap();
        let [left, top, right, bottom] = area;
        assert!(
            x > left && x < right && y > top && y < bottom,
            "{corner} is at {x}, {y}"
        );
    }
    let wall = page.element("Gallery wall").await;
    let global_id = PropertyValue::text("0Basil0000000000000011");
    assert_eq!(wall.properties[props::GLOBAL_ID], global_id);
    page.save_screenshot("ifc-imported.png").await;

    page.click_css("#undo").await;
    page.frames(2).await;
    assert_eq!(page.count().await, count);
    assert_eq!(page.run_data("Gallery wall").await, Value::Null);
    assert_eq!(page.run_data("Sink").await, moved);
    page.click_css("#redo").await;
    page.frames(2).await;
    assert_eq!(page.count().await, count + 2);
    page.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "browser e2e: run with cargo xtask test --browser"]
async fn files_that_fail_or_are_cancelled_change_nothing_and_the_next_one_opens() {
    let page = open_at("?sample=cafe", "1560,1100").await;
    page.move_counter_one_metre().await;
    let (moved, view) = (page.run_data("Sink").await, page.observe().await);
    let unchanged = async || {
        assert!(page.hidden("reading").await);
        assert_eq!(page.run_data("Sink").await, moved);
        assert_eq!(page.observe().await, view);
        assert!(!page.disabled("undo").await);
    };
    let whole = std::fs::read(sample("TurnedStudio.ifc")).unwrap();
    let hollow = String::from_utf8(std::fs::read(sample("TwoStoreys.ifc")).unwrap()).unwrap();
    let hollow = hollow
        .replace("#32,#36,", "#32,$,")
        .replace("#42,#46,", "#42,$,");
    for (name, bytes, reason) in [
        ("words.ifc", &b"not a model"[..], "Not an IFC file"),
        ("empty.ifc", b"", "Not an IFC file"),
        ("half.ifc", &whole[..whole.len() / 2], "cut off"),
        ("hollow.ifc", hollow.as_bytes(), "has a shape to show"),
    ] {
        let path = page.downloads().join(name);
        std::fs::write(&path, bytes).unwrap();
        for (input, title) in [("file-input", "open"), ("import-input", "import")] {
            page.pick(input, &path).await;
            page.dialog_says(&format!("Could not {title} “{name}”"))
                .await;
            page.dialog_says(reason).await;
            page.dialog_says("hasn't changed").await;
            page.click_css("#file-cancel").await;
            unchanged().await;
        }
    }

    // A reader that stops, as it does when it runs out of memory.
    page.js(
        "const Real = window.Worker; window.Worker = function () { window.Worker = Real; \
         return new Real(URL.createObjectURL(new Blob(['throw new Error(\"stopped\")']))); }; return 0",
    )
    .await;
    page.pick_file(&sample("TwoStoreys.ifc")).await;
    page.dialog_says("too large").await;
    page.click_css("#file-cancel").await;
    unchanged().await;

    let walls = walls(&page.downloads(), 5_000);
    for input in ["file-input", "import-input"] {
        page.pick(input, &walls).await;
        page.reading_says("Reading walls-5000.ifc").await;
        page.click_css("#reading-close").await;
        unchanged().await;
        page.frames(30).await;
        unchanged().await;
        page.no_dialog().await;
    }

    page.click_css("#undo").await;
    assert_ne!(page.run_data("Sink").await, moved);
    page.click_css("#redo").await;
    // Opening over work that isn't saved asks first.
    page.pick_file(&sample("TurnedStudio.ifc")).await;
    page.dialog_says("changes you haven't saved").await;
    page.click_css("#file-cancel").await;
    unchanged().await;
    page.pick_file(&sample("TwoStoreys.ifc")).await;
    page.dialog_says("changes you haven't saved").await;
    page.click_css("#file-replace").await;
    page.reading_says("2 elements").await;
    assert_eq!(page.count().await, 2);
    page.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "browser e2e: run with cargo xtask test --browser"]
async fn the_view_orbits_while_a_large_file_is_read() {
    let page = open_at("?sample=cafe", "1280,800").await;
    let walls = walls(&page.downloads(), 5_000);
    // A computer without a graphics card draws slowly, file or no file.
    page.longest_stall().await;
    page.orbit().await;
    let usual = page.longest_stall().await;

    page.pick_file(&walls).await;
    page.reading_says(" of 10000").await;
    page.longest_stall().await;
    let went = page.orbit().await;
    let stall = page.longest_stall().await;
    assert!(
        page.text("reading").await.contains(" of 10000"),
        "the file was read before the orbit ended: use a larger one"
    );
    assert!(went > 0.5, "the view stood still: {went} m");
    assert!(
        stall < f64::max(200.0, 3.0 * usual),
        "{stall} ms, not {usual} ms"
    );

    page.reading_says("5000 elements").await;
    // How long the page then takes to place it depends on the computer. ADR 0014 has measurements.
    assert_eq!(page.count().await, 5_000);
    page.close().await;
}
