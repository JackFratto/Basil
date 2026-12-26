//! Sequence a building storey by storey, regroup it and color it by phase.
use super::*;
use basil_core::{Command, Entity, Group, GroupId, Lifespan, Timestamp, props};

const DAY: i64 = 86_400;

impl Page {
    /// Select a group from its row in the Entities panel.
    async fn click_group(&self, name: &str) {
        self.driver
            .find(By::XPath(format!(
                "//li[contains(@class,'group')]/button[@class='group-head'][span[@class='group-name' and text()='{name}']]"
            )))
            .await
            .unwrap()
            .click()
            .await
            .unwrap();
        self.frames(2).await;
    }

    async fn pick_option(&self, css: &str, text: &str) {
        let select = self.driver.find(By::Css(css)).await.unwrap();
        thirtyfour::components::SelectElement::new(&select)
            .await
            .unwrap()
            .select_by_visible_text(text)
            .await
            .unwrap();
        self.frames(3).await;
    }

    /// Move an element into a group with the editor's picker.
    async fn move_into(&self, name: &str, group: &str) {
        self.click_row(name).await;
        let id = self
            .js(&format!(
                "return [...document.querySelectorAll('.seq-lane-title')]\
                 .find(t => t.textContent.endsWith('{group}')).dataset.group"
            ))
            .await;
        let option = format!(
            "#entity-detail select[data-field=group] option[value=\"{}\"]",
            id.as_str().unwrap()
        );
        self.click_css(&option).await;
        self.frames(3).await;
    }

    async fn sequence(&self) {
        self.click_css("#entity-detail [data-action=sequence]")
            .await;
        self.frames(3).await;
    }

    async fn how_many(&self, css: &str) -> u64 {
        self.js(&format!("return document.querySelectorAll('{css}').length"))
            .await
            .as_u64()
            .unwrap()
    }

    async fn middle(&self, css: &str) -> (f64, f64) {
        let at = self
            .js(&format!(
                "const r = document.querySelector('{css}').getBoundingClientRect(); \
                 return [r.left + r.width / 2, r.top + r.height / 2]"
            ))
            .await;
        (at[0].as_f64().unwrap(), at[1].as_f64().unwrap())
    }

    /// The Entities panel has a row at every height it shows.
    async fn list_fills_its_view(&self) {
        let at = self
            .js("const l = document.getElementById('entity-list'); \
                 const b = l.getBoundingClientRect(); \
                 const r = [...l.querySelectorAll('li')].map(e => e.getBoundingClientRect()); \
                 return [b.top + 6 - r[0].top, r[r.length - 1].bottom - b.bottom + 6, \
                   Math.max(...r.slice(1).map((v, i) => Math.abs(v.top - r[i].bottom)))]")
            .await;
        let at: Vec<f64> = serde_json::from_value(at).unwrap();
        assert!(at[0] >= 0.0 && at[1] >= 0.0 && at[2] < 0.5, "{at:?}");
    }

    /// The status the Entities panel gives an element.
    async fn status(&self, name: &str) -> String {
        self.js(&format!(
            "return [...document.querySelectorAll('#entity-list li[data-id]')]\
             .find(r => r.querySelector('.name').textContent === '{name}').className"
        ))
        .await
        .as_str()
        .unwrap()
        .to_string()
    }

    async fn install_date(&self, name: &str) -> i64 {
        self.element(name).await.lifespan.start.unwrap().0
    }

    /// Step the timeline with the keyboard, from its first day until it is on the day of `at`.
    async fn scrub_to(&self, at: i64) {
        let mut key = Key::Home;
        for _ in 0..60 {
            self.ruler().await.send_keys(key).await.unwrap();
            self.frames(2).await;
            let time = self.hook("time()").await.as_f64().unwrap() as i64;
            if time.div_euclid(DAY) == at.div_euclid(DAY) {
                return;
            }
            key = Key::Right;
        }
        panic!("the timeline never reached {at}");
    }

    /// The lower wall is in place from its date, and both from the day after.
    async fn walls_go_up_a_day_apart(&self) {
        let first = self.install_date("Lobby wall").await;
        self.scrub_to(first).await;
        assert_eq!(self.status("Lobby wall").await, "installed");
        assert_eq!(self.status("Gallery wall").await, "upcoming");
        assert_eq!(self.count().await, 1);
        self.scrub_to(first + DAY).await;
        assert_eq!(self.status("Lobby wall").await, "installed");
        assert_eq!(self.status("Gallery wall").await, "installed");
        assert_eq!(self.count().await, 2);
    }
}

