"""One YouTube Music request per process. stdin is private, stdout is the
Tonearm protocol (one JSON line, optionally followed by the audio body).
Never return a provider error string, cookie, request header or stream URL.
"""
import contextlib
import io
import json
import re
import sys
import time
from urllib.parse import urlsplit

# The container installs pinned, architecture-independent packages here.
sys.path.insert(0, "/opt/tonearm-ytmusic")
PAGE = 50
ORIGIN = "https://music.youtube.com"


class Failure(Exception):
    """Only fixed, non-sensitive error codes cross the worker boundary."""


def music(cookie):
    from ytmusicapi import YTMusic
    from ytmusicapi.helpers import initialize_headers, get_authorization, sapisid_from_cookie

    headers = initialize_headers()
    headers.update({
        "cookie": cookie,
        "x-goog-authuser": "0",
        "authorization": get_authorization(sapisid_from_cookie(cookie) + " " + ORIGIN),
    })
    return YTMusic(auth=headers)


def account(client):
    try:
        info = client.get_account_info()
        name = info.get("channelHandle") or info.get("accountName")
        if not name:
            raise Failure("session")
        return {"name": name[:128]}
    except (KeyError, IndexError, TypeError):
        raise Failure("session") from None


def item(row, kind):
    if kind == "search":
        kind = {"song": "track", "video": "track", "album": "album",
                "artist": "artist", "playlist": "playlist"}.get(row.get("resultType"))
    if not kind:
        return None
    key = row.get("browseId")
    if kind == "track":
        key = row.get("videoId")
    elif kind == "playlist":
        key = row.get("playlistId") or key
    title = row.get("title") or row.get("artist") or row.get("name")
    if not key or not title:
        return None
    artists = ", ".join(a["name"] for a in row.get("artists") or [] if a.get("name"))
    thumb = (row.get("thumbnails") or [{}])[-1].get("url")
    return {"id": key, "kind": kind, "title": title, "subtitle": artists or None,
            "seconds": row.get("duration_seconds"), "artwork": thumb,
            "available": row.get("isAvailable") is not False}


def catalogue(client, req):
    kind, offset = req["kind"], req.get("offset", 0)
    end = offset + PAGE
    key = req.get("id")
    if kind == "search":
        rows = client.search(req["q"], limit=PAGE)
    elif kind == "artist":
        artist = client.get_artist(key)
        rows = []
        for section, category in (("songs", "song"), ("albums", "album"), ("singles", "album")):
            for row in (artist.get(section) or {}).get("results") or []:
                rows.append(dict(row, resultType=category))
        kind = "search"
    elif kind == "album":
        rows, kind = client.get_album(key)["tracks"], "track"
    elif kind == "playlist":
        rows, kind = client.get_playlist(key, limit=end + 1)["tracks"], "track"
    elif kind == "liked":
        rows, kind = client.get_liked_songs(limit=end + 1)["tracks"], "track"
    else:
        fetch, kind = {
            "tracks": (client.get_library_songs, "track"),
            "playlists": (client.get_library_playlists, "playlist"),
            "albums": (client.get_library_albums, "album"),
            "artists": (client.get_library_artists, "artist"),
        }[kind]
        rows = fetch(limit=end + 1)
    return {"items": [x for row in rows[offset:end] if (x := item(row, kind))],
            "more": req["kind"] != "search" and len(rows) > end}


def session_jar(cookie):
    # Limit the caller-supplied YouTube session to YouTube, in memory only.
    jar = io.StringIO()
    jar.write("# Netscape HTTP Cookie File\n")
    for pair in cookie.split(";"):
        name, sep, value = pair.strip().partition("=")
        if sep and name and value:
            jar.write(f".youtube.com\tTRUE\t/\tTRUE\t0\t{name}\t{value}\n")
    jar.seek(0)
    return jar


