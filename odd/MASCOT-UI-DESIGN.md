# Pasarela — Mascot and interface design

The approved visual direction is a cheerful anime chibi maid with navy hair,
blue eyes, cobalt ribbons and a bridge brooch. Four PNG illustrations are
available locally. This document proposes the UI integration; it does not mean
the interface has already been changed.

## Available assets

| Use | Project file | Runtime URL |
| --- | --- | --- |
| Welcome / empty file list | `public/mascot/pasarela-welcome.png` | `/mascot/pasarela-welcome.png` |
| Starting / waiting for USB | `public/mascot/pasarela-connecting.png` | `/mascot/pasarela-connecting.png` |
| Sending file data | `public/mascot/pasarela-sharing.png` | `/mascot/pasarela-sharing.png` |
| App error | `public/mascot/pasarela-error.png` | `/mascot/pasarela-error.png` |
| Browse SD, before connecting (MTP) | `public/mascot/pasarela-browse-connect.png` | `/mascot/pasarela-browse-connect.png` |
| Browse SD, browsing (MTP) | `public/mascot/pasarela-browse-explore.png` | `/mascot/pasarela-browse-explore.png` |

All four files are 1024 × 1536 PNGs with an alpha channel. They are static
illustrations, not SVGs or animations. Keep them local; no remote image service
is required. The mascot-based application icon is also available (see below).

## Visual direction

- Retain the existing accent token `#2563eb`, system font and light/dark themes.
- Keep the navy bob, curved hair tuft, blue eyes, headband and bridge brooch
  consistent across future artwork.
- Use the mascot as a companion, not as the main control or status indicator.
- Preserve neutral surfaces, readable text and the existing semantic status
  colors. Do not turn every panel blue.

## Proposed window layout

1. **Header:** retain Pasarela, its USB file bridge subtitle and the status pill.
2. **Companion area:** add one compact illustration alongside a short heading
   and helper text. Avoid a blocking onboarding screen or extra setup steps.
3. **Work area:** preserve the consoles panel, drop zone, file list and visible
   `Add files or folders…` action. Files remain the main focus.
4. **Footer:** keep speed, bytes sent and Start/Stop available. Keep the
   environment banner and expandable log intact.

Suggested desktop proportions: a 120–160 px-wide illustration beside the helper
text. In the empty drop zone, welcome artwork may grow to 180 px wide if space
allows. On short or narrow windows, reduce it to 80–96 px or hide it before
compressing controls. These are design targets, not changes to window limits.

## State-to-artwork mapping

Use the existing `ServerStatus` and file list in `src/main.ts` and `src/types.ts`.
Artwork must follow real state, never timers that pretend a connection worked.

| Existing state | Artwork | Proposed English copy |
| --- | --- | --- |
| `stopped`, no files | Welcome, larger | `Welcome to Pasarela` / `Add files or folders to get started.` |
| `stopped`, files selected | Welcome, compact | `Ready when you are` / `Start sharing when your files are ready.` |
| `starting` | Connecting | `Starting…` / `Preparing the USB file bridge.` |
| `waiting` | Connecting | `Waiting for console` / `Connect via USB-C and open DBIbackend.` |
| `connected` | Welcome, compact | `Connected` / `Waiting for the console to request files.` |
| `transferring` | Sharing | `Sending files…` / `Keep your console connected.` |
| `error` | Error, compact | `Something went wrong` / Keep the real error, diagnostics and Retry action prominent. |

The error pose has a mildly concerned expression and an amber warning sign.
Its color is decorative: retain the existing red error status and readable
diagnostics. Do not let the artwork replace the real message, cover Retry or
suggest that data was lost. For environment failures, it may accompany the
existing dependency banner without hiding installation commands. An error
event alone must not override the actual server state or disable Stop.

The connecting drawing shows Pasarela inserting one USB-C cable into the front
port of a compact server tower. It replaces the original two-plug pose at the
user's request. The server is a visual metaphor, not a new supported device or
a wiring diagram; Pasarela still serves a DBI console over USB.
Preserve the existing device states `ready`, `busy` and `wrong_mode`; the
mascot must not imply that every attached console is usable.

### Behavior that must not change

- Preserve `pick_paths` and the single mixed file/folder picker.
- Keep the file list locked while the server runs.
- Keep Start disabled when files or a valid environment are missing.
- Keep Stop available while running and retain reconnect behavior.
- Show actual traffic and activity, not installation percentages, ETA or
  invented success. `range_done` does not prove a whole installation finished.
- Do not change Python/Rust contracts, USB handling or event ordering for art.

## Integration plan

The implementation surface is `index.html`, `src/main.ts` and `src/styles.css`.
No frontend framework or animation dependency is needed.

1. Add one companion container with an image and separate heading/helper text.
   Do not place interactive controls inside the artwork.
