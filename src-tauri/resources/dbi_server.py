#!/usr/bin/env python3
"""Pasarela headless adapter for the DBI USB backend protocol.

Modes:
  dbi_server.py           Serve files to a DBI console. File list arrives on stdin.
  dbi_server.py --watch   Report connected consoles and whether they are accessible.
  dbi_server.py --check   Verify that pyusb and the libusb backend can be loaded.

All output is JSON lines on stdout. Input (server and watch modes) is JSON lines
on stdin; `{"cmd":"quit"}` or EOF stops the process cleanly.

Protocol reference: https://github.com/rashevskyv/dbi/blob/main/dbibackend
"""

from __future__ import annotations

import errno
import json
import os
import platform
import stat
import struct
import sys
import threading
import unicodedata
from typing import Callable, Dict, Iterable, List, Optional, Set, Tuple

# --- Protocol constants -------------------------------------------------------

MAGIC = b"DBI0"
HEADER = struct.Struct("<4sIII")
RANGE_PREFIX = struct.Struct("<IQI")

CMD_ID_EXIT = 0
CMD_ID_LIST_OLD = 1
CMD_ID_FILE_RANGE = 2
CMD_ID_LIST = 3

CMD_TYPE_REQUEST = 0
CMD_TYPE_RESPONSE = 1
CMD_TYPE_ACK = 2

CMD_NAMES = {CMD_ID_EXIT: "EXIT", CMD_ID_LIST_OLD: "LIST_OLD", CMD_ID_FILE_RANGE: "FILE_RANGE", CMD_ID_LIST: "LIST"}
TYPE_NAMES = {CMD_TYPE_REQUEST: "REQUEST", CMD_TYPE_RESPONSE: "RESPONSE", CMD_TYPE_ACK: "ACK"}

CHUNK_SIZE = 0x100000  # 1 MiB, same as dbibackend
MAX_RANGE_PAYLOAD = 4096

DBI_VID = 0x057E
DBI_PID = 0x3000
EP_OUT = 0x01
EP_IN = 0x81

IDLE_TIMEOUT_MS = 500  # header polling; lets the loop notice a stop request
TRANSFER_TIMEOUT_MS = 60_000  # payloads, ACKs and data chunks
RECONNECT_INTERVAL_S = 1.0
WATCH_INTERVAL_S = 1.5

LIBUSB_CANDIDATES = (
    "/opt/homebrew/lib/libusb-1.0.dylib",
    "/usr/local/lib/libusb-1.0.dylib",
)


# --- Output ---------------------------------------------------------------------

_emit_lock = threading.Lock()


def emit(event: str, **fields) -> None:
    """Write one JSON event line to stdout and flush it."""
    line = json.dumps({"event": event, **fields}, ensure_ascii=False)
    with _emit_lock:
        sys.stdout.write(line + "\n")
        sys.stdout.flush()


Emit = Callable[..., None]


# --- Transport ------------------------------------------------------------------


class TransportTimeout(Exception):
    """No data arrived within the timeout. The connection is still usable."""


class TransportError(Exception):
    """The USB connection failed (unplugged, reset, I/O error)."""


class ProtocolError(Exception):
    """The console sent something unexpected; the current session must be reset."""


class Transport:
    """Minimal USB transport used by the session. Replaced by fakes in tests."""

    def read(self, size: int, timeout_ms: int) -> bytes:  # pragma: no cover - interface
        raise NotImplementedError

    def write(self, data: bytes, timeout_ms: int) -> int:  # pragma: no cover - interface
        raise NotImplementedError

    def close(self) -> None:  # pragma: no cover - interface
        pass