def audio(req, send, out):
    from yt_dlp import YoutubeDL
    from yt_dlp.networking import Request
    from yt_dlp.networking.exceptions import HTTPError

    # Use the resolver's supported direct, clear AAC formats. No alternative
    # credentials, proof generator or external plugins on a rejected request.
    fmt = "bestaudio[ext=m4a][protocol=https][acodec=mp4a.40.2]"
    if req["quality"] == "normal":
        fmt += "[abr<=160]"
    options = {
        "format": fmt, "noplaylist": True, "quiet": True, "no_warnings": True,
        "cachedir": False, "socket_timeout": 12, "retries": 0, "extractor_retries": 0,
        "js_runtimes": {"node": {}}, "proxy": "",
        "cookiefile": session_jar(req["cookie"]),
    }
    with YoutubeDL(options) as dl:
        info = dl.extract_info(f"{ORIGIN}/watch?v={req['id']}", download=False)
        url = info.get("url") or ""
        parsed = urlsplit(url)
        if (info.get("id") != req["id"] or info.get("is_live") or info.get("has_drm")
                or info.get("acodec") != "mp4a.40.2" or info.get("vcodec") != "none"
                or parsed.scheme != "https" or not (parsed.hostname or "").endswith(".googlevideo.com")):
            raise Failure("format")
        headers = {k: v for k, v in info.get("http_headers", {}).items()
                   if k.lower() in ("accept", "accept-language", "user-agent", "origin", "referer")}
        if req.get("range"):
            headers["Range"] = req["range"]
        # Honour the same availability time as yt-dlp's file downloader.
        # A newly resolved URL may not yet be valid when extraction ends.
        delay = (info.get("available_at") or 0) - int(time.time())
        if delay > 0:
            time.sleep(delay)
        try:
            response = dl.urlopen(Request(url, headers=headers))
        except HTTPError as error:
            raise Failure({403: "denied", 416: "range", 429: "limited"}.get(error.status, "stream")) from None
        with response:
            if (response.status not in (200, 206)
                    or response.headers.get("Content-Type", "").split(";")[0] != "audio/mp4"):
                raise Failure("format")
            length = int(response.headers["Content-Length"])
            part = response.headers.get("Content-Range")
            if response.status == 206:
                match = re.fullmatch(r"bytes (\d+)-(\d+)/(\d+)", part or "")
                if not match or int(match[2]) - int(match[1]) + 1 != length:
                    raise Failure("range")
            elif part:
                raise Failure("range")
            first = response.read(min(length, 16384))
            if not first:
                raise Failure("stream")
            send({"length": length, "range": part,
                  "bitrate": round(info.get("abr") or info.get("tbr") or 0),
                  "rate": info.get("asr")})
            out.write(first)
            out.flush()
            remaining = length - len(first)
            while remaining:
                chunk = response.read(min(remaining, 65536))
                if not chunk:
                    raise Failure("stream")
                out.write(chunk)
                remaining -= len(chunk)


def run(req, out):
    started = False

    def send(data):
        nonlocal started
        out.write(json.dumps(data, ensure_ascii=True).encode() + b"\n")
        out.flush()
        started = True

    try:
        client = music(req["cookie"])
        if req["kind"] == "login":
            send(account(client))
        elif req["kind"] == "stream":
            # Never silently downgrade an expired login to public access.
            account(client)
            audio(req, send, out)
        else:
            send(catalogue(client, req))
        return 0
    except Exception as error:
        if not started:
            code = "stream" if req["kind"] == "stream" else "catalogue"
            if isinstance(error, Failure):
                code = error.args[0]
            elif isinstance(error, ImportError):
                code = "setup"
            elif isinstance(error, KeyError) or "401" in str(error):
                code = "session"
            elif "403" in str(error) or "PO Token" in str(error):
                code = "denied"
            elif "429" in str(error):
                code = "limited"
            send({"error": code})
        return 1


if __name__ == "__main__":
    wire = sys.stdout.buffer
    with contextlib.redirect_stdout(sys.stderr):
        sys.exit(run(json.load(sys.stdin), wire))
