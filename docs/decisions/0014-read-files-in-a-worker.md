# 0014. Read files from other tools in a worker

- Status: Proposed
- Date: 2026-12-24

## Context

Reading a real IFC file takes up to 1.7 s in Chrome (74 MB), and longer on a slower computer. On
the page, that would freeze the view with no way to cancel. The code that reads it is a larger
download than the viewer, and a file that makes it run out of memory would take the page and any
unsaved work with it.

## Decision

A second Rust program, `apps/viewer/src/bin/basil-reader.rs`, reads the file in a Web Worker.
Trunk builds it and writes its loader, so there is no JavaScript of ours (ADR 0005).

- The page sends the file and the day to install its elements on. The worker reports its progress,
  and answers with an `ImportedModel` as JSON, each shape once (ADR 0013), or with a reason.
- To cancel, the page stops the worker. If the worker crashes, the page says the file couldn't be
  read, and the next file gets a new worker.
- The open project changes only once a whole model is there, in one step.
- The worker knows IFC, and the page doesn't. A reader for another format, such as glTF, gives the
  same `ImportedModel`.

The alternatives were small batches on the page, where one slow part still stalls it and a crash
loses the project, and a converter outside the browser, where files leave it or people install
something.

## Consequences

- The reader is 4.2 MB (1.6 MB compressed). The browser downloads it for the first IFC file only.
  The viewer stays at 3.2 MB (1.3 MB compressed).
- Measured in Chrome on a Ryzen 7 9700X, from picking the file to the finished view:

  | File | Size | Elements | Time | Longest stall |
  |---|---|---|---|---|
  | Office, ArchiCAD 22 | 12 MB | 2,243 | 1.5 s | 0.2 s |
  | Clinic, Revit | 13 MB | 2,855 | 1.1 s | 0.3 s |
  | Clinic HVAC, Revit | 27 MB | 3,967 | 1.5 s | 0.4 s |
  | House, ArchiCAD 25 | 74 MB | 3,614 | 3.0 s | 0.5 s |
  | Generated walls, each of its own length | 3 MB | 5,000 | 0.5 s | 0.3 s |
  | Generated walls | 20 MB | 20,000 | 2.1 s | 1.4 s |

  The stall comes at the end, when the page takes in the model and lists its elements. The page's
  process used up to 0.5 GB for the house and 0.3 GB for the clinic.
- The viewer depends on `basil-ifc`, for the worker only.
- The worker's files have fixed names, without the hash that Trunk gives the viewer's.

It can be reversed: `basil_ifc::import` is a function on bytes, and can be called on the page.