class PyUsbTransport(Transport):
    def __init__(self, device) -> None:
        import usb.core  # noqa: F401  (loaded lazily so tests do not need pyusb)

        self._dev = device

    def read(self, size: int, timeout_ms: int) -> bytes:
        import usb.core

        try:
            return bytes(self._dev.read(EP_IN, size, timeout=timeout_ms))
        except usb.core.USBError as exc:
            if _is_timeout(exc):
                raise TransportTimeout() from exc
            raise TransportError(str(exc)) from exc

    def write(self, data: bytes, timeout_ms: int) -> int:
        import usb.core

        try:
            return int(self._dev.write(EP_OUT, data, timeout=timeout_ms))
        except usb.core.USBError as exc:
            if _is_timeout(exc):
                raise TransportError("write timed out") from exc
            raise TransportError(str(exc)) from exc

    def close(self) -> None:
        import usb.util

        try:
            usb.util.dispose_resources(self._dev)
        except Exception:  # noqa: BLE001 - best effort cleanup
            pass


def _is_timeout(exc: Exception) -> bool:
    import usb.core

    timeout_cls = getattr(usb.core, "USBTimeoutError", None)
    if timeout_cls is not None and isinstance(exc, timeout_cls):
        return True
    return getattr(exc, "errno", None) == errno.ETIMEDOUT or "timed out" in str(exc).lower()


# --- libusb backend -------------------------------------------------------------


def load_backend():
    """Return (backend, path). Raises RuntimeError when no libusb can be loaded."""
    try:
        import usb.backend.libusb1 as libusb1
    except ImportError as exc:
        raise RuntimeError("pyusb is not installed (pip install pyusb)") from exc

    for path in LIBUSB_CANDIDATES:
        if os.path.exists(path):
            backend = libusb1.get_backend(find_library=lambda _name, p=path: p)
            if backend is not None:
                return backend, path
    backend = libusb1.get_backend()
    if backend is not None:
        return backend, "default"
    raise RuntimeError("libusb not found (brew install libusb)")


# --- File list ------------------------------------------------------------------


def debug_enabled(environ=os.environ) -> bool:
    """`PASARELA_DEBUG=1` logs every protocol header (for hardware troubleshooting)."""
    return environ.get("PASARELA_DEBUG", "").strip().lower() in ("1", "true", "yes", "on")


def describe(cmd_type: int, cmd_id: int, size: int) -> str:
    return f"{TYPE_NAMES.get(cmd_type, cmd_type)} {CMD_NAMES.get(cmd_id, cmd_id)} size={size}"


def valid_name(name: str) -> bool:
    """Names are newline-separated on the wire and shown to people: no control characters."""
    return bool(name) and not any(unicodedata.category(c) == "Cc" for c in name)


class FileRef(str):
    """A listed file's path plus the identity (st_dev, st_ino) it had when the user added it.

    A plain path string has no identity and is served as is (used by tests and older callers).
    """

    dev: Optional[int]
    ino: Optional[int]

    def __new__(cls, path: str, dev: Optional[int] = None, ino: Optional[int] = None) -> "FileRef":
        ref = super().__new__(cls, path)
        ref.dev, ref.ino = dev, ino
        return ref


def parse_file_list(raw_files: Iterable[dict], emit_fn: Emit) -> Dict[str, str]:
    """Build the name -> path map, dropping invalid entries with an error event."""
    files: Dict[str, str] = {}
    for item in raw_files:
        name = item.get("name") if isinstance(item, dict) else None
        path = item.get("path") if isinstance(item, dict) else None
        if not isinstance(name, str) or not isinstance(path, str) or not valid_name(name):
            emit_fn("error", message=f"Ignored invalid file entry: {item!r}")
            continue
        if name in files:
            emit_fn("error", message=f"Ignored duplicate file name: {name}")
            continue
        dev, ino = item.get("dev"), item.get("ino")
        if isinstance(dev, int) and isinstance(ino, int):
            files[name] = FileRef(path, dev, ino)
        else:
            files[name] = FileRef(path)
    return files


# --- Coverage ---------------------------------------------------------------------


# A real transfer reads ranges in order and stays at one span; a peer sending scattered
# tiny ranges must not be able to grow this list (and the work per request) without limit.
MAX_SPANS = 1024


