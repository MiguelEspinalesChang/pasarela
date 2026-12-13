# Pasarela — Mascot interface integration

Objective: plan the interface refresh and integrate the four existing mascot poses; design reference: [MASCOT-UI-DESIGN.md](../MASCOT-UI-DESIGN.md).
Branch at planning: `feat/initial-app` · Delivery: ask-on-risk · Runner: `npm run build`; manual Tauri checks · Status: planned, not implemented.

## Specs

- **S1 — Interface refresh.** User: "genial agrega el md ./odd/tasks para los cambios de la interface y agregar la mascota". Prepare an actionable task plan here; this request does not start UI implementation. Proposed implementation: retain the minimal single-window layout, blue accent and system light/dark themes, adding a compact companion area without displacing files or controls.
- **S2 — Welcome, connection and sharing poses.** User: "has las imagenes para la vienvenida del app. y cuando este creando la coneccion y compartiendo archivos." Use the existing PNG assets and actual app state. The corrected connection direction is: "has que saparela este conetando el cabe a un servidor en ves de conectar 2 cables." The server is artwork, not expanded device support.
- **S3 — Error pose.** User: "has una ultima para cuando hay algun error en el app". Show the existing error illustration alongside the real error and recovery controls; do not replace diagnostics or imply data loss.
- **S4 — App icon.** User: "y crea el icono del app". The master and desktop icon formats already exist. Verify the icon in a rebuilt native app; do not regenerate approved artwork unnecessarily.
- **S5 — SVG guidance.** User: "agrega un MD de como implemetar los svg de la mascota en odd." The design guide already contains this guidance. Initial integration uses the available PNGs; actual editable SVG redraws remain a separate follow-up and are not a prerequisite for this plan.

### Available files and proposed mapping

| App condition | Existing image | Integration intent |
| --- | --- | --- |
| `stopped`, empty file list | `public/mascot/pasarela-welcome.png` | Larger welcome beside the empty-state prompt. |
| `stopped`, files selected | Same welcome image | Compact companion; keep the file list prominent. |
| `starting` or `waiting` | `public/mascot/pasarela-connecting.png` | Server-connection pose; retain accurate connection text. |
| `connected` | Welcome image | Compact; do not imply a transfer has started. |
| `transferring` | `public/mascot/pasarela-sharing.png` | Sharing pose with real bytes and speed. |
| `error` | `public/mascot/pasarela-error.png` | Compact; preserve error text, log and Retry. |

Environment failures may use the error image beside the existing dependency
banner. Do not promote every recoverable adapter error to a stopped server:
preserve the real lifecycle and keep Stop usable while running.

Icon master: `assets/branding/pasarela-app-icon.png`. Desktop formats already
replace the seven existing files under `src-tauri/icons`; the existing bundle
configuration references them. UI text remains English.

### Existing behavior to preserve

- Keep `pick_paths`, the mixed file/folder picker, drag/drop and recursive folders.
- Keep file removal, Clear and the file-list lock while the server runs.
- Preserve Start eligibility, Stop availability, device warnings and reconnect.
- Preserve real transfer traffic; do not add installation percentages or ETA.
- Preserve dependency diagnostics, copyable commands and the collapsible log.
- Do not alter Rust/Python, IPC contracts, permissions, dependencies or USB behavior.

## Tasks

| ID | Specs | Work unit and expected result | Route | Status | Evidence / commit |
| --- | --- | --- | --- | --- | --- |
| T1 | S1, S2 | Companion card (mascot + title + helper + device chips), file summary, extension badges, sending bar, stat blocks, notice tones, focus rings, reduced motion, small-window sizing. | inline | done | WebKit renders (mocked Tauri API): empty, ready, busy (dark), waiting, transferring, error, env failure, 560×480. Layout overlap with env banner found and fixed. |
| T2 | S2, S3 | `src/mascot.ts` `selectCompanion` from real state; image `src` swapped only on pose change; missing-image fallback hides the art and keeps text. | inline | done | RED (module missing) → GREEN: `npm run test:ui` 10/10. |
| T3 | S1–S3 | Decorative `alt=""`/`aria-hidden`, labelled remove buttons, `role=status/alert`, light/dark, small window. | inline | done (rendered); keyboard pass pending manual check | Renders above. |
| T4 | S1–S3, S5 | `npm run build` OK; four PNGs in `dist/mascot`; originals kept in `assets/mascot/`, 480×720 copies in `public/mascot` (7 MB → 1.5 MB). | inline | done | Python 26/26, UI 10/10. |
| T5 | S4 | Rebuild native app and inspect icon in Finder/Dock. | inline | pending (native build not run; needs user go-ahead) | |

Routes are provisional for later implementation: the current action is passive
documentation only. Reassess actual shared-code risk before source edits; use an
independent verifier if a named high-risk item applies. No implementation branch,
work-unit commits or source changes are created by this planning request.

### Verification for implementation

1. Inspect the current runner before adding tests. For a deterministic runnable
   pose-selector test, observe RED before changing behavior, then GREEN. If no
   suitable runner exists, document that limitation rather than inventing proof
   or adding a dependency without considering its scope.
2. Cover every row in the state table through the rendered UI, including return
   from transfer/error to the actual next state. Check that progress updates do
   not repeatedly replace or reload the image.
3. Exercise empty/populated lists, files and folders, removal/Clear, running
   locks, Start/Stop and missing-image fallback. Confirm that ordinary transfers
   are not changed by decorative rendering.
4. Run `npm run build` after integration and confirm the four assets in
   `dist/mascot`. This checks the frontend, not the native app or USB hardware.
5. Manually check the minimum supported window size, both themes, keyboard
   navigation and reduced-motion preference. Inspect image edges on both surfaces.
6. When native/hardware checks can run, record the exact command and outcome:
   dependency banner, busy/wrong-mode device, waiting, connection, sharing,
   disconnect/reconnect and error recovery. Record unavailable hardware honestly.
7. Run the existing native build command for T5, then inspect the resulting app
   icon in Finder/Dock. Keep native build success separate from visual verification.

Close each task only after observing its result. Record failed, skipped or
pending checks and the eventual commit identity here; do not mark this plan as
implemented merely because the artwork is present.

## Log

- **L1 — 2026-12-12, user request (verbatim):** "genial agrega el md ./odd/tasks para los cambios de la interface y agregar la mascota"
- **L2 — 2026-12-12, baseline:** Four mascot PNGs and the generated app icon already exist. `odd/MASCOT-UI-DESIGN.md` documents the proposed redesign. No live mascot UI integration has been performed in this work.
- **L3 — 2026-12-12, scope:** Created this task plan only. Existing `odd/tasks/pasarela.md`, source files, icons and user changes are preserved. Future editable SVGs are not represented as existing assets.
- **L4 — 2026-12-12, memory:** Engram mirror pending because prior project writes were rejected with `unknown_project`; the local Markdown is the source of truth.
- **L5 — 2026-12-12, user (verbatim):** "puedes lee el MD de ./odd/tasks/mascot-interface.md para agregar a la mascota del proyecto y agrega mas cambios para modificar la interface de front."
- **L6 — 2026-12-12, implementation:** T1–T4 done (see table). Offscreen WebKit renders freeze CSS transitions at native defaults (gray buttons, black borders); confirmed as a render artifact by disabling transitions, not an app bug.
