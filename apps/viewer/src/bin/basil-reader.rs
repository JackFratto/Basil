//! Reads IFC files in a Web Worker, so that the page stays smooth meanwhile. `read.rs` in the
//! viewer starts it, and stops it to cancel.
//!
//! It says "ready" once it listens. Then it takes one `[File, install time]`, and answers with
//! `["progress", done, total]` as it goes, and with `["model", bytes]` or `["error", reason]` at
//! the end.

#[cfg(target_arch = "wasm32")]
mod worker {
    use basil_core::Timestamp;
    use js_sys::{Array, Uint8Array};
    use wasm_bindgen::prelude::*;
    use web_sys::{Blob, DedicatedWorkerGlobalScope, FileReaderSync, MessageEvent};

    /// Milliseconds between two reports of progress.
    const PAUSE: f64 = 100.0;

    fn scope() -> DedicatedWorkerGlobalScope {
        js_sys::global().unchecked_into()
    }

    pub fn listen() -> Result<(), JsValue> {
        let read =
            Closure::<dyn Fn(MessageEvent) -> Result<(), JsValue>>::new(|e: MessageEvent| {
                let request: Array = e.data().dyn_into()?;
                let installed = request.get(1).as_f64().unwrap_or_default();
                let answer = match read(&request.get(0).dyn_into()?, Timestamp(installed as i64)) {
                    Ok(bytes) => {
                        let bytes = Uint8Array::from(bytes.as_slice());
                        let answer = Array::of2(&"model".into(), &bytes);
                        // Handed over, not copied.
                        return scope()
                            .post_message_with_transfer(&answer, &Array::of1(&bytes.buffer()));
                    }
                    Err(reason) => Array::of2(&"error".into(), &reason.into()),
                };
                scope().post_message(&answer)
            });
        scope().set_onmessage(Some(read.as_ref().unchecked_ref()));
        // It listens until the page stops the worker.
        read.forget();
        scope().post_message(&Array::of1(&"ready".into()))
    }

    fn read(file: &Blob, installed: Timestamp) -> Result<Vec<u8>, String> {
        let bytes = FileReaderSync::new()
            .and_then(|reader| reader.read_as_array_buffer(file))
            .map(|buffer| Uint8Array::new(&buffer).to_vec())
            .map_err(|_| "The browser could not read the file")?;
        let mut reported = js_sys::Date::now();
        let model = basil_ifc::import_with_progress(&bytes, installed, |done, total| {
            let now = js_sys::Date::now();
            if now - reported >= PAUSE {
                reported = now;
                let progress = Array::of3(&"progress".into(), &done.into(), &total.into());
                // A report that is lost doesn't matter: the next one says more.
                let _ = scope().post_message(&progress);
            }
        })
        .map_err(|e| e.to_string())?;
        serde_json::to_vec(&model).map_err(|e| e.to_string())
    }
}

#[cfg(target_arch = "wasm32")]
fn main() -> Result<(), wasm_bindgen::JsValue> {
    console_error_panic_hook::set_once();
    worker::listen()
}

#[cfg(not(target_arch = "wasm32"))]
fn main() {}
