# BorrowMap website

Static source for the BorrowMap website. It has no build step and no runtime dependencies: HTML, one stylesheet, two scripts and self-hosted fonts.

## Preview

```sh
cd site
python3 -m http.server 8000 --bind 127.0.0.1
```

Open <http://127.0.0.1:8000/>. Paths are absolute (`/assets/...`), so serve the `site` directory as the web root rather than opening `index.html` from disk.

## Status

The site is a private preview and is not deployed.

- `index.html`, `404.html` and `_headers` set `noindex, nofollow`. Remove the `robots` meta tags and the `X-Robots-Tag` header at release.
- The install steps clone the private repository. Replace them when a public install method exists.
- The copy describes the three-step terminal flow from PR #5 (Check, Choose, Save). Recheck the key bindings, labels and commands in `cli/src/words.rs` and `cli/src/tui/` if that flow changes before it merges.

## Sources for the figures

Every figure reproduces real output from `cargo-borrowmap` 0.5.0 (PR #5 head `807d1a8`) with rustc 1.100.1, abridged where the caption says so.

| Figure | Source |
| --- | --- |
| Fig. 1, Fig. 5, Fig. 8 | `cargo borrowmap --json` in the `greeting` practice project (`python3 cli/tutorial.py`) |
| Fig. 2 | The Choose step for the same project, re-typeset from an 88-column terminal |
| Fig. 6 | `cargo borrowmap --verify-tests --plain` in the `order` practice project |
| Fig. 7 | `cargo borrowmap audit --plain` in the `audit` practice library |
| Fig. 9 | `docs/Review-0.4.md` and `bench/results/0.4.0/` |

The interactive states of Fig. 1 are defined in `assets/site.js` (`STATES`). Each value there comes from `cases[0].fixes[*]` of that report.

## Structure

| Path | Contents |
| --- | --- |
| `index.html` | The page. Without JavaScript, Fig. 1 shows the baseline state without the move wire, and the theme follows the system setting. |
| `assets/site.css` | Cascade layers: tokens, reset, base, layout, components, figures, sections, utilities. |
| `assets/theme.js` | Applies a saved light or dark choice before first paint. |
| `assets/site.js` | Theme toggle, section menu, copy buttons with a status announcement, section highlighting, tab stops for blocks that scroll sideways, Fig. 1 states and the measurement reveal. |
| `assets/fonts/` | Instrument Sans and Fragment Mono, Latin subsets, with their SIL Open Font License 1.1 texts. |
| `_headers` | Content Security Policy and caching for hosts that read this format. |

The page uses no inline scripts or `style` attributes, so it runs under the policy in `_headers` without `unsafe-inline`. Geometry that depends on data is expressed with `data-*` attributes and matching CSS rules.

## Checks before a change

- Light and dark themes at 320, 390, 768, 1024, 1280 and 1440 px wide. The page never scrolls sideways; wide terminal output scrolls inside its figure and then gets a tab stop.
- `prefers-reduced-motion: reduce` disables the lane transitions, the wire animation and the meter reveal.
- Every Fig. 1 state, by mouse and by keyboard (arrow keys, Home, End). The wire label clears the wire and the boxes; below 768 px it runs along the vertical part of the wire.
- Forced colors, where Fig. 1 keeps its outlined boxes and dashed lines, and print, which uses one column and shows the meters filled.
- The Nu HTML Checker reports no errors. `html-validate` reports none with `prefer-native-element` and `long-title` turned off: the meter tables use ARIA table roles on purpose, and the page title runs past 70 characters.
- axe-core reports no violations in either theme, and all text meets WCAG AA contrast.
- Chromium, Firefox and WebKit render the same layout.