/// PHASE-08: what an architect does with a building on the first day.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "browser e2e: run with cargo xtask test --browser"]
async fn a_sequenced_building_reopens_with_its_storeys_dates_and_link() {
    let page = open_at("", "1560,1100").await;
    page.pick_file(&import::sample("TwoStoreys.ifc")).await;
    page.reading_says("2 elements").await;
    page.click_css("#reading-close").await;
    let walls = ["Lobby wall", "Gallery wall"];
    let mut opened = Vec::new();
    for wall in walls {
        opened.push(page.element(wall).await);
    }
    assert_eq!(opened[0].lifespan, opened[1].lifespan);

    // The outermost group holds one building, so its storeys are what there is to sequence.
    let outer = page.group_names().await[0].clone();
    page.click_group(&outer).await;
    let plan = page.text("sequence-plan").await;
    assert!(plan.starts_with("2 groups, Ground to "), "{plan}");
    page.sequence().await;
    let link = page.hook("groupLinks()").await;
    assert_eq!(link.as_array().unwrap().len(), 1, "{link}");
    let mut sequenced = Vec::new();
    for wall in walls {
        sequenced.push(page.element(wall).await);
    }
    let start = |e: &Entity| e.lifespan.start.unwrap().0;
    assert_eq!(start(&sequenced[0]), start(&opened[0]));
    assert_eq!(start(&sequenced[1]), start(&sequenced[0]) + DAY);
    page.walls_go_up_a_day_apart().await;
    page.save_screenshot("phase-both-storeys.png").await;
    page.scrub_to(start(&sequenced[0])).await;
    page.save_screenshot("phase-first-storey.png").await;

    // Pressing it again changes nothing, so one undo takes all of it back.
    page.sequence().await;
    page.press(ESCAPE).await;
    page.chord(&[CONTROL, "z"]).await;
    page.frames(3).await;
    assert_eq!(page.hook("groupLinks()").await, json!([]));
    for (wall, before) in walls.iter().zip(&opened) {
        assert_eq!(page.element(wall).await, *before);
    }
    page.click_css("#redo").await;
    page.frames(3).await;
    assert_eq!(page.hook("groupLinks()").await, link);

    let saved = page.save_as("TwoStoreys.json").await;
    let kept = std::env::temp_dir().join(format!("basil-phase-{}.json", std::process::id()));
    std::fs::copy(&saved, &kept).unwrap();
    page.close().await;

    let page = open_at("", "1560,1100").await;
    page.pick_file(&kept).await;
    page.await_run("Lobby wall").await;
    page.frames(3).await;
    for (wall, before) in walls.iter().zip(&sequenced) {
        let after = page.element(wall).await;
        assert!(after.text(props::GLOBAL_ID).is_some());
        assert!(after.text(props::STOREY).is_some());
        assert_eq!(after, *before, "its GlobalId, storey and dates with it");
    }
    assert_eq!(page.hook("groupLinks()").await, link);
    page.walls_go_up_a_day_apart().await;
    page.close().await;
    std::fs::remove_file(&kept).unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "browser e2e: run with cargo xtask test --browser"]