def add_span(spans: List[Tuple[int, int]], start: int, end: int) -> List[Tuple[int, int]]:
    """Merge [start, end) into sorted, non-overlapping spans (a new list).

    Empty ranges are ignored. A range that would create fragment number MAX_SPANS + 1
    is dropped; completion is then reported only once later ranges cover the gaps.
    """
    if end <= start:
        return spans
    # Spans touching or overlapping [start, end) are those from lo to hi - 1 (linear: the
    # list is capped, and this runs on Python 3.9, whose bisect has no key=).
    lo = 0
    while lo < len(spans) and spans[lo][1] < start:
        lo += 1
    hi = lo
    while hi < len(spans) and spans[hi][0] <= end:
        hi += 1
    if lo == hi and len(spans) >= MAX_SPANS:
        return spans
    if lo < hi:
        start = min(start, spans[lo][0])
        end = max(end, spans[hi - 1][1])
    return spans[:lo] + [(start, end)] + spans[hi:]


def covers(spans: List[Tuple[int, int]], size: int) -> bool:
    return bool(spans) and spans[0][0] <= 0 and spans[0][1] >= size


# --- Session ----------------------------------------------------------------------

SESSION_STOPPED = "stopped"
SESSION_DISCONNECTED = "disconnected"
SESSION_RESET = "reset"
SESSION_EXIT = "exit"


