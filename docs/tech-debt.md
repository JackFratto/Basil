# Tech debt

Known debt, worst first. Add a row when you find debt you aren't fixing now; delete it when it
is paid off. A row says what is wrong, why it matters, and the next step.

| Debt | Why it matters | Next step |
|---|---|---|
| 13 Rust files over 800 lines; the largest are `apps/viewer/tests/browser.rs` (2,770) and `crates/basil-session/src/lib.rs` (2,156) | Big files cost agents context and attract more code | Split by responsibility, starting with `basil-session` (FAC-04) |
| The README mixes the user guide, the architecture and the contributor guide | Agents and readers load far more than they need | Move the architecture and layout into `docs/architecture.md` |
| CI checks aren't required before merging | A red change can still merge | Turn on branch protection for `main` (repository owner) |
| Building parts of the workspace separately (`-p`, wasm and native) builds shared dependencies again with different feature sets | target/ grows by a copy of syn, naga, wgpu-core and others per combination | Workspace-wide feature unification once Cargo stabilizes it, or always build the workspace in xtask |
| The Entities and Sequence panels draw a row for every element | Opening 20,000 elements stalls the page for 1.4 s, of which the engine takes 0.1 s, and clicking one for 0.5 s. With 4,000, as many as real buildings have had so far, it is 0.4 s and 0.15 s | Draw only the rows in view |
| The IFC reader's files have no hash in their names, unlike the viewer's | After an update, a browser could pair a cached old reader with a new page | Put a version in the worker's address before the viewer is hosted for others |
| The desktop viewport copies every frame through the CPU (about 2 ms of upload per redraw on an M2 Pro) | Costs frame time; a zero-copy path needs a gpui patch | See "Desktop (spike)" in the README |
