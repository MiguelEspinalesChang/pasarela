# Pasarela — Especificación

> **Pasarela** (de *pasar*): una app mínima para macOS que hace de puente para enviar archivos desde tu Mac a una consola externa que corre DBI por USB-C.

Estado: borrador v1 · Plataforma: macOS · Stack: Tauri 2 + Rust + adaptador Python

---

## 1. Contexto

Hoy los archivos se comparten con la consola ejecutando `python3 dbibackend` desde la terminal. Funciona, pero es incómodo para enviar muchos archivos. Pasarela lo convierte en una sola ventana: eliges archivos o carpetas, abres el "puerto" USB y la consola los lista e instala.

### Decisiones

| Decisión | Elección | Motivo |
|---|---|---|
| Implementación del protocolo | **Envolver Python** (pyusb) | Elección del usuario. Reutiliza la lógica probada de `dbibackend`. |
| Cómo envolverlo | **Adaptador headless propio** `dbi_server.py` | El `dbibackend` original siempre abre una ventana Tk y registra los logs solo en esa ventana, nunca en stdout, por lo que no se puede controlar desde Rust. |
| Framework de UI | **Tauri 2** | UI moderna sobre el WebView nativo de macOS, drag & drop nativo y empaquetado `.app`/`.dmg` con el script Python como recurso. |
| Frontend | TypeScript vanilla + Vite + **Tailwind CSS v4** | Node ya forma parte del stack. Tailwind da una UI moderna y consistente sin CSS a mano y sin un framework de componentes. |
| Detección de dispositivos | **Watcher de dispositivos** en el adaptador (`--watch`) | Mientras eliges archivos, ves qué consolas están conectadas y si son accesibles, antes de iniciar. |

### Requisitos previos en la Mac

```sh
brew install libusb
python3 -m venv ~/Library/Application\ Support/Pasarela/venv
~/Library/Application\ Support/Pasarela/venv/bin/pip install pyusb
```

`python-tk` solo hace falta para el `dbibackend` original, no para Pasarela.

---

## 2. Protocolo DBI (verificado contra `rashevskyv/dbi/main/dbibackend`)

### Dispositivo

- Vendor/product USB: `0x057E:0x3000`
- Endpoints: OUT `0x01` (host → consola), IN `0x81` (consola → host)
- El script no reclama la interfaz ni lee descriptores de forma explícita, porque PyUSB lo hace automáticamente en el primer read/write.

### Header (16 bytes, little-endian, `struct '<4sIII'`)

| Campo | Tipo | Valor |
|---|---|---|
| magic | 4 bytes | `b"DBI0"` |
| cmd_type | u32 | `REQUEST=0`, `RESPONSE=1`, `ACK=2` |
| cmd_id | u32 | `EXIT=0`, `LIST_OLD=1` (sin uso), `FILE_RANGE=2`, `LIST=3` |
| data_size | u32 | tamaño del payload |

Se ignoran los headers cuyo magic no sea `DBI0`.

### LIST (`cmd_id = 3`)

1. El host arma el cuerpo: cada nombre de archivo seguido de `\n`, codificado en UTF-8 (incluye el salto de línea final).
2. El host envía el header `RESPONSE / LIST / len(cuerpo)`.
3. Si `len(cuerpo) > 0`, el host lee el header ACK de 16 bytes de la consola y luego escribe el cuerpo en `0x01`.

### FILE_RANGE (`cmd_id = 2`)

1. El host envía el header `ACK / FILE_RANGE / data_size`, con el mismo `data_size` de la solicitud.
2. El host lee `data_size` bytes de payload:

   | Offset | Tipo | Campo |
   |---|---|---|
   | 0..4 | u32 `<I` | range_size |
   | 4..12 | u64 `<Q` | range_offset |
   | 12..16 | u32 `<I` | name_len |
   | 16.. | UTF-8 | nombre del archivo (usar `name_len` bytes) |

3. El host envía el header `RESPONSE / FILE_RANGE / range_size`.
4. El host lee el header ACK de 16 bytes de la consola.
5. El host transmite `range_size` bytes desde `range_offset` en bloques de `0x100000` (1 MiB). No hay ACK por bloque.

### EXIT (`cmd_id = 0`)

El host responde `RESPONSE / EXIT / 0` y la sesión termina.

### Reconexión

Ante un error USB, el host busca el dispositivo una vez por segundo hasta que reaparece y luego retoma el bucle de comandos.

### Bugs conocidos del original que corrige el adaptador