class Session:
    """Runs the DBI command loop over one open connection."""

    def __init__(
        self,
        transport: Transport,
        files: Dict[str, str],
        emit_fn: Emit,
        stop: threading.Event,
        debug: bool = False,
    ) -> None:
        self.t = transport
        self.files = files
        self.emit = emit_fn
        self.stop = stop
        self.debug = debug
        # Bytes served per file, to report when a whole file has reached the console.
        self.served: Dict[str, List[Tuple[int, int]]] = {}
        self.completed: Set[str] = set()

    def _debug(self, message: str) -> None:
        if self.debug:
            self.emit("log", message=message)

    # -- low level helpers --

    def _read_exact(self, size: int, timeout_ms: int = TRANSFER_TIMEOUT_MS) -> bytes:
        try:
            data = self.t.read(size, timeout_ms)
        except TransportTimeout as exc:
            raise TransportError("console did not respond in time") from exc
        if len(data) != size:
            raise ProtocolError(f"expected {size} bytes from console, got {len(data)}")
        return data

    def _write_all(self, data: bytes) -> None:
        written = self.t.write(data, TRANSFER_TIMEOUT_MS)
        if written != len(data):
            raise TransportError(f"short write: {written} of {len(data)} bytes")

    def _send_header(self, cmd_type: int, cmd_id: int, size: int) -> None:
        self._debug(f"tx {describe(cmd_type, cmd_id, size)}")
        self._write_all(HEADER.pack(MAGIC, cmd_type, cmd_id, size))

    def _expect_ack(self) -> None:
        magic, cmd_type, cmd_id, size = HEADER.unpack(self._read_exact(HEADER.size))
        self._debug(f"rx {describe(cmd_type, cmd_id, size)}")
        if magic != MAGIC:
            raise ProtocolError("invalid ACK from console")
        # dbibackend never checks the ACK type: accept it, but leave a trace.
        if cmd_type != CMD_TYPE_ACK:
            self.emit("log", message=f"unexpected ACK type {TYPE_NAMES.get(cmd_type, cmd_type)} (continuing)")

    # -- main loop --

    def run(self) -> str:
        while not self.stop.is_set():
            try:
                raw = self.t.read(HEADER.size, IDLE_TIMEOUT_MS)
            except TransportTimeout:
                continue
            except TransportError as exc:
                # Between requests this is how leaving DBIbackend or unplugging looks:
                # a normal disconnect, not a failure. Mid-transfer errors still report below.
                self.emit("log", message=f"Console connection closed ({exc})")
                return SESSION_DISCONNECTED

            if len(raw) != HEADER.size:
                self._debug(f"ignored {len(raw)} bytes (not a header)")
                continue
            magic, cmd_type, cmd_id, data_size = HEADER.unpack(raw)
            if magic != MAGIC or cmd_type != CMD_TYPE_REQUEST:
                self._debug(f"ignored header: magic={magic!r} type={cmd_type} cmd={cmd_id} size={data_size}")
                continue
            self._debug(f"rx {describe(cmd_type, cmd_id, data_size)}")

            try:
                if cmd_id == CMD_ID_EXIT:
                    self._send_header(CMD_TYPE_RESPONSE, CMD_ID_EXIT, 0)
                    self.emit("exit")
                    return SESSION_EXIT
                if cmd_id == CMD_ID_LIST:
                    self.handle_list()
                elif cmd_id == CMD_ID_FILE_RANGE:
                    if not self.handle_file_range(data_size):
                        return SESSION_STOPPED
            except ProtocolError as exc:
                self.emit("error", message=str(exc))
                return SESSION_RESET
            except TransportError as exc:
                self.emit("error", message=f"USB error: {exc}")
                return SESSION_DISCONNECTED
        return SESSION_STOPPED

    # -- commands --

    def handle_list(self) -> None:
        body = "".join(name + "\n" for name in self.files).encode("utf-8")
        self._send_header(CMD_TYPE_RESPONSE, CMD_ID_LIST, len(body))
        if body:
            self._expect_ack()
            self._write_all(body)
        self.emit("list", count=len(self.files))

    def handle_file_range(self, data_size: int) -> bool:
        """Serve one FILE_RANGE request. Returns False if a stop interrupted it."""
        if data_size < RANGE_PREFIX.size or data_size > MAX_RANGE_PAYLOAD:
            raise ProtocolError(f"invalid FILE_RANGE payload size: {data_size}")

        self._send_header(CMD_TYPE_ACK, CMD_ID_FILE_RANGE, data_size)
        payload = self._read_exact(data_size)
        range_size, range_offset, name_len = RANGE_PREFIX.unpack_from(payload, 0)

        name_bytes = payload[RANGE_PREFIX.size:]
        if name_len <= len(name_bytes):
            name_bytes = name_bytes[:name_len]
        try:
            name = name_bytes.rstrip(b"\x00").decode("utf-8")
        except UnicodeDecodeError as exc:
            raise ProtocolError("requested file name is not valid UTF-8") from exc
        self._debug(f"range name={name!r} offset={range_offset} size={range_size} name_len={name_len}")

        # Validate everything before RESPONSE: after it we owe the console the bytes.
        path = self.files.get(name)
        if path is None:
            raise ProtocolError(f"requested unknown file: {name}")
        # Open first and check that same file: the size bound and the bytes then come from one
        # inode, and O_NONBLOCK keeps a FIFO put in place of a listed file from hanging open().
        try:
            fd = os.open(path, os.O_RDONLY | os.O_NONBLOCK)
        except OSError as exc:
            raise ProtocolError(f"cannot open {name}: {exc.strerror}") from exc
        try:
            handle = os.fdopen(fd, "rb")
        except BaseException:
            os.close(fd)
            raise
        info = os.fstat(fd)
        if not stat.S_ISREG(info.st_mode):
            handle.close()
            raise ProtocolError(f"cannot serve {name}: not a regular file")
        # Same object the user picked? A swapped file or parent folder has another inode.
        ino = getattr(path, "ino", None)
        if ino is not None and (info.st_dev, info.st_ino) != (path.dev, ino):
            handle.close()
            raise ProtocolError(f"cannot serve {name}: the file changed since it was added")
        file_size = info.st_size
        if range_offset + range_size > file_size:
            handle.close()
            raise ProtocolError(
                f"requested range outside {name}: offset {range_offset} + size {range_size} > {file_size}"
            )

        with handle:
            try:
                handle.seek(range_offset)
            except OSError as exc:
                raise ProtocolError(f"cannot read {name} at offset {range_offset}: {exc.strerror}") from exc
            self._send_header(CMD_TYPE_RESPONSE, CMD_ID_FILE_RANGE, range_size)
            self._expect_ack()
            self.emit("range", name=name, offset=range_offset, size=range_size)

            sent = 0
            while sent < range_size:
                if self.stop.is_set():
                    return False
                try:
                    chunk = handle.read(min(CHUNK_SIZE, range_size - sent))
                except OSError as exc:
                    # e.g. an external drive unplugged mid-transfer: reset the session, keep serving.
                    raise ProtocolError(
                        f"cannot read {name} at offset {range_offset + sent}: {exc.strerror}"
                    ) from exc
                if not chunk:
                    raise ProtocolError(f"short read on {name} at {range_offset + sent}")
                self._write_all(chunk)
                sent += len(chunk)
                self.emit("progress", name=name, bytes=sent)

        self.emit("range_done", name=name, size=range_size)
        self._track_served(name, range_offset, range_size, file_size)
        return True

    def _track_served(self, name: str, offset: int, size: int, file_size: int) -> None:
        if name in self.completed:
            return
        spans = add_span(self.served.get(name, []), offset, offset + size)
        self.served[name] = spans
        if covers(spans, file_size):
            self.completed.add(name)
            self.emit("file_done", name=name, size=file_size)


