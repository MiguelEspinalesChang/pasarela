# MTP explorer — feature log

Objective: prototype a wired MTP explorer for the console's SD card with `mtp-rs`, in its own tab, without touching DBIbackend.
Branch: `feat/mtp-explorer` · Delivery: ask-on-risk · Runners: `cargo test`, `pnpm build`, `pnpm test:ui`.
Plan: `../MTP-EXPLORER.md`.

## Specs

- S1 (L1): "ok agamos la prueba solo por cable mtp-rs." Wired MTP only, using the `mtp-rs` crate.
- S2 (L1): "has un MD de plan" — plan document `odd/MTP-EXPLORER.md`.
- S3 (L1): "has cambios en la interface del menu para que tengamos los 2 protocolos separados para no romper lo que ya tenemos." Two separate tabs (DBIbackend install / MTP browse); existing DBIbackend behavior unchanged.
- S4 (L7): "no tengo foma de pegar el arcivo con el click. agrega controles para una barra de busqueda en los directorios. y controles de pegar cortar y eliminar o si hay forma de manera nativa de solucionar este problema." Search bar for the open folder; paste (Mac → SD: upload by button or drag and drop from Finder), cut + paste (move on the console), delete; gated by the console's reported capabilities and per-storage writability. Copy inside the console is not offered (`copy=no`). Copy SD → Mac (download) is included as the inverse of paste (assumption).
- S5 (L8): "has mejoras a div donde aparecen las carpetas mejora el diseno. tambien valida los diferentes volumenes que nos lee la consola con un select y el por defaul sera el volumen mas grande que encontremos" Better folder list design; volumes in a `<select>`; default = largest total capacity (first one wins on a tie).
- S6 (L9): "crea componentes reutilizables de js que nos ayuden a tener un mejor orden con las ulterfaces de ts de vite" Reusable presentational components and containers.
- S7 (L10): "si necesitas iconos para las interfaces pideselas a codex que nos haga los svg que necesitemos" Icons come from Codex as original SVGs.

- S8 (L11, backlog, waiting for start order): "mejoremos el select con un select mejor de js con tailwindcss y con un icono para volumen" Custom dropdown component replacing the native volume `<select>`.

- S9 (L12, backlog, waiting for start order): "pidele a codex iconos para los diferentes archivos. txt, bin, json, dat, log etc" File-type icons in the list.

- S10 (L13, backlog, waiting for start order): "valida reemplazar si el archivo ya existe en el directorio" Today an existing name is skipped; add a replace choice. Safe order planned: upload under a temporary name, then delete the old object, then rename (console reports rename=yes), so a failed copy never loses the original.
- S11 (L13, backlog, waiting for start order): "tambien agrega cuado se hase select el poder cambiar nombre" Rename the selected item (one selection), gated by `capabilities.rename` and a writable volume; validate the name (no `/`, not empty, no clash).

- S12 (L14, backlog, waiting for start order): "agrega un buscador general de todo el volumen para buscar un archivo y redirijir a la carpeta corespondiente." Volume-wide search; picking a result opens its folder (and selects the file). To verify first: whether DBI answers a whole-volume listing in one request; otherwise walk folders with cancel, a result cap and streamed results.

## Tasks

| ID | Specs | Route  | Status | Evidence |
| -- | ----- | ------ | ------ | -------- |
| T1 | S2    | inline | done   | `odd/MTP-EXPLORER.md` |
| T2 | S3    | inline | done   | 0edda29 + uncommitted review fixes; `pnpm test:ui` 34 pass |
| T3 | S1    | inline | done   | 36996c7; `cargo test` 53 pass (virtual device), clippy clean |
| T5 | S4    | inline | done   | `mtp_files.rs` + 7 commands; 9 tests on the virtual device (written with the code, no RED observed); cargo 66, clippy clean |
| T6 | S4    | inline | done   | `features/mtp-browser.ts`; helpers RED→GREEN (ui 54); not yet seen on screen |
| T7 | S5    | inline | done   | `defaultStorage` RED→GREEN; select + new browser layout |
| T8 | S6    | inline | done   | `src/ui`, `src/components`, `src/features`; main.ts 830→572 lines |
| T10 | S8 | inline | done | `components/dropdown.ts` (ARIA listbox, keyboard), volume/volume-locked icons, Read-only badge |
| T11 | S9 | Codex + inline | done | 12 Codex SVGs added to `assets/icons/`; `fileKind` RED→GREEN; `entryIcon` picks by extension |
| T12 | S10 | inline | done | `Conflict` Skip/Replace/KeepBoth; replace = upload `.pasarela-<name>.part`, delete old, rename; names compare without case; 2 tests RED→GREEN; `clashes` + choice bar in UI |
| T13 | S11 | inline | done | `mtp_rename` + `valid_name`; Rename button / F2 inline edit; 2 tests RED→GREEN |
| T14 | S12 | inline | done | `mtp_search` walks folders (cancellable, 200 results max); Enter or "Search volume"; result opens its folder and selects the item; 1 test RED→GREEN, `hitPath` test |
| T9 | S7    | Codex  | done   | 15 original SVGs in `assets/icons/`, `src/components/icons.ts` generated from Codex `icons.json`; contact sheet reviewed |
| T4 | S1    | manual | done   | user screenshot 2026-12-31: connected to the console, 9 storages, SD root listed; no ptpcamerad block |

