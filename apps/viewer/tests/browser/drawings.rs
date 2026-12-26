//! Phase drawings: look through the set, write on it, and download it.
use super::*;
use basil_core::{Command, Entity};
use basil_session::{Session, project};
use glam::DVec3;

/// Keys, as WebDriver spells them.
const RIGHT: &str = "\u{e014}";
const ESC: &str = "\u{e00c}";

impl Page {
    /// Wait for the sheet asked for last to be drawn.
    async fn sheet(&self) -> String {
        for _ in 0..200 {
            let shown = self
                .js("const i = document.getElementById('drawings-page'); \
                     return !i.hidden && !i.hasAttribute('aria-busy') && i.complete \
                       && i.naturalWidth > 0 ? i.alt : null")
                .await;
            if let Some(shown) = shown.as_str() {
                return shown.into();
            }
            self.frames(2).await;
        }
        panic!("the sheet was never drawn");
    }

    /// The text of the sheet on screen, as the picture has it.
    async fn sheet_text(&self) -> String {
        self.sheet().await;
        let text = self
            .driver
            .execute_async(
                "const done = arguments[0]; \
                 fetch(document.getElementById('drawings-page').src) \
                   .then(r => r.text()).then(done)",
                vec![],
            )
            .await
            .unwrap();
        text.json().as_str().unwrap().into()
    }

    async fn drawings_open(&self) -> bool {
        self.js("return document.getElementById('drawings').open")
            .await
            == json!(true)
    }

    async fn download(&self, button: &str, name: &str) -> Vec<u8> {
        self.click_css(button).await;
        let path = self.downloads().join(name);
        for _ in 0..600 {
            if path.is_file() {
                return std::fs::read(&path).unwrap();
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("no download at {}", path.display());
    }

    /// Type over a field and leave it, as a person clicking elsewhere does.
    async fn fill(&self, css: &str, text: &str) {
        self.js(&format!(
            "const i = document.querySelector('{css}'); i.focus(); i.select();"
        ))
        .await;
        let field = self.driver.find(By::Css(css)).await.unwrap();
        field.send_keys(text).await.unwrap();
        self.js("document.activeElement.blur()").await;
        self.frames(2).await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "browser e2e: run with cargo xtask test --browser"]
async fn phase_drawings_are_read_noted_and_downloaded() {
    let page = open_at("?sample=clinic", "1560,1000").await;
    let mode = page.view_mode().await;
    page.click_css("#open-drawings").await;
    assert_eq!(page.sheet().await, "Sheet P-001: Program");
    let list = page.text("drawings-list").await;
    for sheet in ["Storyboard", "Set up", "West wing", "Reception"] {
        assert!(list.contains(sheet), "{sheet} in {list}");
    }
    assert!(page.disabled("drawings-dxf").await, "a cover has no plan");
    page.save_screenshot("drawings-cover.png").await;

    // Keys turn the sheets, and don't reach the model behind them.
    page.press(RIGHT).await;
    page.press(RIGHT).await;
    page.press(RIGHT).await;
    page.press("3").await;
    assert_eq!(page.sheet().await, "Sheet P-102: West wing");

    page.fill("#drawings-note", "Quiet work only on Fridays.")
        .await;
    page.fill("#drawings-revision", "B2").await;
    let text = page.sheet_text().await;
    assert!(text.contains(">Quiet work only on Fridays.<"));
    assert!(text.contains(">B2<"));
    page.save_screenshot("drawings-phase.png").await;

    // Removal on sheets of its own. A note keeps the sheet it was typed on.
    page.click_css("#drawings-removal option[value='apart']")
        .await;
    assert_eq!(page.sheet().await, "Sheet P-102A: West wing: removal");
    page.click_css("#drawings-list [data-sheet='4']").await;
    page.sheet().await;
    page.fill("#drawings-client", "Harbor Health").await;
    assert_eq!(page.sheet().await, "Sheet P-102B: West wing: new work");
    page.save_screenshot("drawings-new-work.png").await;
    page.click_css("#drawings-removal option[value='together']")
        .await;
    assert_eq!(page.sheet().await, "Sheet P-102: West wing");

    // A setting changes the sheet and not the project.
    page.click_css("#drawings-paper option[value='a1']").await;
    let large = page.sheet_text().await;
    assert!(large.contains(r#"width="841mm""#));
    assert!(large.contains(">Quiet work only on Fridays.<"));

    let pdf = page
        .download("#drawings-pdf", "harbor-street-clinic-phase-drawings.pdf")
        .await;
    assert!(pdf.starts_with(b"%PDF-") && pdf.trim_ascii_end().ends_with(b"%%EOF"));
    let dxf = page
        .download("#drawings-dxf", "harbor-street-clinic-p-102.dxf")
        .await;
    assert!(String::from_utf8(dxf).unwrap().contains("A-WALL-D"));
    let csv = page
        .download("#drawings-csv", "harbor-street-clinic-quantities.csv")
        .await;
    let csv = String::from_utf8(csv).unwrap();
    assert!(csv.contains("West wing"), "{csv}");

    // Esc closes the window and nothing else. The note is in the project, and undo takes it out.
    page.press(ESC).await;
    page.frames(3).await;
    assert!(!page.drawings_open().await);
    assert_eq!(page.view_mode().await, mode);
    let notes = |file: PathBuf| {
        let saved = project::load(&std::fs::read(file).unwrap()).unwrap();
        let scene = saved.engine().scene();
        let group = scene.groups().iter().find(|g| g.name == "West wing");
        (group.unwrap().note.clone(), scene.info().revision.clone())
    };
    let saved = notes(page.save_file().await);
    assert_eq!(saved, ("Quiet work only on Fridays.".into(), "B2".into()));
    for _ in ["client", "revision", "note"] {
        page.click_css("#undo").await;
    }
    page.click_css("#file").await;
    page.click_css("#file-drawings").await;
    assert_eq!(page.sheet().await, "Sheet P-102: West wing", "where it was");
    let text = page.sheet_text().await;
    assert!(text.contains("Noisy work"), "the first note is back");
    page.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "browser e2e: run with cargo xtask test --browser"]
async fn a_project_without_dates_says_what_drawings_need() {
    let page = open_at("?sample=clinic", "1000,700").await;
    let mut undated = Session::new();
    let wall = Entity::boxed(1, "Wall", DVec3::ZERO, DVec3::ONE, [0.5; 3]);
    let entities = vec![wall];
    undated
        .dispatch(&Command::UpsertEntities { entities })
        .unwrap();
    let file = page.downloads().join("undated.json");
    std::fs::write(&file, project::save(&undated).unwrap()).unwrap();
    page.pick_file(&file).await;
    page.click_css("#open-drawings").await;
    page.frames(3).await;
    assert!(!page.hidden("drawings-empty").await);
    assert!(page.disabled("drawings-pdf").await);
    let checks = page.text("drawings-checks").await;
    assert!(checks.contains("no phases to draw"), "{checks}");
    page.click_css("#drawings-close").await;
    assert!(!page.drawings_open().await);
    page.close().await;
}