# --- Server loop ----------------------------------------------------------------


def serve(
    files: Dict[str, str],
    emit_fn: Emit,
    stop: threading.Event,
    find_device: Callable[[], object],
    open_transport: Callable[[object], Transport],
    debug: bool = False,
) -> None:
    """Wait for the console, run sessions, and reconnect until stopped."""
    waiting_reported = False
    while not stop.is_set():
        try:
            device = find_device()
        except Exception as exc:  # noqa: BLE001 - enumeration can fail transiently
            emit_fn("error", message=f"USB enumeration failed: {exc}")
            device = None
        if device is None:
            if not waiting_reported:
                emit_fn("waiting")
                waiting_reported = True
            stop.wait(RECONNECT_INTERVAL_S)
            continue

        waiting_reported = False
        transport = open_transport(device)
        emit_fn("connected")
        try:
            result = Session(transport, files, emit_fn, stop, debug=debug).run()
        finally:
            transport.close()

        if result == SESSION_STOPPED:
            break
        if result == SESSION_DISCONNECTED:
            emit_fn("disconnected")
        stop.wait(RECONNECT_INTERVAL_S)


# --- Device watcher -------------------------------------------------------------


def classify_device(pid: int, try_claim: Callable[[], Optional[str]]) -> str:
    """Return `ready`, `busy` or `wrong_mode` for a device from the console vendor."""
    if pid != DBI_PID:
        return "wrong_mode"
    return "ready" if try_claim() is None else "busy"


def device_item(
    device_id: str,
    vid: int,
    pid: int,
    try_claim: Callable[[], Optional[str]],
    read_serial: Callable[[], Optional[str]],
) -> dict:
    """Describe one device from the console vendor for the UI.

    Only a console in DBIbackend mode is claimed or has its descriptors read. In any other
    mode (for example DBI's MTP responder) the device is left alone, so the watcher never
    competes with the MTP browser for it.
    """
    state = classify_device(pid, try_claim)
    return {
        "id": device_id,
        "vid": f"{vid:04x}",
        "pid": f"{pid:04x}",
        "state": state,
        "serial": read_serial() if pid == DBI_PID else None,
    }


def watch(
    enumerate_devices: Callable[[], List[dict]],
    emit_fn: Emit,
    stop: threading.Event,
    interval_s: float = WATCH_INTERVAL_S,
) -> None:
    """Emit `devices` on the first scan and whenever the device list changes."""
    last: Optional[List[dict]] = None
    while not stop.is_set():
        try:
            items = enumerate_devices()
        except Exception as exc:  # noqa: BLE001
            emit_fn("error", message=f"USB enumeration failed: {exc}")
            items = []
        if items != last:
            emit_fn("devices", items=items)
            last = items
        stop.wait(interval_s)


def pyusb_enumerate(backend) -> List[dict]:
    import usb.core
    import usb.util

    items = []
    for dev in usb.core.find(find_all=True, idVendor=DBI_VID, backend=backend) or []:
        def try_claim(dev=dev) -> Optional[str]:
            try:
                usb.util.claim_interface(dev, 0)
                usb.util.release_interface(dev, 0)
                return None
            except usb.core.USBError as exc:
                return str(exc)
            finally:
                usb.util.dispose_resources(dev)

        items.append(
            device_item(
                f"{dev.bus}-{dev.address}",
                dev.idVendor,
                dev.idProduct,
                try_claim=try_claim,
                read_serial=lambda dev=dev: _read_serial(dev),
            )
        )
    items.sort(key=lambda item: item["id"])
    return items


