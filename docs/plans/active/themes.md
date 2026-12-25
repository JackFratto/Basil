# Themes

- Status: Draft (implemented at Jack's request on 2026-12-19; awaiting approval and review)
- Owner: Jack
- Epic: none. A request: a pure white background, and light and dark modes chosen in settings.
  SHARE (phones, a link for clients) benefits from a theme that follows the system.
- Links: [README: Themes](../../../README.md)

## Goal

The drawing is on pure white by default, and one setting switches the whole app between Light,
Dark and Paper (the old natural sheet), or follows the computer. Done when:

- `ren_001_empty_frame_is_blank_paper` holds for every theme: Light and Dark exactly their sheet,
  Paper within its grain. `themes_draw_on_their_own_sheet`: each theme's ink reads on its sheet
  in every mode, and faces keep their colors on the dark one.
- `ink_reads_on_every_sheet` (unit): ink and selection at 7:1 contrast or more on every sheet,
  wireframe and annotations at 4.5:1.
- `themes_switch_every_color_the_session_draws` (session): `Action::SetTheme` changes the frame's
  palette, dimensions and halos included.
- `settings_switch_the_theme_and_remember_it` (browser): white at first; File → Settings →
  Theme… → Dark turns the drawing and the page dark; a reload remembers it; System follows `prefers-color-scheme`.

REN-001's wording is unchanged; its test now checks it for every theme.

## Research

- The paper color was one constant (`PAPER_COLOR`) passed as `FrameOptions::background`, but ink,
  wireframe, selection and annotation colors were separate constants, and the shader hard-coded
  its ink. Washes were multiplied into the paper, which would make every face nearly black on a
  dark sheet.
- The viewer's CSS had a few variables but about 77 hard-coded light colors, mostly a handful of
  base RGB values at different opacities.
- Options: a background setting only (the request's first half, but no dark mode); CSS
  `prefers-color-scheme` only (the drawing wouldn't follow); or one theme type that drives both.
  The last is the standardized way: one `Theme` in `basil-render`, a session setting and action
  for every host, and `data-theme` for the page.

## Steps

1. `basil_render::Theme` and `Palette` (`crates/basil-render/src/theme.rs`). `FrameOptions` and
   `FrameData` carry a palette instead of a background; the loose color constants go. Shader:
   ink and a pigment base become uniforms, grain gets a strength. Test: the render tests above.
2. Session: `Session::theme` / `set_theme`, `Action::SetTheme`; dimensions, previews and every
   halo take the palette's colors (`basil_core::sketch::Inked::on`). Test: the session test.
3. Viewer: theme variables in `style.css` (`:root`, `[data-theme="paper"]`,
   `[data-theme="dark"]`), Settings in the File menu (not a gear in the display bar: with File
   and Agent there too, the bar has to fit one row on a 1280 px laptop),
   `apps/viewer/src/theme.rs` (saved choice, System).
   Test: the browser test.
4. README and `types.d.ts`.

## Risks and open questions

- Element type glyphs and system colors are picked to read on a light panel; a few are dim on the
  dark one. A per-theme variant would fix it.
- The desktop app draws in the session's theme (white by default) but its own chrome stays
  light, and it has no theme setting yet.
- The page shows its light styling for a moment before the wasm sets `data-theme`, so a dark
  choice flashes light on load. Fixing it needs the choice in the HTML before the app starts.
