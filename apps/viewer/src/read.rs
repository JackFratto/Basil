//! Reads an IFC file in a worker, `bin/basil-reader.rs`, so that the view still moves meanwhile.
//! The browser loads the worker for the first file.

use basil_core::{ImportedModel, Timestamp};
use basil_web::Listener;
use js_sys::{Array, Uint8Array};
use wasm_bindgen::{JsCast, JsValue};
use web_sys::{File, MessageEvent, Worker};

/// Trunk writes this next to the page.
const WORKER: &str = "./basil-reader_loader.js";

pub enum Answer {
    Progress { done: f64, total: f64 },
    Model(ImportedModel),
    Failed(String),
}

/// A file being read. Dropping it stops the worker, however far it is.
pub struct Reader {
    worker: Worker,
    _listeners: [Listener; 2],
}

impl Reader {
    /// Read `file`, with its elements installed at `installed`. `answer` is called as it goes,
    /// and last with the model or the reason there is none.
    pub fn start(
        file: File,
        installed: Timestamp,
        answer: impl Fn(Answer) + Clone + 'static,
    ) -> Result<Reader, JsValue> {
        let worker = Worker::new(WORKER)?;
        let (to, stopped) = (worker.clone(), answer.clone());
        let messages =
            Listener::typed(
                &worker,
                "message",
                None,
                move |e: MessageEvent| match understand(&e.data()) {
                    Some(said) => answer(said),
                    // It listens now, and misses what was sent before.
                    None => {
                        let request = Array::of2(&file, &(installed.0 as f64).into());
                        if to.post_message(&request).is_err() {
                            answer(Answer::Failed("The browser could not read the file".into()));
                        }
                    }
                },
            );
        let errors = Listener::new(&worker, "error", None, move |_| {
            stopped(Answer::Failed(
                "The reader stopped. The file may be damaged or too large".into(),
            ));
        });
        Ok(Reader {
            worker,
            _listeners: [messages, errors],
        })
    }
}

impl Drop for Reader {
    fn drop(&mut self) {
        self.worker.terminate();
    }
}

/// What the worker says, or nothing if it is only ready.
fn understand(message: &JsValue) -> Option<Answer> {
    let [kind, first, second] = [0, 1, 2].map(|i| message.unchecked_ref::<Array>().get(i));
    Some(match kind.as_string().as_deref() {
        Some("ready") => return None,
        Some("progress") => Answer::Progress {
            done: first.as_f64().unwrap_or_default(),
            total: second.as_f64().unwrap_or_default(),
        },
        Some("model") => serde_json::from_slice(&Uint8Array::new(&first).to_vec())
            .map_or_else(|e| Answer::Failed(e.to_string()), Answer::Model),
        _ => Answer::Failed(first.as_string().unwrap_or_default()),
    })
}