async fn the_panel_sequences_links_and_regroups() {
    let page = open_at("", "1560,1100").await;
    // Not for one element, nor for a group with nothing in it to put in order.
    page.click_row("Roof plant").await;
    assert_eq!(page.how_many("[data-action=sequence]").await, 0);
    page.click_group("Roof").await;
    assert_eq!(page.how_many("[data-action=sequence]").await, 0);

    // The columns stand on the slab, so nothing can put it after them.
    let slab = page.element("Foundation slab").await;
    page.move_into("Foundation slab", "Level 1 › Finishes")
        .await;
    page.click_group("Level 1").await;
    page.pick_option("#entity-detail [data-field=sequence-order]", "As listed")
        .await;
    let plan = page.text("sequence-plan").await;
    let group = page.hook("groupOf('Foundation slab')").await;
    assert!(plan.contains("another order"), "{plan} ({group})");
    page.sequence().await;
    assert!(page.text("detail-error").await.contains("another order"));
    assert_eq!(page.hook("groupLinks()").await, json!([]));
    page.press(ESCAPE).await;
    page.chord(&[CONTROL, "z"]).await;
    page.frames(3).await;
    assert_eq!(page.element("Foundation slab").await, slab);

    page.click_group("Level 1").await;
    page.pick_option("#entity-detail [data-field=sequence-order]", "As listed")
        .await;
    page.type_into("#entity-detail [data-field=sequence-days]", "2")
        .await;
    page.save_screenshot("phase-panel.png").await;
    let plan = page.text("sequence-plan").await;
    assert!(plan.starts_with("3 groups, "), "{plan}");
    page.sequence().await;
    let links = page.hook("groupLinks()").await;
    let error = page.text("detail-error").await;
    assert_eq!(links.as_array().unwrap().len(), 2, "{links} {error}");
    assert!(links[0].as_str().unwrap().contains("2 d"), "{links}");
    // Each linked group has a bar, with what is in it below.
    assert_eq!(page.how_many(".seq-bar").await, 3);
    assert_eq!(page.how_many(".seq-link.groups").await, 2);
    assert_eq!(page.how_many(".seq-node").await, 73);
    let named = page
        .js("return [...document.querySelectorAll('.seq-lane-title')].filter(t => t.textContent.endsWith('Level 1 › Structure')).length")
        .await;
    assert_eq!(named, json!(1), "a group is named once");
    page.save_screenshot("phase-timeline.png").await;

    // Playing builds them in that order: each is done before the next begins.
    let [structure, services, finishes] = ["Column D3", "Cable tray", "Lobby feature wall"];
    let mut dates = Vec::new();
    for name in [structure, services, finishes] {
        dates.push(page.install_date(name).await);
    }
    assert!(dates.is_sorted(), "{dates:?}");
    page.press(ESCAPE).await;
    page.ruler().await.send_keys(Key::Home).await.unwrap();
    page.press(" ").await;
    let mut seen = Vec::new();
    let deadline = std::time::Instant::now() + Duration::from_secs(60);
    while std::time::Instant::now() < deadline {
        let mut now = Vec::new();
        for name in [structure, services, finishes] {
            now.push(page.status(name).await == "installed");
        }
        // In place from the left: never a later group without the ones before it.
        assert!(now.is_sorted_by(|a, b| a >= b), "{now:?}");
        let done = now[2];
        if seen.last() != Some(&now) {
            seen.push(now);
        }
        if done {
            break;
        }
    }
    page.press(" ").await;
    assert!(seen.len() > 1 && seen.last().unwrap()[2], "{seen:?}");

    // What joins a linked group obeys its links.
    page.move_into("Tower crane jib", "Level 1 › Finishes")
        .await;
    let note = page.text("list-note").await;
    assert!(note.ends_with("moved"), "“{note}”");
    page.press(ESCAPE).await;
    page.chord(&[CONTROL, "z"]).await;
    page.frames(3).await;

    // Change a link's lag, then take it out.
    let link = links[0].as_str().unwrap();
    page.click_group(link.split(" after ").next().unwrap())
        .await;
    page.type_into("#entity-detail [data-field=group-lag]", "5")
        .await;
    let changed = page.hook("groupLinks()").await;
    assert!(changed[0].as_str().unwrap().contains("5 d"), "{changed}");
    page.click_css("#entity-detail [data-action=unlink-group]")
        .await;
    page.frames(3).await;
    assert_eq!(page.how_many(".seq-link.groups").await, 1);

    // Grouping by type ends the other link, moves nothing and says so.
    let date = page.install_date("Roof plant").await;
    let before = page.group_names().await;
    page.pick_option("#group-by", "Type").await;
    assert_eq!(
        page.text("list-note").await,
        "1 group link removed, dates kept"
    );
    assert_ne!(page.group_names().await, before);
    assert_eq!(page.install_date("Roof plant").await, date);
    page.save_screenshot("phase-by-type.png").await;
    page.press(ESCAPE).await;
    page.chord(&[CONTROL, "z"]).await;
    page.frames(3).await;
    assert_eq!(page.group_names().await, before);
    assert_eq!(page.text("list-note").await, "");
    page.close().await;
}