def _read_serial(dev) -> Optional[str]:
    import usb.util

    try:
        if dev.iSerialNumber:
            return usb.util.get_string(dev, dev.iSerialNumber)
    except Exception:  # noqa: BLE001 - serial is optional
        pass
    finally:
        try:
            usb.util.dispose_resources(dev)
        except Exception:  # noqa: BLE001
            pass
    return None


# --- stdin handling ---------------------------------------------------------------


def read_command(line: str) -> Optional[dict]:
    line = line.strip()
    if not line:
        return None
    try:
        data = json.loads(line)
    except json.JSONDecodeError:
        return None
    return data if isinstance(data, dict) else None


def watch_stdin(stream, stop: threading.Event) -> None:
    """Set `stop` on `quit` or EOF."""
    for line in stream:
        command = read_command(line)
        if command and command.get("cmd") == "quit":
            break
    stop.set()


def wait_for_files(stream, emit_fn: Emit) -> Optional[Dict[str, str]]:
    """Block until a `set_files` command arrives. Returns None on quit/EOF."""
    for line in stream:
        command = read_command(line)
        if not command:
            continue
        if command.get("cmd") == "quit":
            return None
        if command.get("cmd") == "set_files":
            return parse_file_list(command.get("files") or [], emit_fn)
    return None


# --- Entry points -----------------------------------------------------------------


def requirement_report(pyusb_available: bool, libusb_path: Optional[str]) -> dict:
    """What this python is missing to run the adapter. Lists every gap, not just the first."""
    missing = []
    if not pyusb_available:
        missing.append("pyusb")
    if libusb_path is None:
        missing.append("libusb")
    if missing:
        return {"ok": False, "missing": missing, "message": "Missing: " + ", ".join(missing)}
    return {"ok": True, "missing": []}


def find_libusb() -> Optional[str]:
    """Path of a loadable libusb, checked without pyusb so both gaps can be reported."""
    import ctypes
    import ctypes.util

    for path in [*LIBUSB_CANDIDATES, ctypes.util.find_library("usb-1.0")]:
        if not path:
            continue
        try:
            ctypes.CDLL(path)
        except OSError:
            continue
        return path
    return None


def main_check() -> int:
    import importlib.util

    report = requirement_report(importlib.util.find_spec("usb") is not None, find_libusb())
    if report["ok"]:
        # Both pieces exist: confirm pyusb can actually drive this libusb.
        try:
            _backend, path = load_backend()
        except RuntimeError as exc:
            report = {"ok": False, "missing": ["libusb"], "message": str(exc)}
        else:
            report.update(python=platform.python_version(), arch=platform.machine(), libusb=path)
    print(json.dumps(report), flush=True)
    return 0 if report["ok"] else 1


def main_watch() -> int:
    try:
        backend, _path = load_backend()
    except RuntimeError as exc:
        emit("fatal", message=str(exc))
        return 1
    stop = threading.Event()
    threading.Thread(target=watch_stdin, args=(sys.stdin, stop), daemon=True).start()
    watch(lambda: pyusb_enumerate(backend), emit, stop)
    return 0


def main_serve() -> int:
    try:
        backend, _path = load_backend()
    except RuntimeError as exc:
        emit("fatal", message=str(exc))
        return 1

    files = wait_for_files(sys.stdin, emit)
    if files is None:
        return 0
    emit("ready", count=len(files))
    debug = debug_enabled()
    if debug:
        emit("log", message="Debug logging enabled (PASARELA_DEBUG)")

    import usb.core

    stop = threading.Event()
    threading.Thread(target=watch_stdin, args=(sys.stdin, stop), daemon=True).start()
    serve(
        files,
        emit,
        stop,
        find_device=lambda: usb.core.find(idVendor=DBI_VID, idProduct=DBI_PID, backend=backend),
        open_transport=PyUsbTransport,
        debug=debug,
    )
    return 0


def main(argv: List[str]) -> int:
    if "--check" in argv:
        return main_check()
    if "--watch" in argv:
        return main_watch()
    return main_serve()


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