2. Select the image URL using the table above inside the current rendering flow.
   Update its source only when the selected pose changes; do not recreate it on
   every progress event. Preserve the current render throttling.
3. Give the image explicit dimensions, `object-fit: contain` and no pointer
   interception. Keep the full illustration visible rather than cropping heads
   or shoes. Do not load all four poses repeatedly.
4. Keep status and errors as accessible HTML text. If the image merely repeats
   that text, use `alt=""` and `aria-hidden="true"`. Avoid announcing progress
   changes ten times per second through a live region.
5. Keep the artwork static initially. Any later floating or transition effect
   must respect `prefers-reduced-motion` and must not communicate progress.
6. If an image fails to load, retain the helper text, layout and all controls.

## Future SVG versions

PNG is usable now. For true editable SVG, redraw the approved design as paths;
renaming a PNG or embedding it in an SVG wrapper is not vectorization.

- Create sibling files such as `public/mascot/pasarela-welcome.svg` without
  deleting the PNG originals. Keep the same pose names and aspect ratio.
- Use a consistent `viewBox` and separate groups for hair, face, outfit and
  props. Simplify tiny details for the intended display size.
- Remove scripts, event handlers, external URLs and editor metadata. Do not
  embed raster data or rely on fonts for the bridge emblem.
- Prefer static external SVG images for the first integration. Inline SVG is
  only necessary if individual parts later need controlled animation.
- Compare each vector drawing with its PNG reference on both theme surfaces
  before switching the URL. Do not claim SVG assets exist until they are made.

## Application icon

The icon uses a close-up of Pasarela's face, headband and bridge brooch on a
cobalt rounded-square tile. The exterior is transparent. It was generated with
the built-in image tool using the approved mascot as the identity reference.

- Master artwork: `assets/branding/pasarela-app-icon.png` (1254 × 1254 RGBA).
- App assets: `src-tauri/icons/32x32.png`, `64x64.png`, `128x128.png`,
  `128x128@2x.png`, `icon.png`, `icon.icns` and `icon.ico`.
- The existing `bundle.icon` paths in `src-tauri/tauri.conf.json` already point
  to the replaced files; no configuration change was needed.

Regenerate into a temporary directory with the installed CLI:

```sh
npm run tauri -- icon assets/branding/pasarela-app-icon.png --output <temporary-directory>
```

Copy only the seven desktop files listed above into `src-tauri/icons`.
The CLI also generates mobile/store assets that this macOS app does not need.
Rebuild the native app to see the new icon in a new bundle; an existing installed
app is not updated by an asset-only change. Finder/Dock appearance still needs
manual verification.

## Generation provenance

Generated on 2026-12-12 with the built-in image generation tool, using the
user-approved preview as the identity reference for every pose.

Shared prompt direction: preserve the same navy-haired, blue-eyed chibi maid,
cobalt ribbons, bridge brooch, modest outfit and clean cel shading; one full
body per image, transparent background, no labels or watermark.

| Pose | Prompt brief |
| --- | --- |
| Welcome | Joyful smile, slight bow, open inviting hand and blue file folder. |
| Connecting | Plug one USB-C cable into a compact server's front port, with the other hand steadying the server; preserve the mascot identity, no success checkmark. |
| Sharing | Present a tray with a blue folder, two documents and a sending arrow; no completion claim. |
| Error | Mildly concerned but reassuring expression, one hand to cheek and an amber warning placard; preserve identity, no tears, panic or data-loss imagery. |
| Browse connect (2026-12-31, Codex image tool, the 4 poses above as references) | Friendly; USB-C cable in one hand, generic microSD card offered in the other; no checkmarks. |
| Browse explore (2026-12-31, same) | Curious; magnifying glass over an open blue folder with a few blank file sheets; no text. |
| App icon | Close-up face and shoulders, simplified clean outlines, cobalt rounded-square tile, visible bridge brooch; no props or lettering. |

These are prompt briefs, not a guarantee of deterministic reproduction. Review
soft edge effects against white and dark panels before production use.

## Acceptance checklist for the future UI change

- [ ] Every existing server state has the correct pose and truthful text.
- [ ] Empty and populated file lists, picker and drag/drop still work.
- [ ] Missing dependencies, busy/wrong-mode devices and reconnect remain clear.
- [ ] Start/Stop, file locking and transfer statistics retain their behavior.
- [ ] Artwork does not obscure files or controls on a small window.
- [ ] Keyboard navigation, light/dark themes and reduced motion are checked.
- [ ] All images load offline from the packaged app, including on first launch.
- [ ] PNG edges are checked on both themes; any unwanted halo is corrected.
- [ ] `npm run build` succeeds, and manual Tauri checks are recorded separately.

## Current delivery

Four pose PNGs, the icon master, generated desktop icon formats and this design
guide are available. UI integration and hand-drawn SVGs remain pending. The two
latest poses (server connection and error) are already saved in `public/mascot`.