/// A building of `storeys` with `each` walls in each, all on one day, saved as a project.
fn tower(storeys: u32, each: u32) -> PathBuf {
    let group = |id, name: String, parent: Option<u32>| Group {
        id: GroupId(id),
        name,
        parent: parent.map(GroupId),
        elevation: None,
        predecessors: vec![],
        note: String::new(),
    };
    let mut groups = vec![group(1, "Tower".into(), None)];
    groups.extend((0..storeys).map(|s| group(s + 2, format!("Storey {}", s + 1), Some(1))));
    let walls = (0..storeys * each).map(|i| {
        let (storey, n) = (i / each, i % each);
        let at = DVec3::new(
            f64::from(n % 32),
            f64::from(n / 32),
            f64::from(storey) * 3.0,
        );
        Entity {
            group: Some(GroupId(storey + 2)),
            lifespan: Lifespan::from(Timestamp(1_767_225_600)),
            ..Entity::boxed(
                i,
                format!("Wall {i}"),
                at,
                DVec3::new(0.8, 0.2, 2.8),
                [0.6; 3],
            )
        }
    });
    let entities = walls.collect();
    let mut session = basil_session::Session::new();
    for command in [
        Command::UpsertGroups { groups },
        Command::UpsertEntities { entities },
    ] {
        session.dispatch(&command).unwrap();
    }
    let path = std::env::temp_dir().join(format!("basil-tower-{}.json", std::process::id()));
    std::fs::write(&path, basil_session::project::save(&session).unwrap()).unwrap();
    path
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "browser e2e: run with cargo xtask test --browser"]
async fn a_large_building_is_a_bar_per_storey_and_draws_only_what_is_in_view() {
    let page = open_at("", "1560,1100").await;
    let path = tower(5, 1000);
    page.pick_file(&path).await;
    for _ in 0..200 {
        if page.how_many(".seq-bar").await == 5 {
            break;
        }
        page.frames(2).await;
    }
    std::fs::remove_file(&path).unwrap();
    assert_eq!(page.how_many(".seq-bar").await, 5);
    assert_eq!(page.how_many(".seq-node").await, 0);

    page.click_group("Tower").await;
    page.frames(5).await;
    page.longest_stall().await;
    page.sequence().await;
    page.frames(5).await;
    let stall = page.longest_stall().await;
    assert_eq!(page.how_many(".seq-link.groups").await, 4);
    page.save_screenshot("phase-tower.png").await;

    // Play it, with the timeline open.
    page.press(ESCAPE).await;
    page.ruler().await.send_keys(Key::Home).await.unwrap();
    page.press(" ").await;
    let p95 = page
        .js(
            "return new Promise(done => { const t = []; requestAnimationFrame(function step(now) { \
               t.push(now); if (t.length < 121) return requestAnimationFrame(step); \
               const d = t.slice(1).map((v, i) => v - t[i]).sort((a, b) => a - b); \
               done(d[Math.floor(d.length * 0.95)]); }); })",
        )
        .await
        .as_f64()
        .unwrap();
    page.press(" ").await;
    // Not asserted: this is a debug build, and CI draws in software.
    eprintln!("5,000 elements: sequencing stalls {stall:.0} ms; playback p95 {p95:.1} ms");

    // A bar's dot, dropped on another bar, links them. A loop is refused.
    let bar = |storey: u32| format!(".seq-bar[data-group=\"{}\"]", storey + 1);
    let from = page.middle(&format!("{} .port.out", bar(2))).await;
    page.drag_client(from, page.middle(&bar(1)).await).await;
    assert!(page.text("seq-message").await.contains("loop"));
    assert_eq!(page.how_many(".seq-link.groups").await, 4);
    let from = page.middle(&format!("{} .port.out", bar(1))).await;
    page.drag_client(from, page.middle(&bar(3)).await).await;
    page.frames(3).await;
    assert_eq!(page.how_many(".seq-link.groups").await, 5);
    // Click a link, then Delete.
    let mid = page
        .js("const p = document.querySelector('.seq-link.groups'); \
             const at = p.getPointAtLength(p.getTotalLength() / 2).matrixTransform(p.getScreenCTM()); \
             return [at.x, at.y]")
        .await;
    page.click_client((mid[0].as_f64().unwrap(), mid[1].as_f64().unwrap()))
        .await;
    page.press("\u{E017}").await;
    page.frames(3).await;
    assert_eq!(page.how_many(".seq-link.groups").await, 4);

    // Open a storey: its walls show, but only those in view are on the page.
    page.click_css("[data-fold=\"2\"]").await;
    page.frames(3).await;
    let drawn = page.how_many(".seq-node").await;
    assert!((1..200).contains(&drawn), "{drawn} nodes");
    page.js("document.getElementById('seq-scroll').scrollTop = 12000")
        .await;
    page.frames(3).await;
    let shown = page
        .js("const s = document.getElementById('seq-scroll').getBoundingClientRect(); \
             return [...document.querySelectorAll('.seq-node')].filter(n => { \
               const r = n.getBoundingClientRect(); return r.bottom > s.top && r.top < s.bottom; }).length")
        .await;
    assert!(shown.as_u64().unwrap() > 3, "{shown} nodes in view");
    let drawn = page.how_many(".seq-node").await;
    assert!(drawn < 200, "{drawn} nodes");
    page.save_screenshot("phase-tower-open.png").await;

    // So it is in the Entities panel, however far it is scrolled.
    for top in [60_000, 1_000_000, 0] {
        page.js(&format!(
            "document.getElementById('entity-list').scrollTop = {top}"
        ))
        .await;
        page.frames(3).await;
        page.list_fills_its_view().await;
    }
    // Selecting a wall opens the groups it is in, and scrolls to it.
    page.click_css("li.group[data-group=\"2\"] .caret").await;
    page.click_css("li.group[data-group=\"1\"] .caret").await;
    page.frames(2).await;
    let rows = "#entity-list li";
    assert_eq!(page.how_many(rows).await, 1);
    // Opening one draws what is in view at once, and leaves the rest for later.
    let toggle = "document.querySelector('li.group[data-group=\"1\"] .caret').click();";
    let drawn = page
        .js(&format!(
            "{toggle} return document.querySelectorAll('{rows}').length"
        ))
        .await;
    assert!((10..400).contains(&drawn.as_u64().unwrap()), "{drawn} rows");
    page.js(toggle).await;
    let wall = page
        .js(
            "const s = document.getElementById('seq-scroll').getBoundingClientRect(); \
             const n = [...document.querySelectorAll('.seq-node')].find(n => \
               n.getBoundingClientRect().top > s.top + 60); \
             const r = n.querySelector('.seq-name').getBoundingClientRect(); \
             return [r.left + 4, r.top + r.height / 2, n.dataset.id]",
        )
        .await;
    page.click_client((wall[0].as_f64().unwrap(), wall[1].as_f64().unwrap()))
        .await;
    page.frames(3).await;
    let chosen = page
        .js("const l = document.getElementById('entity-list').getBoundingClientRect(); \
             return [...document.querySelectorAll('#entity-list li[aria-selected=true]')].filter(e => { \
               const r = e.getBoundingClientRect(); return r.top >= l.top && r.bottom <= l.bottom + 1; \
             }).map(e => e.dataset.id)")
        .await;
    assert_eq!(chosen, json!([wall[2]]));
    page.list_fills_its_view().await;
    // In the end every row is in the page, so the browser's own find reaches them all.
    for _ in 0..200 {
        if page.how_many(rows).await == 5_006 {
            break;
        }
        page.frames(5).await;
    }
    assert_eq!(page.how_many(rows).await, 5_006);
    let named = page
        .js("return [...document.querySelectorAll('#entity-list li[data-id]')] \
               .filter(e => e.querySelector('.name').textContent === `Wall ${e.dataset.id}`).length")
        .await;
    assert_eq!(named, json!(5_000));
    page.list_fills_its_view().await;
    // What it can install after is only listed once asked for.
    let menu = "#entity-detail [data-field=add-pred]";
    assert_eq!(page.how_many(&format!("{menu} option")).await, 1);
    page.js(&format!("document.querySelector('{menu}').focus()"))
        .await;
    assert!(page.how_many(&format!("{menu} option")).await > 900);
    page.press(ESCAPE).await;
    page.js("document.getElementById('seq-scroll').scrollTop = 0")
        .await;
    page.frames(3).await;
    page.click_css("[data-fold=\"2\"]").await;
    page.frames(3).await;
    assert_eq!(page.how_many(".seq-node").await, 0);

    // Each storey has its color.
    page.click_css("#display [data-coloring=phase]").await;
    page.ruler().await.send_keys(Key::End).await.unwrap();
    page.frames(3).await;
    assert_eq!(page.hook("coloring()").await, json!("phase"));
    let legend = page.text("legend").await;
    assert!(
        (1..6).all(|n| legend.contains(&format!("Storey {n}"))) && !legend.contains("Not phased"),
        "{legend}"
    );
    page.save_screenshot("phase-colors.png").await;
    page.close().await;
}