- Un nombre de archivo desconocido (`KeyError`) o un nombre que no es UTF-8 mata el hilo del servidor. El adaptador emite `error` y mantiene el bucle vivo.
- Los headers ACK de la consola nunca se validan. El adaptador valida el magic y el tipo.
- Las lecturas cortas no se detectan. El adaptador las informa como `error`.
- Los archivos se indexan por nombre base, así que los duplicados se pisan entre sí. Pasarela asigna nombres únicos (ver §4).
- Las carpetas no se recorren recursivamente. Pasarela las expande de forma recursiva.

---

## 3. Arquitectura

```
┌─────────────── Pasarela.app ───────────────┐
│  UI WebView (TS)                           │
│     ▲ eventos "dbi-event"  │ invoke()      │
│     │                      ▼               │
│  Núcleo Rust (comandos Tauri, estado)      │
│     ▲ stdout JSON lines    │ stdin JSON    │
│     │                      ▼               │
│  python3 dbi_server.py  (proceso hijo)     │
└──────────────────────┬─────────────────────┘
                       │ pyusb / libusb
                       ▼
               Consola (DBI) vía USB-C
```

### Estructura de carpetas

```
pasarela/
  PASARELA.md
  package.json  vite.config.ts  tsconfig.json
  src/                       # frontend
    index.html
    main.ts
    styles.css               # @import "tailwindcss"; + @theme con tokens propios
  src-tauri/
    Cargo.toml
    tauri.conf.json          # bundle.resources incluye resources/dbi_server.py
    resources/
      dbi_server.py          # adaptador headless
    tests/ o #[cfg(test)] inline
    src/
      main.rs
      lib.rs                 # setup de Tauri, estado y registro de comandos
      python.rs              # localizar un python3 que pueda hacer `import usb`
      backend.rs             # ciclo de vida del proceso hijo + bomba de eventos
      files.rs               # expansión de carpetas + nombres únicos (lógica pura)
      commands.rs            # comandos Tauri
```

---

## 4. Reglas de la lista de archivos (`files.rs`)

- Una ruta de archivo se agrega tal cual.
- Una carpeta se expande **recursivamente** e incluye solo archivos regulares.
- Se omiten archivos y carpetas ocultos (nombre que empieza con `.`).
- Cada entrada tiene un **nombre visible único**, que es el que se envía a la consola. Si hay colisión, se agrega un contador antes de la extensión: `game.nsp`, `game (2).nsp`, `game (3).nsp`.
- Agregar dos veces la misma ruta absoluta no hace nada.
- Cada entrada guarda `{ name, path, size }`.

---

## 5. Contrato del adaptador (`dbi_server.py`)

El adaptador tiene tres modos:

| Modo | Uso |
|---|---|
| `python3 dbi_server.py` | Servidor DBI. La lista de archivos llega por stdin. |
| `python3 dbi_server.py --watch` | Watcher de dispositivos (ver "Detección de dispositivos"). |
| `python3 dbi_server.py --check` | Chequeo de entorno (§6). |

### Detección de dispositivos (`--watch`)

- Corre mientras el servidor está **detenido**, es decir, mientras eliges archivos.
- Cada 1,5 s enumera los dispositivos USB. Emite `devices` solo cuando la lista cambia; la primera vez la emite siempre.
- Cierra de forma limpia ante `quit` o EOF de stdin.
- Clasificación de cada dispositivo:

  | Estado | Condición | Significado para el usuario |
  |---|---|---|
  | `ready` | `057E:3000` y se pudo abrir y reclamar la interfaz 0 (y liberarla enseguida) | Consola con DBI lista para recibir |
  | `busy` | `057E:3000`, pero el claim falla (`USBError` busy/access) | Otro programa la está usando, p. ej. otro `dbibackend` |
  | `wrong_mode` | Vendor `057E` con otro product ID | Consola conectada, pero DBI no está en modo backend |

- El watcher **nunca** se ejecuta a la vez que el servidor, para no pelear por el dispositivo. Rust lo detiene antes de iniciar el servidor y lo relanza al detenerlo.
- Evento:

  ```json
  {"event":"devices","items":[{"id":"1-3","vid":"057e","pid":"3000","state":"ready","serial":null}]}
  ```

  `id` es `bus-address`. `serial` se lee solo si el descriptor lo permite sin errores.

### Modo servidor

### stdin (host → adaptador): un objeto JSON por línea

```json
{"cmd":"set_files","files":[{"name":"game.nsp","path":"/abs/path/game.nsp"}]}
{"cmd":"quit"}
```

