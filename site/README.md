# BorrowMap website

Static source for the BorrowMap website at <https://borrowmap.sh/>. It has no build step and no runtime dependencies: two HTML pages, one stylesheet, one script and self-hosted fonts.

## Preview

```sh
cd site
python3 -m http.server 8000 --bind 127.0.0.1
```

Open <http://127.0.0.1:8000/>. Paths are absolute (`/assets/...`), so serve the `site` directory as the web root rather than opening `index.html` from disk. `http.server` does not send the headers in `_headers`; test the Content Security Policy with a server that does.

## Deployment

The Cloudflare Worker `borrowmap-website` serves this directory at <https://borrowmap.sh/> as static assets and runs no script. `wrangler.jsonc` holds its configuration:

- A path that matches no file gets `404.html` with status 404.
- Cloudflare applies `_headers` to every response, the 404 page included.
- The Worker answers only on borrowmap.sh. Its workers.dev address and preview URLs are disabled.
- `.assetsignore` keeps this README, the `tools` directory and the deployment files out of the upload.

To deploy a change, sign in to the Cloudflare account that owns borrowmap.sh with `npx wrangler login`, then run `npx wrangler deploy` in this directory.

Browsers keep `assets/site.css` and `assets/site.js` for an hour and the fonts for a year, as `_headers` sets, and link previews cache `og.png` by its URL. The pages therefore request those three files with a version query (`?v=2`). After changing one of them, raise the number in `index.html` and `404.html`. Give a changed font a new file name.

Two settings belong to the borrowmap.sh zone rather than to this directory. Always Use HTTPS redirects plain HTTP to HTTPS. Web Analytics is off, because the Content Security Policy blocks the script that Cloudflare injects for it.

## Design

Every section is a module of one device: a body with screws, a pixel display, keys and printed labels. The display uses VT323 at an advance of 0.4 em, so a row of 38 characters fills its screen at any width (`.lcd` sizes its font from the container width). VT323 has no ✓, ✗, arrows, box-drawing bar or braille spinner, so `assets/fonts/display-symbols.woff2` draws those glyphs on VT323's pixel grid. `tools/display-symbols.py` generates that font:

```sh
python3 site/tools/display-symbols.py
```

It needs the `fonttools` and `brotli` Python packages.

The modules work without JavaScript: each one then shows its recorded end state, the keys stay disabled and the trial bench shows a results table. With JavaScript:

| Module | Controls |
| --- | --- |
| Hero device | RUN, →, S, U, Q, C and ENTER replay the terminal UI on the `greeting` project. With a key focused, the letters and → work as shortcuts. The replay starts by itself once the device is in view, except with reduced motion. |
| 01 Trial bench | A radio group of four candidates. Each pick shows the edited source, the `cargo check` result, the program output and the report's cost, class, permission and rank. |
| 02 Sequencer | PLAY replays the six `cargo check` runs from the report's trace at a quarter of their recorded speed. |
| 04 Pad bank | A 4 × 4 radio grid. Arrow keys move by row and column. |
| 05 JSON report | A radio group of exit statuses. Each one shows its recorded output from a `<template>`. |
| 06 Install | Copy keys for each command block. Blocks that scroll sideways get a tab stop. |

## Sources for the data

Every display reproduces real output from `cargo-borrowmap` 0.5.0 (PR #5 head `807d1a8`) with rustc 1.100.1, abridged where the page says so.

| Module | Source |
| --- | --- |
| Hero device | The terminal UI on the `greeting` practice project (`python3 cli/tutorial.py`), rewrapped from recorded sessions to 38 columns |
| 01 Trial bench | `cases[0].fixes[*]` of `cargo borrowmap --json` in `greeting`. Program output and the E0308 error come from `cargo run` and `cargo check` on a copy with each edit applied |
| 02 Sequencer | `trace` of the same report |
| 04 Pad bank | The first error that `cargo check` reports in each of the 16 practice projects named on the pads |
| 05 JSON report | Exit 0: `greeting` with fix 1 applied. Exit 1: `greeting`. Exit 2: `--features nope` on the fixed project. Exit 3: a project whose only error is `let count: u32 = "3";`. Exit 130 shows no output |

The data lives in `assets/site.js` (hero screens, candidates, pads) and in `index.html` (sequencer rows, report templates).

## Structure

| Path | Contents |
| --- | --- |
| `index.html` | The page. |
| `404.html` | The page for paths that match no file. It carries `noindex`, because `/404` serves it with status 200. |
| `assets/site.css` | Cascade layers: tokens, reset, base, layout, components, sections, utilities. Then reduced motion, forced colors and print. |
| `assets/site.js` | The module controls listed above, plus section highlighting in the header. It builds displays from text nodes and never assigns HTML strings. |
| `assets/fonts/` | Archivo (variable width and weight, Latin subset), Space Mono, VT323 and the display symbols, with the SIL Open Font License 1.1 texts. |
| `tools/display-symbols.py` | Generates `assets/fonts/display-symbols.woff2`. Not deployed. |
| `favicon.svg`, `favicon-32.png`, `apple-touch-icon.png`, `og.png` | Icons and the social preview image. |
| `_headers` | Content Security Policy, the other security headers and cache lifetimes. |
| `wrangler.jsonc` | Configuration of the `borrowmap-website` Worker. |
| `.assetsignore` | Files that `wrangler deploy` does not upload. |

The page uses no inline scripts or `style` attributes, so it runs under the policy in `_headers` without `unsafe-inline`. Scripts change geometry only through SVG attributes and the CSSOM.

## Open items

- The install steps clone the private repository, and the documentation links point into it, so both work only for people with access to it. Replace them when a public install method exists.
- The copy describes the three-step terminal flow from PR #5 (Check, Choose, Save). Recheck the screens, key bindings and commands in `cli/src/words.rs` and `cli/src/tui/` if that flow changes before it merges.

## Checks before a change

- 320, 390, 768, 1024, 1280, 1440 and 2560 px wide. The page never scrolls sideways, and no display row runs past 38 columns.
- `prefers-reduced-motion: reduce`: the hero shows the first fix without replaying, the sequencer and the bench show end states, and no light blinks.
- Every control by mouse and by keyboard: Tab order, arrow keys in the radio groups, Home and End, and the hero shortcuts.
- JavaScript disabled, forced colors, and print (one column, light screens).
- The Nu HTML Checker reports no errors. `html-validate` reports none with `prefer-native-element` and `long-title` turned off: the pickers are buttons with the ARIA radio role on purpose, and the page title runs past 70 characters.
- axe-core reports no violations, and all text meets WCAG AA contrast.
- Chromium, Firefox and WebKit render the same layout.
- After a deploy, every file at <https://borrowmap.sh/> matches the commit, and the browser console stays empty.
