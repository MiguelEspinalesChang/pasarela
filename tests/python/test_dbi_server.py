"""Tests for the Pasarela DBI adapter, using a fake USB transport (no hardware)."""

import io
import json
import os
import struct
import sys
import tempfile
import threading
import unittest
from unittest import mock
from contextlib import redirect_stdout

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
sys.path.insert(0, os.path.join(ROOT, "src-tauri", "resources"))

import dbi_server as dbi  # noqa: E402


def header(cmd_type, cmd_id, size, magic=b"DBI0"):
    return struct.pack("<4sIII", magic, cmd_type, cmd_id, size)


def request(cmd_id, size=0):
    return header(dbi.CMD_TYPE_REQUEST, cmd_id, size)


def ack(cmd_id=0, size=0):
    return header(dbi.CMD_TYPE_ACK, cmd_id, size)


def range_payload(name, offset, size, name_len=None):
    raw = name.encode("utf-8")
    return struct.pack("<IQI", size, offset, len(raw) if name_len is None else name_len) + raw


class FakeTransport(dbi.Transport):
    """Replays scripted console messages and records everything the host writes.

    When the script runs out, it sets the stop event and reports a timeout,
    so the session loop ends the same way a user-initiated stop would.
    """

    def __init__(self, inbound, stop, short_write_at=None):
        self.inbound = list(inbound)
        self.stop = stop
        self.writes = []
        self.closed = False
        self.short_write_at = short_write_at

    def read(self, size, timeout_ms):
        if not self.inbound:
            self.stop.set()
            raise dbi.TransportTimeout()
        item = self.inbound.pop(0)
        if isinstance(item, Exception):
            raise item
        return item

    def write(self, data, timeout_ms):
        index = len(self.writes)
        self.writes.append(bytes(data))
        if self.short_write_at == index:
            return len(data) - 1
        return len(data)

    def close(self):
        self.closed = True


class Recorder:
    def __init__(self):
        self.events = []

    def __call__(self, event, **fields):
        self.events.append({"event": event, **fields})

    def names(self):
        return [e["event"] for e in self.events]

    def of(self, name):
        return [e for e in self.events if e["event"] == name]