- `set_files` se envía **una sola vez**, al iniciar y antes de atender cualquier solicitud de la consola. El adaptador no lee el USB hasta recibirlo y lo confirma con el evento `ready`.
- **La lista queda congelada mientras el servidor corre (v1).** Para cambiarla hay que detener y volver a iniciar. La edición en caliente queda para v2.
- `quit`, o el EOF de stdin, hace que el adaptador termine de forma limpia. Como respaldo, Rust también mata el proceso.

### stdout (adaptador → host): un objeto JSON por línea

| Evento | Payload | Significado |
|---|---|---|
| `ready` | `{count}` | libusb cargada y lista de archivos recibida |
| `waiting` | — | Buscando la consola (se emite una vez por período de espera, no cada segundo) |
| `connected` | — | Consola encontrada |
| `list` | `{count}` | LIST servido |
| `range` | `{name, offset, size}` | Inició un FILE_RANGE |
| `progress` | `{name, bytes}` | Bytes enviados del rango actual (después de cada bloque de 1 MiB) |
| `range_done` | `{name, size}` | Rango enviado por completo |
| `disconnected` | — | Error USB; arranca el bucle de reconexión |
| `exit` | — | La consola envió EXIT |
| `error` | `{message}` | Error recuperable; el bucle continúa |
| `fatal` | `{message}` | Error irrecuperable (p. ej., no se encuentra libusb); el adaptador termina con código distinto de cero |

Ejemplo: `{"event":"range","name":"game.nsp","offset":0,"size":1048576}`

### Backend de libusb

Las apps con interfaz gráfica no heredan el PATH de la shell ni las rutas de Homebrew, así que el adaptador carga libusb de forma explícita. Prueba en este orden:

1. `/opt/homebrew/lib/libusb-1.0.dylib`
2. `/usr/local/lib/libusb-1.0.dylib`
3. La búsqueda por defecto de pyusb

Si ninguna funciona, emite `fatal`.

### Hilos y parada

- El hilo principal ejecuta el bucle de comandos USB.
- Un hilo daemon lee stdin. Ante `quit` o EOF, activa una bandera de parada.
- Las lecturas USB usan un **timeout corto** (p. ej., 500 ms) en lugar de esperar indefinidamente. Ante cada timeout, el bucle revisa la bandera de parada, así que Detener funciona aunque no haya consola conectada.
- La escritura en stdout es con buffer de línea y se hace flush después de cada evento.

### Validación y recuperación del protocolo

- **Framing**:
  - El header debe medir exactamente 16 bytes, con magic `DBI0`, tipo `REQUEST` y un `cmd_id` conocido.
  - En FILE_RANGE: `data_size >= 16`, `data_size` acotado (p. ej., ≤ 4 KiB) y `name_len` coherente con el payload.
  - El ACK de la consola debe tener magic `DBI0` y tipo `ACK`.
- **Validar antes de comprometerse**: el nombre debe existir en la lista, el archivo debe ser legible y debe cumplirse `offset + size <= tamaño`. Todo esto se comprueba **antes** de enviar el header `RESPONSE`, que compromete a enviar los bytes.
- **Transacción rota**: si falla algo después de anunciar el rango (lectura o escritura corta, el archivo cambió), no se inventan respuestas DBI. El adaptador emite `error`, libera el dispositivo y vuelve al bucle de reconexión. El usuario reintenta desde la consola.
- **Nombres publicados**: se rechazan los nombres con `\n` o `\r`, porque romperían el formato de LIST.
- **Archivos**: se siguen los symlinks a archivos regulares. Un archivo eliminado o sin permisos de lectura genera `error` al pedirlo, sin tirar el servidor.

---

## 6. Núcleo Rust

### `python.rs`

- Candidatos, en orden:
  1. `/opt/homebrew/bin/python3`
  2. `/usr/local/bin/python3`
  3. `/usr/bin/python3`
- Primero se prueba el venv propio de la app, `~/Library/Application Support/Pasarela/venv/bin/python3`, y luego los candidatos de arriba.
- Un candidato es válido si importa pyusb **y** carga el backend libusb, con las mismas rutas que el adaptador (§5). Esto se verifica con `python3 dbi_server.py --check`, que termina con código 0 e imprime la versión y la arquitectura.
- Si ningún candidato es válido, devuelve `EnvError` con las instrucciones de instalación. `pip3 install` puede fallar en el Python de Homebrew (PEP 668), por eso se recomienda un venv:

  ```sh
  brew install libusb
  python3 -m venv ~/Library/Application\ Support/Pasarela/venv
  ~/Library/Application\ Support/Pasarela/venv/bin/pip install pyusb
  ```

### `backend.rs`

