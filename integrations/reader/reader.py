#!/usr/bin/env python3
"""A paired Tonearm reader. Never store or replay missed playback requests."""

import argparse
import getpass
import json
import os
import queue
import re
import sys
import threading
import time
import urllib.error
import urllib.parse
import urllib.request

CARD = re.compile(r"(?:tonearm://card/)?[0-9a-f]{32}")


class NoRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, *args):
        return None


class Reader:
    def __init__(self, base, key):
        url = urllib.parse.urlsplit(base)
        if (
            url.scheme not in {"https", "http"}
            or not url.hostname
            or url.username is not None
            or url.query
            or url.fragment
        ):
            raise ValueError("Enter the base URL of the Tonearm server.")
        if not re.fullmatch(r"tar_[a-zA-Z0-9_-]{43}", key):
            raise ValueError("Enter a reader key from Tonearm.")
        self.url = base.rstrip("/") + "/api/v1/jukebox/reader"
        self.key = key
        self.http = urllib.request.build_opener(NoRedirect)

    def call(self, body=None):
        data = None if body is None else json.dumps(body).encode()
        request = urllib.request.Request(
            self.url,
            data=data,
            headers={
                "Authorization": "Bearer " + self.key,
                "Content-Type": "application/json",
            },
        )
        with self.http.open(request, timeout=22) as response:
            return json.load(response)

    def edge(self, value, when):
        if value and not CARD.fullmatch(value):
            return "Unknown card"
        try:
            # Resynchronize after an ambiguous response. Only the next physical
            # edge may cause a POST. Use the original elapsed time for freshness.
            state = self.call()
            age = time.monotonic() - when
            if age > 9:
                return "Discarded stale scan"
            if bool(value) == state["present"]:
                return "Held" if value else "Ready"
            result = self.call(
                {
                    "card": value or None,
                    "sequence": state["sequence"] + 1,
                    "observedAt": state["serverMs"] - round(age * 1000),
                }
            )
            return result["action"]
        except urllib.error.HTTPError as error:
            return f"Scan rejected (HTTP {error.code}). Check pairing, card and output."
        except (OSError, ValueError, KeyError):
            return "Server unavailable. Remove the card and scan again."


def run_nfc(reader, device):
    """Use URI records only. UID, tag text and external URLs confer no access."""
    try:
        import nfc
    except ImportError:
        sys.exit("Install nfcpy in the reader environment for --nfc.")

    def present(tag):
        when = time.monotonic()
        records = tag.ndef.records if tag.ndef else []
        uri = getattr(records[0], "uri", None) if len(records) == 1 else None
        print(reader.edge(uri, when) if uri else "No Tonearm URI", flush=True)
        return True

    def removed(_tag):
        print(reader.edge("", time.monotonic()), flush=True)

    with nfc.ContactlessFrontend(device) as clf:
        while clf.connect(rdwr={"on-connect": present, "on-release": removed}):
            pass


def run_input(reader, scanner):
    """Read newline-delimited tag events, or debounced keyboard-wedge scans."""
    events = queue.Queue(maxsize=32)

    def capture():
        for line in sys.stdin:
            try:
                events.put_nowait((line.strip(), time.monotonic()))
            except queue.Full:
                print("Reader busy. Remove the card and scan again.", file=sys.stderr)
        events.put(None)

    threading.Thread(target=capture, daemon=True).start()
    last, seen = None, 0
    while (event := events.get()) is not None:
        value, when = event
        repeat = value == last and when - seen < 2
        last, seen = value, when
        if scanner and value and repeat:
            continue
        if scanner and value and CARD.fullmatch(value):
            # One complete scan is a distinct presentation. Never release a
            # physical NFC tag on a timer.
            reader.edge("", when)
        print(reader.edge(value, when), flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("server", help="Base URL of your server")
    group = parser.add_mutually_exclusive_group()
    group.add_argument(
        "--scanner",
        action="store_true",
        help="One QR code per line from a keyboard scanner",
    )
    group.add_argument(
        "--nfc", nargs="?", const="usb", help="NFC device path for nfcpy (default usb)"
    )
    args = parser.parse_args()
    key = os.environ.get("TONEARM_READER_KEY") or getpass.getpass("Reader key: ")
    try:
        reader = Reader(args.server, key)
    except ValueError as err:
        parser.error(str(err))
    if args.nfc:
        run_nfc(reader, args.nfc)
    else:
        run_input(reader, args.scanner)


if __name__ == "__main__":
    main()