Routes: inline, no writer trigger (one person, sequential, ~500 lines). Risk: item 5 (new dependency `mtp-rs`).

| T15 | audit 2 | inline | done | 9 Codex findings fixed; Rust 5 tests + UI 1 test RED→GREEN; residual symlink race accepted (plan risk 9) |

## Log

- L1 (2026-12-31): "ok agamos la prueba solo por cable mtp-rs. has un MD de plan y has cambios en la interface del menu para que tengamos los 2 protocolos separados para no romper lo que ya tenemos."
- L2: Research (same day): DBI README — MTP responder over USB, FTP on ports 5000/6000; `mtp-rs` README — macOS `ptpcamerad` claims MTP devices, `Error::is_exclusive_access()` detects it. Watcher (`dbi_server.py` `classify_device`) only claims PID `0x3000`, so it does not interfere with MTP.
- L3: Independent verifier (risk item 5): S1 pass in code, S2 pass, S3 partial (UI nits), no blockers; Rust core no defects. One correction batch applied: stale "Connected" status, connect-time list failure, focus on tab click, drops ignored outside Install, controls disabled while busy, env banner back on Help, "← Back" label.
- L4 (2026-12-31): "no hagas ningun commit sin antes preguntar." Commits now require the user's yes.
- L5 (2026-12-31, user): "si corrige todo eso sin commitear" — Codex audit (no P0). Fixed, uncommitted: listing via stream with CancelToken, 2000-entry cap, 30 s timeout, Disconnect cancels without waiting for the device lock; `skipped`/`truncated` shown in the UI; bounded `CloseSession` on failed connect and on app exit (`mtp::shutdown`); watcher `device_item` skips claim and serial read outside PID 0x3000; tab focus kept; list rows rebuilt only when the folder changes. P1 (mtp-rs buffers device-declared container length) recorded as accepted upstream risk. RED→GREEN: python 2 new (52 OK), cargo 3 new (56 OK, compile RED first), ui 2 new (36 OK); clippy clean; build OK.
- Next: T4 hardware check by the user (see plan "How to test Phase 1").
- L6 (2026-12-31, user): "ok parece que conecta bien. valida que contamos con los perismos de la maquina para copiar, pegar y eliminar archivos ya sea copiar de la pc a la sd. o manejar los archivos" — connect now reports device capabilities and per-storage writability (log line + "read-only" badge); awaiting the user's Reconnect log line.
- L7 (2026-12-31, user): "no tengo foma de pegar el arcivo con el click. agrega controles para una barra de busqueda en los directorios. y controles de pegar cortar y eliminar o si hay forma de manera nativa de solucionar este problema." Console log: "MTP: upload=yes delete=yes rename=yes move=yes copy=no create_folder=yes; writable: 1: SD Card, 4: Installed games, 5: SD Card install, 6: NAND install, 7: Saves, DBILogs; read-only: 2: Nand USER, 3: Nand SYSTEM, 8: Album". Native Finder mount needs macFUSE or a File Provider extension: out of scope; Finder drag and drop is the native path.
- L8 (2026-12-31, user): "has mejoras a div donde aparecen las carpetas mejora el diseno. tambien valida los diferentes volumenes que nos lee la consola con un select y el por defaul sera el volumen mas grande que encontremos"
- L9 (2026-12-31, user): "crea componentes reutilizables de js que nos ayuden a tener un mejor orden con las ulterfaces de ts de vite"
- L10 (2026-12-31, user): "si necesitas iconos para las interfaces pideselas a codex que nos haga los svg que necesitemos"
- L11 (2026-12-31, user, testing phase: note only, no changes until start order): "ok como estamos en pruebas anota todo sin hacer cambios. espera orden de inicio" / "1 [Image #8] mejoremos el select con un select mejor de js con tailwindcss y con un icono para volumen". Screenshot: native macOS menu lists 9 volumes with free space and read-only.
- L12 (2026-12-31, user): "pidele a codex iconos para los diferentes archivos. txt, bin, json, dat, log etc"
- L13 (2026-12-31, user, hardware): first upload to the console worked ("MTP: copy to console: 1 done, 0 skipped"). Request verbatim: "pasamos un archivo y paso corectamente. valida reemplazar si el archivo ya existe en el directorio, tambien agrega cuado se hase select el poder cambiar nombre"
- L14 (2026-12-31, user): "agrega un buscador general de todo el volumen para buscar un archivo y redirijir a la carpeta corespondiente."
- L15 (2026-12-31, user): start order. "2 archivos se pasaron corectamente. con esta prueba has las mejoras anteriores." DBI screen showed the uploads (/tico/roms/...). Checks: cargo 71, clippy clean, tsc clean, ui 57, build OK. Not yet seen on screen; search speed on a full SD unknown (MTP has no search request, so it walks folders).
- L16 (2026-12-31, user): "para terminar manda un agente de codex que nos audtite todo este feature" → Codex: 2 P1, 6 P2, 1 P3 (report in session scratchpad). L17: "si has las correcciones". Fixed all; cargo 76, ui 58, tsc + clippy clean.