- Lanza `<python> <resource>/dbi_server.py` con stdin y stdout en pipe. La ruta del script se resuelve con `app.path().resolve("resources/dbi_server.py", BaseDirectory::Resource)`.
- Un hilo lector parsea cada línea de stdout a un enum etiquetado de `serde`, `DbiEvent`, y reemite cada evento a la UI como `"dbi-event"`. Las líneas que no se pueden parsear se emiten como `log`.
- `stop()` envía `{"cmd":"quit"}`, espera hasta 1 s y luego mata el proceso.
- El proceso hijo siempre se mata al salir de la app (`RunEvent::ExitRequested` / `Exit`). No quedan procesos huérfanos. Si Rust muere de forma abrupta, el EOF de stdin hace que el adaptador termine solo (§5).
- Hay un solo adaptador a la vez: `start_server` falla si ya hay uno corriendo.
- **Watcher**: hay un proceso `--watch` separado con el mismo manejo de ciclo de vida.
  - Se inicia al abrir la app, si el entorno es válido.
  - Se detiene (`quit` + `wait`) antes de `start_server`.
  - Se relanza después de `stop_server` o de un cierre inesperado del servidor.
  - Sus eventos `devices` se reemiten a la UI como `"devices-event"`.
- El proceso se recoge con `wait()`. Si termina inesperadamente, se emite `stopped {code}` a la UI y se captura stderr al log.
- Cada sesión tiene un `session_id`. Los eventos de una sesión anterior se descartan.
- Todo el trabajo bloqueante (spawn, lectura de pipes, chequeo de entorno) corre fuera del hilo de la UI.

### `commands.rs` (comandos Tauri)

| Comando | Argumentos | Devuelve |
|---|---|---|
| `check_environment` | — | `{ ok, python?, hint? }` |
| `pick_paths` | — | `string[]` (rutas elegidas en el panel nativo) |
| `add_paths` | `paths: string[]` | `FileEntry[]` (lista completa) |
| `remove_file` | `name: string` | `FileEntry[]` |
| `clear_files` | — | `FileEntry[]` |
| `list_files` | — | `FileEntry[]` |
| `list_devices` | — | `Device[]` (último snapshot del watcher) |
| `start_server` | — | `()` o error |
| `stop_server` | — | `()` |

`add_paths`, `remove_file` y `clear_files` devuelven error mientras el servidor corre, porque la lista está congelada (§5).

### Tauri: permisos y seguridad

- Capabilities mínimas: solo `core:default`. El selector de archivos es un comando propio, así que no hace falta el plugin de diálogo.
- CSP restrictiva, sin contenido remoto.

---

## 7. Interfaz

Una sola ventana, mínima y moderna, que respeta el modo claro u oscuro del sistema.

**Estilos con Tailwind CSS v4:**
- Paquetes: `tailwindcss` y `@tailwindcss/vite`.
- Plugin `tailwindcss()` en `vite.config.ts`.
- `@import "tailwindcss";` en `styles.css`.
- Tokens propios (colores de estado, radios) definidos con `@theme`.
- Modo oscuro con la variante `dark:` (por defecto sigue `prefers-color-scheme`).
- Sin librerías de componentes: componentes pequeños en TS con clases utilitarias.
- **Encabezado**: nombre de la app y una píldora de estado con un punto de color.
  - Detenido: gris
  - Esperando consola: ámbar, pulsante
  - Conectado: verde
  - Transfiriendo: azul
- **Panel de dispositivos**: visible mientras eliges archivos, se actualiza en vivo con `devices-event`. Una tarjeta por dispositivo, con un badge de estado:
  - `ready`: verde, "Ready".
  - `busy`: ámbar, "In use by another app".
  - `wrong_mode`: gris, "Open DBI → Run DBIbackend".
  - Sin dispositivos: estado vacío, "Connect your console via USB-C".
  - Con más de un dispositivo `ready`: aviso "v1 serves the first console only".
  - Con el servidor corriendo, el panel muestra la consola conectada según los eventos del servidor.
