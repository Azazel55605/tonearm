"""Paired reader tests with no hardware or network connection."""

import io
import unittest
from contextlib import redirect_stdout
from types import SimpleNamespace
from unittest.mock import MagicMock, Mock, call, patch

import reader

URI = "tonearm://card/" + "a" * 32


class ReaderTests(unittest.TestCase):
    def setUp(self):
        self.client = reader.Reader("https://example.test/music/", "tar_" + "x" * 43)
        self.client.call = Mock()
        self.idle = {"present": False, "sequence": 8, "serverMs": 30000}

    def test_requires_reader_key_and_rejects_foreign_codes_before_io(self):
        with self.assertRaises(ValueError):
            reader.Reader("https://example.test", "tah_" + "x" * 43)
        for value in ("https://example.test", URI + "?room=elsewhere", "A" * 32):
            self.assertEqual(self.client.edge(value, 0), "Unknown card")
        self.client.call.assert_not_called()

    @patch("reader.time.monotonic", return_value=15)
    def test_preserves_event_time_and_does_not_retry_lost_ack(self, _clock):
        self.client.call.side_effect = [
            self.idle,
            TimeoutError(),
            dict(self.idle, present=True, sequence=9),
            dict(self.idle, present=True, sequence=9),
            {"action": "removed"},
            self.idle,
        ]
        self.assertIn("unavailable", self.client.edge(URI, 14))
        self.assertEqual(self.client.edge(URI, 15), "Held")
        self.assertEqual(self.client.edge("", 15), "removed")
        self.assertEqual(self.client.edge(URI, 3), "Discarded stale scan")
        self.assertEqual(
            self.client.call.call_args_list,
            [
                call(),
                call({"card": URI, "sequence": 9, "observedAt": 29000}),
                call(),
                call(),
                call({"card": None, "sequence": 10, "observedAt": 30000}),
                call(),
            ],
        )

    def test_keyboard_repeats_are_suppressed_until_quiet(self):
        device = Mock()
        with (
            patch("reader.sys.stdin", io.StringIO((URI + "\n") * 3)),
            patch("reader.time.monotonic", side_effect=[10, 11, 14]),
            redirect_stdout(io.StringIO()),
        ):
            reader.run_input(device, scanner=True)
        self.assertEqual(
            device.edge.call_args_list,
            [call("", 10), call(URI, 10), call("", 14), call(URI, 14)],
        )

    def test_tag_callbacks_require_one_uri_and_signal_physical_removal(self):
        device = Mock()
        nfc = MagicMock()
        frontend = nfc.ContactlessFrontend.return_value.__enter__.return_value
        frontend.connect.return_value = False
        with (
            patch.dict("sys.modules", {"nfc": nfc}),
            patch("reader.time.monotonic", return_value=123),
            redirect_stdout(io.StringIO()),
        ):
            reader.run_nfc(device, "usb")
            hooks = frontend.connect.call_args.kwargs["rdwr"]
            record = SimpleNamespace(uri=URI)
            tag = SimpleNamespace(ndef=SimpleNamespace(records=[record, record]))
            self.assertTrue(hooks["on-connect"](tag))
            device.edge.assert_not_called()
            tag.ndef.records = [record]
            self.assertTrue(hooks["on-connect"](tag))
            device.edge.assert_called_once_with(URI, 123)
            hooks["on-release"](tag)
            device.edge.assert_called_with("", 123)


if __name__ == "__main__":
    unittest.main()