class SessionTestCase(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.path = os.path.join(self.tmp.name, "game.nsp")
        self.content = bytes(range(256)) * 16  # 4 KiB
        with open(self.path, "wb") as f:
            f.write(self.content)
        self.files = {"game.nsp": self.path, "other.xci": self.path}
        self.stop = threading.Event()
        self.rec = Recorder()

    def run_session(self, inbound, **kwargs):
        self.transport = FakeTransport(inbound, self.stop, **kwargs)
        session = dbi.Session(self.transport, self.files, self.rec, self.stop)
        return session.run()


class ListTests(SessionTestCase):
    def test_list_sends_header_waits_ack_then_newline_terminated_names(self):
        result = self.run_session([request(dbi.CMD_ID_LIST), ack(dbi.CMD_ID_LIST)])

        body = b"game.nsp\nother.xci\n"
        self.assertEqual(result, dbi.SESSION_STOPPED)
        self.assertEqual(
            self.transport.writes,
            [header(dbi.CMD_TYPE_RESPONSE, dbi.CMD_ID_LIST, len(body)), body],
        )
        self.assertEqual(self.rec.of("list"), [{"event": "list", "count": 2}])

    def test_empty_list_sends_zero_size_and_no_body(self):
        self.files = {}
        self.run_session([request(dbi.CMD_ID_LIST)])

        self.assertEqual(
            self.transport.writes, [header(dbi.CMD_TYPE_RESPONSE, dbi.CMD_ID_LIST, 0)]
        )

    def test_invalid_ack_resets_session(self):
        result = self.run_session([request(dbi.CMD_ID_LIST), header(dbi.CMD_TYPE_ACK, 3, 0, b"XXXX")])

        self.assertEqual(result, dbi.SESSION_RESET)
        self.assertIn("invalid ACK", self.rec.of("error")[0]["message"])

    def test_ack_with_unexpected_type_is_accepted_with_a_warning(self):
        # dbibackend never checks the ACK type, so a real console may send another one.
        result = self.run_session(
            [request(dbi.CMD_ID_LIST), header(dbi.CMD_TYPE_RESPONSE, dbi.CMD_ID_LIST, 0)]
        )

        self.assertEqual(result, dbi.SESSION_STOPPED)
        self.assertEqual(self.transport.writes[-1], b"game.nsp\nother.xci\n")
        self.assertEqual(self.rec.of("error"), [])
        self.assertIn("unexpected ACK type RESPONSE", self.rec.of("log")[0]["message"])
        self.assertEqual(self.rec.of("list"), [{"event": "list", "count": 2}])


class FileRangeTests(SessionTestCase):
    def range_request(self, payload):
        return [request(dbi.CMD_ID_FILE_RANGE, len(payload)), payload]

    def test_serves_requested_range(self):
        payload = range_payload("game.nsp", offset=100, size=1000)
        result = self.run_session(self.range_request(payload) + [ack(dbi.CMD_ID_FILE_RANGE)])

        self.assertEqual(result, dbi.SESSION_STOPPED)
        self.assertEqual(
            self.transport.writes,
            [
                header(dbi.CMD_TYPE_ACK, dbi.CMD_ID_FILE_RANGE, len(payload)),
                header(dbi.CMD_TYPE_RESPONSE, dbi.CMD_ID_FILE_RANGE, 1000),
                self.content[100:1100],
            ],
        )
        self.assertEqual(self.rec.names(), ["range", "progress", "range_done"])
        self.assertEqual(self.rec.of("range")[0], {"event": "range", "name": "game.nsp", "offset": 100, "size": 1000})
        self.assertEqual(self.rec.of("progress")[0]["bytes"], 1000)

    def test_large_range_is_sent_in_one_mib_chunks(self):
        big = os.path.join(self.tmp.name, "big.nsp")
        with open(big, "wb") as f:
            f.write(b"\xab" * (dbi.CHUNK_SIZE * 2 + 10))
        self.files = {"big.nsp": big}
        size = dbi.CHUNK_SIZE * 2 + 10
        payload = range_payload("big.nsp", 0, size)
        self.run_session(self.range_request(payload) + [ack()])

        chunks = self.transport.writes[2:]
        self.assertEqual([len(c) for c in chunks], [dbi.CHUNK_SIZE, dbi.CHUNK_SIZE, 10])
        self.assertEqual([e["bytes"] for e in self.rec.of("progress")], [dbi.CHUNK_SIZE, dbi.CHUNK_SIZE * 2, size])

    def test_unknown_file_emits_error_and_resets_without_response(self):
        payload = range_payload("missing.nsp", 0, 10)
        result = self.run_session(self.range_request(payload))

        self.assertEqual(result, dbi.SESSION_RESET)
        self.assertIn("unknown file: missing.nsp", self.rec.of("error")[0]["message"])
        # Only the ACK was written: no RESPONSE promising bytes we cannot send.
        self.assertEqual(len(self.transport.writes), 1)

    def test_range_outside_file_is_rejected_before_response(self):
        payload = range_payload("game.nsp", offset=4000, size=200)
        result = self.run_session(self.range_request(payload))

        self.assertEqual(result, dbi.SESSION_RESET)
        self.assertIn("outside game.nsp", self.rec.of("error")[0]["message"])
        self.assertEqual(len(self.transport.writes), 1)

    def test_non_regular_file_is_rejected_without_blocking(self):
        # A FIFO swapped into the list must not hang the session in open().
        fifo = os.path.join(self.tmp.name, "pipe.nsp")
        os.mkfifo(fifo)
        self.files = {"pipe.nsp": fifo}
        result = self.run_session(self.range_request(range_payload("pipe.nsp", 0, 1)))

        self.assertEqual(result, dbi.SESSION_RESET)
        self.assertIn("not a regular file", self.rec.of("error")[0]["message"])
        self.assertEqual(len(self.transport.writes), 1)

    def test_file_replaced_after_it_was_added_is_not_served(self):
        # The list remembers which file the user picked; a later swap (even via a
        # replaced parent folder) must not change what the console can read.
        st = os.stat(self.path)
        self.files = {"game.nsp": dbi.FileRef(self.path, st.st_dev, st.st_ino)}
        private = os.path.join(self.tmp.name, "private.txt")
        with open(private, "wb") as f:
            f.write(b"secret" * 1000)
        os.remove(self.path)
        os.symlink(private, self.path)

        result = self.run_session(self.range_request(range_payload("game.nsp", 0, 6)))

        self.assertEqual(result, dbi.SESSION_RESET)
        self.assertIn("changed since it was added", self.rec.of("error")[0]["message"])
        self.assertEqual(len(self.transport.writes), 1)

    def test_unchanged_file_with_identity_is_served(self):
        st = os.stat(self.path)
        self.files = {"game.nsp": dbi.FileRef(self.path, st.st_dev, st.st_ino)}
        self.run_session(self.range_request(range_payload("game.nsp", 0, 4096)) + [ack()])

        self.assertEqual(self.rec.of("error"), [])
        self.assertEqual(b"".join(self.transport.writes[2:]), self.content)

    def test_non_utf8_name_resets_session(self):
        payload = struct.pack("<IQI", 1, 0, 2) + b"\xff\xfe"
        result = self.run_session(self.range_request(payload))

        self.assertEqual(result, dbi.SESSION_RESET)
        self.assertIn("UTF-8", self.rec.of("error")[0]["message"])

    def test_truncated_payload_resets_session(self):
        payload = range_payload("game.nsp", 0, 10)
        result = self.run_session([request(dbi.CMD_ID_FILE_RANGE, len(payload)), payload[:-3]])

        self.assertEqual(result, dbi.SESSION_RESET)
        self.assertIn("expected", self.rec.of("error")[0]["message"])

    def test_payload_size_out_of_bounds_is_rejected(self):
        result = self.run_session([request(dbi.CMD_ID_FILE_RANGE, 8)])

        self.assertEqual(result, dbi.SESSION_RESET)
        self.assertEqual(self.transport.writes, [])

    def test_name_len_trims_trailing_bytes(self):
        payload = range_payload("game.nsp", 0, 4) + b"\x00garbage"
        self.run_session(self.range_request(payload) + [ack()])

        self.assertEqual(self.rec.of("range")[0]["name"], "game.nsp")

    def test_short_read_reports_error(self):
        payload = range_payload("game.nsp", 0, 100)
        inbound = self.range_request(payload) + [ack()]
        self.transport = FakeTransport(inbound, self.stop)
        session = dbi.Session(self.transport, self.files, self.rec, self.stop)
        os.truncate(self.path, 0)
        # Simulate the file shrinking between the size check and the read.
        real_fstat = os.fstat

        def stale_fstat(fd):
            st = real_fstat(fd)
            return type("S", (), {"st_mode": st.st_mode, "st_size": 4096})()

        with mock.patch.object(dbi.os, "fstat", stale_fstat):
            result = session.run()

        self.assertEqual(result, dbi.SESSION_RESET)
        self.assertIn("short read", self.rec.of("error")[0]["message"])

    def test_short_write_is_treated_as_disconnect(self):
        payload = range_payload("game.nsp", 0, 100)
        result = self.run_session(self.range_request(payload) + [ack()], short_write_at=2)

        self.assertEqual(result, dbi.SESSION_DISCONNECTED)
        self.assertIn("short write", self.rec.of("error")[0]["message"])

    def test_file_done_once_every_byte_was_served(self):
        size = len(self.content)
        inbound = []
        for offset, length in ((0, 1024), (1024, size - 1024)):
            inbound += self.range_request(range_payload("game.nsp", offset, length)) + [ack()]
        self.run_session(inbound)

        self.assertEqual(self.rec.names()[-1], "file_done")
        self.assertEqual(self.rec.of("file_done"), [{"event": "file_done", "name": "game.nsp", "size": size}])

    def test_file_done_with_out_of_order_and_repeated_ranges(self):
        size = len(self.content)
        inbound = []
        for offset, length in ((size - 96, 96), (0, 2048), (0, 512), (2048, size - 2048 - 96)):
            inbound += self.range_request(range_payload("game.nsp", offset, length)) + [ack()]
        self.run_session(inbound)

        self.assertEqual(len(self.rec.of("file_done")), 1)

    def test_no_file_done_while_bytes_are_missing(self):
        size = len(self.content)
        inbound = []
        for offset, length in ((0, 1024), (2048, size - 2048)):
            inbound += self.range_request(range_payload("game.nsp", offset, length)) + [ack()]
        self.run_session(inbound)

        self.assertEqual(self.rec.of("file_done"), [])

    def test_disconnect_mid_range(self):
        payload = range_payload("game.nsp", 0, 100)
        result = self.run_session(self.range_request(payload) + [dbi.TransportError("No such device")])

        self.assertEqual(result, dbi.SESSION_DISCONNECTED)


    def test_storage_error_mid_range_resets_session_with_context(self):
        class FailingFile(io.BytesIO):
            def read(self, size=-1):
                raise OSError(5, "Input/output error")

        payload = range_payload("game.nsp", offset=100, size=1000)
        with mock.patch.object(dbi.os, "fdopen", return_value=FailingFile()):
            result = self.run_session(self.range_request(payload) + [ack(dbi.CMD_ID_FILE_RANGE)])

        self.assertEqual(result, dbi.SESSION_RESET)
        self.assertEqual(
            self.rec.of("error"),
            [{"event": "error", "message": "cannot read game.nsp at offset 100: Input/output error"}],
        )


class SessionLoopTests(SessionTestCase):
    def test_exit_command_replies_and_ends_session(self):
        result = self.run_session([request(dbi.CMD_ID_EXIT)])

        self.assertEqual(result, dbi.SESSION_EXIT)
        self.assertEqual(self.transport.writes, [header(dbi.CMD_TYPE_RESPONSE, dbi.CMD_ID_EXIT, 0)])
        self.assertEqual(self.rec.names(), ["exit"])

    def test_headers_with_bad_magic_or_non_request_type_are_ignored(self):
        result = self.run_session(
            [header(0, dbi.CMD_ID_LIST, 0, b"NOPE"), header(dbi.CMD_TYPE_ACK, dbi.CMD_ID_LIST, 0), b"short"]
        )

        self.assertEqual(result, dbi.SESSION_STOPPED)
        self.assertEqual(self.transport.writes, [])

    def test_usb_error_while_idle_reports_disconnect(self):
        result = self.run_session([dbi.TransportError("pipe error")])

        self.assertEqual(result, dbi.SESSION_DISCONNECTED)

    def test_usb_error_while_idle_is_not_reported_as_an_error(self):
        # Leaving DBIbackend or unplugging between requests surfaces as an I/O error.
        self.run_session([dbi.TransportError("[Errno 5] Input/Output Error")])

        self.assertEqual(self.rec.of("error"), [])
        self.assertIn("Input/Output Error", self.rec.of("log")[0]["message"])

    def test_stop_without_console_returns_promptly(self):
        self.stop.set()
        result = self.run_session([])

        self.assertEqual(result, dbi.SESSION_STOPPED)


class DebugTests(SessionTestCase):
    def run_debug(self, inbound):
        self.transport = FakeTransport(inbound, self.stop)
        return dbi.Session(self.transport, self.files, self.rec, self.stop, debug=True).run()

    def logs(self):
        return [e["message"] for e in self.rec.of("log")]

    def test_debug_logs_every_header_in_and_out(self):
        self.run_debug([request(dbi.CMD_ID_LIST), ack(dbi.CMD_ID_LIST)])

        self.assertEqual(
            self.logs(),
            [
                "rx REQUEST LIST size=0",
                "tx RESPONSE LIST size=19",
                "rx ACK LIST size=0",
            ],
        )

    def test_debug_logs_file_range_payload(self):
        payload = range_payload("game.nsp", offset=100, size=1000)
        self.run_debug(
            [request(dbi.CMD_ID_FILE_RANGE, len(payload)), payload, ack(dbi.CMD_ID_FILE_RANGE)]
        )

        self.assertIn("range name='game.nsp' offset=100 size=1000 name_len=8", self.logs())

    def test_debug_logs_ignored_headers(self):
        self.run_debug([header(0, dbi.CMD_ID_LIST, 0, b"NOPE"), b"short"])

        self.assertEqual(
            self.logs(),
            ["ignored header: magic=b'NOPE' type=0 cmd=3 size=0", "ignored 5 bytes (not a header)"],
        )

    def test_no_debug_output_by_default(self):
        self.run_session([request(dbi.CMD_ID_LIST), ack(dbi.CMD_ID_LIST), b"short"])

        self.assertEqual(self.rec.names(), ["list"])

    def test_debug_flag_from_environment(self):
        for value, expected in (("1", True), ("true", True), ("yes", True), ("0", False), ("", False)):
            self.assertEqual(dbi.debug_enabled({"PASARELA_DEBUG": value}), expected, value)
        self.assertFalse(dbi.debug_enabled({}))


class ServeTests(unittest.TestCase):
    def test_waiting_is_emitted_once_then_connects_and_reconnects(self):
        stop = threading.Event()
        rec = Recorder()
        devices = iter([None, None, "dev", "dev"])
        sessions = []

        def open_transport(device):
            # First session: USB error. Second session: script ends -> stop.
            inbound = [dbi.TransportError("unplugged")] if not sessions else []
            transport = FakeTransport(inbound, stop)
            sessions.append(transport)
            return transport

        real_interval = dbi.RECONNECT_INTERVAL_S
        dbi.RECONNECT_INTERVAL_S = 0
        try:
            dbi.serve({}, rec, stop, lambda: next(devices), open_transport)
        finally:
            dbi.RECONNECT_INTERVAL_S = real_interval

        self.assertEqual(rec.names(), ["waiting", "connected", "log", "disconnected", "connected"])
        self.assertTrue(all(t.closed for t in sessions))


class FileListTests(unittest.TestCase):
    def test_rejects_newlines_duplicates_and_malformed_entries(self):
        rec = Recorder()
        files = dbi.parse_file_list(
            [
                {"name": "a.nsp", "path": "/a"},
                {"name": "bad\nname.nsp", "path": "/b"},
                {"name": "a.nsp", "path": "/c"},
                {"name": "c.nsp"},
                "junk",
            ],
            rec,
        )

        self.assertEqual(files, {"a.nsp": "/a"})
        self.assertEqual(len(rec.of("error")), 4)


class StdinTests(unittest.TestCase):
    def test_wait_for_files_returns_list_and_ignores_noise(self):
        stream = io.StringIO('garbage\n\n{"cmd":"set_files","files":[{"name":"a.nsp","path":"/a"}]}\n')
        self.assertEqual(dbi.wait_for_files(stream, Recorder()), {"a.nsp": "/a"})

    def test_wait_for_files_returns_none_on_quit_or_eof(self):
        self.assertIsNone(dbi.wait_for_files(io.StringIO('{"cmd":"quit"}\n'), Recorder()))
        self.assertIsNone(dbi.wait_for_files(io.StringIO(""), Recorder()))

    def test_watch_stdin_sets_stop_on_quit_and_on_eof(self):
        for text in ('{"cmd":"quit"}\n', ""):
            stop = threading.Event()
            dbi.watch_stdin(io.StringIO(text), stop)
            self.assertTrue(stop.is_set())


class WatcherTests(unittest.TestCase):
    def test_classification(self):
        self.assertEqual(dbi.classify_device(0x3000, lambda: None), "ready")
        self.assertEqual(dbi.classify_device(0x3000, lambda: "Resource busy"), "busy")
        self.assertEqual(dbi.classify_device(0x2000, lambda: None), "wrong_mode")

    def test_device_item_never_touches_a_console_outside_dbibackend(self):
        # In MTP mode the console belongs to the MTP browser: no claim, no descriptor reads.
        touched = []
        item = dbi.device_item(
            "1-4", 0x057E, 0x201D,
            try_claim=lambda: touched.append("claim"),
            read_serial=lambda: touched.append("serial") or "X",
        )
        self.assertEqual(touched, [])
        self.assertEqual(
            item, {"id": "1-4", "vid": "057e", "pid": "201d", "state": "wrong_mode", "serial": None}
        )

    def test_device_item_reads_a_dbibackend_console(self):
        item = dbi.device_item(
            "1-4", 0x057E, 0x3000, try_claim=lambda: None, read_serial=lambda: "ABC"
        )
        self.assertEqual(
            item, {"id": "1-4", "vid": "057e", "pid": "3000", "state": "ready", "serial": "ABC"}
        )

    def test_emits_first_scan_and_only_changes(self):
        stop = threading.Event()
        rec = Recorder()
        a = [{"id": "1-3", "state": "ready"}]
        scans = iter([[], a, a, []])

        def enumerate_devices():
            try:
                return next(scans)
            except StopIteration:
                stop.set()
                return []

        dbi.watch(enumerate_devices, rec, stop, interval_s=0)

        self.assertEqual([e["items"] for e in rec.of("devices")], [[], a, []])


class SpanTests(unittest.TestCase):
    def test_empty_ranges_add_nothing(self):
        self.assertEqual(dbi.add_span([(0, 10)], 50, 50), [(0, 10)])

    def test_merges_neighbours(self):
        spans = dbi.add_span([(0, 10), (20, 30)], 10, 20)
        self.assertEqual(spans, [(0, 30)])

    def test_fragment_count_is_capped(self):
        # A hostile peer asking for 1-byte ranges at distinct offsets cannot grow state forever.
        spans = []
        for i in range(dbi.MAX_SPANS + 500):
            spans = dbi.add_span(spans, i * 2, i * 2 + 1)
        self.assertEqual(len(spans), dbi.MAX_SPANS)

    def test_zero_size_requests_do_not_grow_session_state(self):
        files = {"game.nsp": __file__}
        rec = Recorder()
        session = dbi.Session(FakeTransport([], threading.Event()), files, rec, threading.Event())
        for offset in range(1000):
            session._track_served("game.nsp", offset, 0, 10_000)
        self.assertEqual(session.served.get("game.nsp", []), [])


class FileIdentityListTests(unittest.TestCase):
    def test_identity_is_kept_from_set_files(self):
        files = dbi.parse_file_list([{"name": "a.nsp", "path": "/x/a.nsp", "dev": 7, "ino": 42}], lambda *a, **k: None)
        self.assertEqual(files["a.nsp"], "/x/a.nsp")
        self.assertEqual((files["a.nsp"].dev, files["a.nsp"].ino), (7, 42))

    def test_entries_without_identity_still_work(self):
        files = dbi.parse_file_list([{"name": "a.nsp", "path": "/x/a.nsp"}], lambda *a, **k: None)
        self.assertIsNone(files["a.nsp"].ino)


class NameTests(unittest.TestCase):
    def test_control_characters_are_invalid(self):
        self.assertFalse(dbi.valid_name("bad\x1b[31m.nsp"))
        self.assertFalse(dbi.valid_name("tab\there.nsp"))
        self.assertTrue(dbi.valid_name("ポケモン Café.nsp"))


class RequirementReportTests(unittest.TestCase):
    def test_everything_present_is_ok(self):
        report = dbi.requirement_report(pyusb_available=True, libusb_path="/opt/homebrew/lib/libusb-1.0.dylib")

        self.assertEqual(report, {"ok": True, "missing": []})

    def test_lists_every_missing_piece_not_only_the_first(self):
        report = dbi.requirement_report(pyusb_available=False, libusb_path=None)

        self.assertFalse(report["ok"])
        self.assertEqual(report["missing"], ["pyusb", "libusb"])
        self.assertEqual(report["message"], "Missing: pyusb, libusb")

    def test_only_libusb_missing(self):
        report = dbi.requirement_report(pyusb_available=True, libusb_path=None)

        self.assertEqual(report["missing"], ["libusb"])


class EmitTests(unittest.TestCase):
    def test_emit_writes_one_json_line(self):
        out = io.StringIO()
        with redirect_stdout(out):
            dbi.emit("range", name="juego ñ.nsp", offset=0, size=5)

        self.assertEqual(
            json.loads(out.getvalue()), {"event": "range", "name": "juego ñ.nsp", "offset": 0, "size": 5}
        )
        self.assertTrue(out.getvalue().endswith("\n"))


if __name__ == "__main__":
    unittest.main()
