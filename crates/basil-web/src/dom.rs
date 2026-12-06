use wasm_bindgen::JsCast;
use wasm_bindgen::closure::Closure;
use web_sys::{AddEventListenerOptions, Event, EventTarget};

/// A DOM event listener that is removed when dropped.
pub struct Listener {
    target: EventTarget,
    kind: &'static str,
    callback: Closure<dyn FnMut(Event)>,
}

impl Listener {
    /// Listen for `kind` on `target`. `passive: Some(false)` allows `preventDefault()` on
    /// events (like `wheel`) that browsers otherwise treat as passive.
    pub fn new(
        target: &EventTarget,
        kind: &'static str,
        passive: Option<bool>,
        handler: impl FnMut(Event) + 'static,
    ) -> Listener {
        let callback = Closure::<dyn FnMut(Event)>::new(handler);
        let options = AddEventListenerOptions::new();
        if let Some(p) = passive {
            options.set_passive(p);
        }
        target
            .add_event_listener_with_callback_and_add_event_listener_options(
                kind,
                callback.as_ref().unchecked_ref(),
                &options,
            )
            .expect("addEventListener never throws for a valid callback");
        Listener {
            target: target.clone(),
            kind,
            callback,
        }
    }

    /// Like [`Listener::new`], with the event downcast to a concrete type (events of any other
    /// type are ignored).
    pub fn typed<E: JsCast + 'static>(
        target: &EventTarget,
        kind: &'static str,
        passive: Option<bool>,
        mut handler: impl FnMut(E) + 'static,
    ) -> Listener {
        Listener::new(target, kind, passive, move |e: Event| {
            if let Ok(e) = e.dyn_into::<E>() {
                handler(e);
            }
        })
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        let _ = self
            .target
            .remove_event_listener_with_callback(self.kind, self.callback.as_ref().unchecked_ref());
    }
}
