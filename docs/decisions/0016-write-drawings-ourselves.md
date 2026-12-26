# 0016. Write drawings ourselves

- Status: Accepted
- Date: 2026-12-25

## Context

Phase drawings ([plan](../plans/active/phase-drawings.md)) leave Basil as files other people open: a
PDF to issue, a DXF for CAD and a picture on screen. The same set has to come out of the browser
and out of `basil mcp`, which has no browser. The options:

| | What it gives | Why not |
|---|---|---|
| The browser's print dialog | A PDF for free | An agent has no browser. Margins, scale and page size are up to the person and the printer, and a plan that isn't to scale is wrong |
| A PDF crate, such as `pdf-writer` or `printpdf` | A tested file structure | It covers one of three formats. We would still describe the page and draw it twice more. What it saves us is the objects and the cross-reference table, about 150 lines |
| A document engine, such as Typst | Layout, fonts, PDF and SVG | Several megabytes of WebAssembly for a page made of lines and short text. No DXF |
| Our own page and writers | One description, three formats, the same file everywhere | We own the bugs in the writers |

## Decision

- **A sheet is described once**, as lines, shapes, text and pictures in millimeters on paper
  (`drawings::page::Page`). Small writers turn that into SVG and PDF, so the PDF is what the
  preview shows.
- **The PDF uses Helvetica**, one of the fonts every reader supplies, so no font is embedded.
  It has the letters of Western Europe only. The checks say so when a name needs others.
- **The DXF is written from the plan, not from the page**, at the model's coordinates in meters,
  one layer per type of element and status. It is version R12, which CAD programs have read for
  decades.
- **`miniz_oxide` compresses the PDF.** It was already in the dependency tree. It is the only
  library the drawings add.

## Consequences

- The same project gives the same bytes in the browser, in a test and from an agent.
- Tests check the PDF's table of objects and that text from a model can't end a string or a
  record early. They read the files back with our own code. Opening them in AutoCAD, Revit and
  Acrobat is still a job for a person.
- Text needs its width measured with Helvetica's published widths, which are in the code.
- **To reverse it:** the writers take a `Page` and return bytes, so a crate can replace one
  without touching the sheets. To support more alphabets, embed a font in `pdf.rs`.
