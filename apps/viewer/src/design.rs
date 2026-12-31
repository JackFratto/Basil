//! Asking the connected agent in words, and choosing between the options it sends back, or keeping
//! what an agent proposes through its tools. The session draws the option on screen in the scene. This card says what each one would do.
use crate::ui::{append, create, data_u32, el, html, report, set_pressed, set_text, with};
use basil_web::{
    Action, Session, WebViewer,
    session::design::{DesignReply, Round},
};
use web_sys::{Element, HtmlElement, HtmlInputElement};

/// Several layouts take a model longer than one answer does.
pub const TIME_LIMIT_MS: u32 = 120_000;

/// `note` says why the last ask brought nothing.
pub fn sync(s: &Session, note: &str) {
    let round = s.designs();
    let options = round.and_then(Round::options);
    let thinking = round.is_some() && options.is_none();
    let proposal = round.is_some_and(Round::is_proposal);
    let show = |id: &str, on: bool| el::<HtmlElement>(id).set_hidden(!on);
    show("design", s.agent_connected() || proposal);
    show("design-form", !thinking && !proposal);
    show("design-scope", !thinking && !proposal);
    let again = if options.is_some() {
        "Ask again"
    } else {
        "Ask"
    };
    set_text("design-ask", again);
    show("design-round", round.is_some());
    set_text("design-note", note);
    if s.agent_connected() {
        let (change, seen) = s.design_scope();
        let plural = if change == 1 { "" } else { "s" };
        set_text(
            "design-scope",
            &format!(
                "{change} part{plural} may change. Asking shares {seen} parts of any date: names, \
                 sizes, positions and dates."
            ),
        );
    }
    let Some(round) = round else { return };
    let asked = if proposal {
        "Your agent proposes a change. Nothing changes until you keep it.".into()
    } else {
        format!("“{}”", round.words())
    };
    set_text("design-words-asked", &asked);
    show("design-thinking", thinking);
    let any = options.is_some_and(|o| !o.is_empty());
    show("design-options", any);
    show("design-keep", round.shown().is_some());
    set_text(
        "design-discard",
        if thinking { "Cancel" } else { "Discard" },
    );
    let facts = match (options, round.shown()) {
        (None, _) => String::new(),
        (Some([]), _) if proposal => {
            "It no longer fits: something it changes is different now. Ask your agent again.".into()
        }
        (Some([]), _) => "Those parts have changed since. Ask again for new options.".into(),
        (Some(_), None) if proposal => {
            "This is the project as it is now. Press the change to see it before you keep it."
                .into()
        }
        (Some(_), None) => "The layout as it is now.".into(),
        (Some(options), Some(i)) => options.get(i).map_or(String::new(), |o| {
            let effects = o.effects().describe();
            match o.detail() {
                "" => effects,
                detail => format!("{effects}. {detail}"),
            }
        }),
    };
    set_text("design-facts", &facts);

    let list = el::<HtmlElement>("design-options");
    let titles: Vec<_> = options
        .unwrap_or_default()
        .iter()
        .map(|o| o.title())
        .collect();
    // Rebuild only for new options, so a button keeps its focus while flipping.
    let key = format!("{} {}", round.id(), titles.join("\n"));
    if list.get_attribute("data-key").as_deref() != Some(&key) {
        list.set_text_content(None);
        append(&list, &[&choice(0, "Now")]);
        for (i, title) in titles.iter().enumerate() {
            append(&list, &[&choice(i + 1, title)]);
        }
        let _ = list.set_attribute("data-key", &key);
    }
    let slot = round.shown().map_or(0, |i| i + 1) as u32;
    let buttons = list.children();
    for button in (0..buttons.length()).filter_map(|i| buttons.item(i)) {
        set_pressed(&button, data_u32(&button, "option") == Some(slot));
    }
}

/// Slot 0 is the layout as it is now.
fn choice(slot: usize, title: &str) -> Element {
    with(
        create("button", "", title),
        &[("type", "button"), ("data-option", &slot.to_string())],
    )
}

/// Send the words. `failed` gets a reason when no option can be shown.
pub fn ask(v: &WebViewer, port: u16, failed: impl Fn(&'static str) + 'static) {
    let field = el::<HtmlInputElement>("design-words");
    let words = field.value();
    if words.trim().is_empty() {
        failed("Say what you'd like to change first.");
        return;
    }
    let Some(request) = v.update(|s| s.request_designs(&words)) else {
        failed("Finish editing first, and pick a part that stands on the day you're viewing.");
        return;
    };
    field.set_value("");
    // Leave the field, so the keys that flip and keep options work.
    let _ = html(field.into()).blur();
    let viewer = v.clone();
    wasm_bindgen_futures::spawn_local(async move {
        let reply = crate::agent::post::<DesignReply>(port, &request, TIME_LIMIT_MS)
            .await
            .ok();
        let waiting = viewer
            .session()
            .designs()
            .is_some_and(|r| r.id() == request.id && r.options().is_none());
        if waiting && !viewer.update(|s| s.receive_designs(request.id, reply)) {
            restore(&request.words);
            failed("No usable options came back. Try saying it another way.");
        }
    });
}

/// Put words that brought nothing back in the field, unless there is something newer.
fn restore(words: &str) {
    let field = el::<HtmlInputElement>("design-words");
    if field.value().is_empty() {
        field.set_value(words);
    }
}

/// A click on one of the card's buttons. False if it isn't one.
pub fn click(v: &WebViewer, button: &Element) -> bool {
    let action = match button.id().as_str() {
        "design-keep" => Action::KeepOption,
        "design-discard" => {
            if let Some(round) = v.session().designs().filter(|r| r.options().is_none()) {
                restore(round.words());
            }
            Action::DiscardOptions
        }
        _ => match data_u32(button, "option") {
            Some(slot) => Action::ShowOption {
                index: (slot as usize).checked_sub(1),
            },
            None => return false,
        },
    };
    report(v.perform(&action));
    true
}