- **Regla de Start**: requiere al menos un archivo. Si no hay ningún dispositivo `ready`, Start sigue permitido (el servidor espera a la consola), pero se muestra el aviso "No console ready — server will wait". Si el único dispositivo está `busy`, se muestra una advertencia antes de iniciar.
- **Zona para soltar**: arrastrar y soltar archivos o carpetas. Un solo botón, "Add files or folders…", abre un panel nativo de macOS donde se pueden elegir archivos, carpetas o ambos a la vez (comando `pick_paths` con `rfd::FileDialog::pick_files_or_folders`; el plugin de diálogo de Tauri no ofrece ese modo).
- **Lista de archivos**: cada fila muestra nombre, tamaño, bytes enviados y un botón para quitar. También hay una acción "Clear". Mientras el servidor corre, la lista se bloquea y se ve un candado.
- **Progreso honesto**: la consola puede pedir rangos repetidos o desordenados, así que no se muestra "% instalado". Por archivo se muestran el tráfico enviado y una actividad ("sending…"). No hay ETA ni porcentaje global.
- **Pie**:
  - Botón principal Start / Stop. Start está deshabilitado con la lista vacía. Stop siempre está habilitado mientras el servidor corre.
  - Velocidad actual (MB/s) y total enviado. La UI se actualiza como máximo ~10 veces por segundo.
- **Estados de error**: "Error" (rojo) y "Stopped unexpectedly", con el último mensaje y un botón para reintentar.
- **Panel de log**: colapsable, conserva las últimas 500 líneas.
- **Banner de entorno**: aparece si `check_environment` falla, con los comandos de instalación listos para copiar.

Los textos de la interfaz van en inglés.

---

## 8. Fuera de alcance (v1)

- Varias consolas al mismo tiempo. El adaptador maneja un solo dispositivo.
- Firma de código y notarización de Apple.
- Empaquetar Python dentro del `.app`.
- Reimplementar el protocolo en Rust nativo. Queda como posible v2.
- Editar la lista con el servidor corriendo. Queda para v2.

### Ideas para después (deseables)

- Copiar el diagnóstico (versión de Python, arquitectura, ruta de libusb y últimos logs) con un botón.
- Mostrar la ruta original del archivo en un tooltip.
- Filtrar por extensión al agregar una carpeta.
- Recordar el intérprete detectado y la última carpeta usada.

### Distribución

Sin notarización, macOS bloquea la app la primera vez que se abre en otra Mac. Hay que abrirla con clic derecho → Abrir, o quitar la cuarentena con `xattr -dr com.apple.quarantine Pasarela.app`.

---

## 9. Verificación

1. **Tests unitarios de Rust** (`cargo test` en `src-tauri`):
   - `files.rs`: recursión, omisión de ocultos, colisiones de nombres y rutas duplicadas.
   - Parseo JSON de `DbiEvent`.
2. **Python**:
   - `python3 -m py_compile dbi_server.py`.
   - Tests con un dispositivo falso:
     - Framing de LIST.
     - Parseo del payload de FILE_RANGE y envío por bloques.
     - `error` para nombres desconocidos.
     - ACK inválido y payload truncado.
     - Lectura y escritura corta.
     - Rango fuera de los límites del archivo.
     - Desconexión a mitad de un rango.
     - Nombre con salto de línea.
     - Stop y EOF de stdin sin consola conectada.
   - Watcher con un enumerador USB falso: clasificación `ready` / `busy` / `wrong_mode`, emisión solo cuando la lista cambia y salida limpia con EOF.
3. **Prueba manual con la consola** (`npm run tauri dev`, con la consola en DBI "Install title from DBIbackend"):
   - Con la app abierta y el servidor detenido:
     - Conectar la consola con DBI en el menú principal → aparece `wrong_mode`.
     - Abrir el modo backend en DBI → pasa a `ready` en menos de 2 s.
     - Desconectar el cable → desaparece.
     - Con `python3 dbibackend` corriendo en paralelo → aparece `busy`.
   - La consola lista varios archivos de una carpeta.
   - Se instalan 2 o más archivos seguidos y las barras de progreso avanzan.
   - Con el servidor corriendo, la lista está bloqueada. Después de Stop se puede editar, y al volver a iniciar la consola ve los cambios.
   - Al desconectar y reconectar el cable, el estado pasa a Esperando y luego vuelve a Conectado.
   - Detener no deja procesos huérfanos (`ps aux | grep dbi_server` no muestra nada).
4. **Empaquetado**: `npm run tauri build` genera el `.app` y el `.dmg`. Abierta desde Finder, sin ninguna terminal abierta, la app encuentra python3 y libusb. Hay que probarlo en Apple Silicon y, si es posible, en Intel.

---

## 10. Entrega

- Ejecutar `git init` en `pasarela/` y trabajar en la rama `feat/initial-app`.
- Usar Conventional Commits.
- Unidades de trabajo:
  1. Scaffold.
  2. `files.rs` + tests.
  3. Adaptador + tests.
  4. Backend + comandos.
  5. Watcher de dispositivos (adaptador + Rust).
  6. Interfaz con Tailwind.
  7. Configuración del empaquetado.
