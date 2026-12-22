//! Save, open and replace projects through the File menu, with real files on disk.
use super::*;

impl Page {
    async fn file_menu(&self, item: &str) {
        self.click_css("#file").await;
        self.click_css(&format!("#file-menu {item}")).await;
        self.frames(3).await;
    }

    /// Hand the picker a file, as choosing it in the system's dialog does.
    pub(super) async fn pick_file(&self, path: &Path) {
        self.driver
            .find(By::Id("file-input"))
            .await
            .unwrap()
            .send_keys(path.to_str().unwrap())
            .await
            .unwrap();
        self.frames(5).await;
    }

    /// Save, and wait for the finished download.
    pub(super) async fn save_file(&self) -> PathBuf {
        self.file_menu("#file-save").await;
        let path = self.downloads().join("basil-project.json");
        for _ in 0..100 {
            if path.is_file() {
                return path;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("no download at {}", path.display());
    }

    async fn dialog_says(&self, needle: &str) {
        for _ in 0..100 {
            if self
                .js("return document.getElementById('file-dialog').open")
                .await
                == json!(true)
                && self.text("file-dialog").await.contains(needle)
            {
                return;
            }
            self.frames(2).await;
        }
        panic!(
            "expected “{needle}” in the dialog, saw “{}”",
            self.text("file-dialog").await
        );
    }

    async fn no_dialog(&self) {
        assert_eq!(
            self.js("return document.getElementById('file-dialog').open")
                .await,
            json!(false)
        );
    }

    pub(super) async fn await_run(&self, name: &str) -> Value {
        for _ in 0..100 {
            let run = self.run_data(name).await;
            if !run.is_null() {
                return run;
            }
            self.frames(2).await;
        }
        panic!("{name} never appeared");
    }

    /// The dates the timeline covers.
    async fn timeline(&self) -> Value {
        self.js("const r = document.querySelector('.seq-ruler'); return [r.getAttribute('aria-valuemin'), r.getAttribute('aria-valuemax'), window.__basil.time()]")
            .await
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "browser e2e: run with cargo xtask test --browser"]
async fn a_saved_project_reopens_with_its_dates_gaps_and_own_timeline() {
    let page = open_at("?sample=cafe", "1560,1100").await;
    page.move_counter_one_metre().await;
    page.press("\u{E00C}").await;
    let names = ["Sink", "Waste run", "Cable tray", "Service counter"];
    let mut before = Vec::new();
    for name in names {
        before.push(page.run_data(name).await);
    }
    let timeline = page.timeline().await;
    page.click_css("#file").await;
    page.save_screenshot("file-menu.png").await;
    page.click_css("#file").await;
    let file = page.save_file().await;

    // Saved, so only the undo history is at stake.
    page.file_menu("[data-sample='reference']").await;
    page.dialog_says("It is saved").await;
    page.click_css("#file-replace").await;
    page.frames(3).await;
    assert_eq!(page.run_data("Sink").await, Value::Null);
    assert!(page.disabled("undo").await);
    assert_ne!(page.timeline().await, timeline);

    // Nothing to lose now: the file opens without asking, off the sample's fixed range.
    page.pick_file(&file).await;
    page.await_run("Sink").await;
    page.frames(3).await;
    page.no_dialog().await;
    for (name, saved) in names.iter().zip(&before) {
        assert_eq!(page.run_data(name).await, *saved, "{name}");
    }
    assert!(!before[0]["lifespan"]["start"].is_null());
    assert_eq!(page.timeline().await, timeline);
    assert!(
        page.text("route-tools")
            .await
            .contains("2 disconnected ends")
    );
    assert!(page.disabled("undo").await);
    page.save_screenshot("file-reopened.png").await;
    page.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "browser e2e: run with cargo xtask test --browser"]
async fn cancel_and_bad_files_keep_unsaved_work_and_its_undo() {
    let page = open_at("?sample=cafe", "1560,1100").await;
    let original = page.run_data("Sink").await;
    let good = page.save_file().await;
    let write = |name: &str, bytes: &[u8]| {
        let path = page.downloads().join(name);
        std::fs::write(&path, bytes).unwrap();
        path
    };
    let corrupt = write("corrupt.json", b"{\"version\":1,\"scene\":{\"entit");
    let newer = write("newer.json", b"{\"version\":99,\"scene\":{}}");

    page.move_counter_one_metre().await;
    let moved = page.run_data("Sink").await;
    assert_ne!(moved, original);

    // Cancel with the button, then with Esc, which must not reach the view's own Esc.
    page.pick_file(&good).await;
    page.dialog_says("changes you haven't saved").await;
    page.dialog_says("clears the undo history").await;
    page.save_screenshot("file-confirm.png").await;
    page.click_css("#file-cancel").await;
    page.no_dialog().await;
    page.file_menu("[data-sample='cafe']").await;
    page.dialog_says("the café sample").await;
    page.press("\u{E00C}").await;
    page.no_dialog().await;
    assert_eq!(page.text("detail-name").await, "3 elements");
    assert_eq!(page.run_data("Sink").await, moved);

    for (file, reason) in [(&corrupt, "corrupt.json"), (&newer, "version 99")] {
        page.pick_file(file).await;
        page.dialog_says(reason).await;
        page.dialog_says("hasn't changed").await;
        assert!(page.hidden("file-replace").await);
        if reason == "version 99" {
            page.save_screenshot("file-error.png").await;
        }
        page.click_css("#file-cancel").await;
        assert_eq!(page.run_data("Sink").await, moved);
    }

    // The undo history survived all of it.
    page.click_css("#undo").await;
    assert_eq!(page.run_data("Sink").await, original);
    page.click_css("#redo").await;
    assert_eq!(page.run_data("Sink").await, moved);

    // Retry with a good file and go through with it.
    page.pick_file(&good).await;
    page.dialog_says("changes you haven't saved").await;
    page.click_css("#file-replace").await;
    page.frames(3).await;
    assert_eq!(page.run_data("Sink").await, original);
    assert!(page.disabled("undo").await);

    // Editing a sample never changes the sample.
    page.move_counter_one_metre().await;
    page.file_menu("[data-sample='cafe']").await;
    page.click_css("#file-replace").await;
    page.frames(3).await;
    assert_eq!(page.run_data("Sink").await, original);
    page.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "browser e2e: run with cargo xtask test --browser"]
async fn a_project_saved_at_utm_coordinates_reopens_there() {
    let page = open_at("?sample=cafe", "1560,1100").await;
    let local = page.run_data("Sink").await;
    page.click_css("#toggle-coords").await;
    let utm = page.run_data("Sink").await;
    let file = page.save_file().await;
    page.file_menu("[data-sample='cafe']").await;
    assert_eq!(page.run_data("Sink").await, local);
    assert_eq!(page.text("toggle-coords").await, "Local");
    page.pick_file(&file).await;
    for _ in 0..100 {
        if page.text("toggle-coords").await == "UTM" {
            break;
        }
        page.frames(2).await;
    }
    assert_eq!(page.text("toggle-coords").await, "UTM");
    assert_eq!(page.run_data("Sink").await, utm);
    page.close().await;
}
