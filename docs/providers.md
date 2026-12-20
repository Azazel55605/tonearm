# Music providers

Open **Providers** in the server admin. Each source starts disabled. Enabling
a source makes it available to all server users. Profiles, linked accounts
and quality settings belong to each signed-in Tonearm user. Disabling a
source blocks new requests and keeps those settings. Unlinking removes the
current user's stored account, even while the source is disabled.

Use **Browse** to test a source. Play sends audio through the server into
your browser. Stop or close the browser panel to release the stream.
YouTube Music and TuneIn have a shared desktop and Android playback backend.
See the [app UI handoff](providers-app-ui.md) for search, browsing, metadata,
artwork, lyrics and queue actions. No Music Assistant installation is required.

Enable the [five additional providers](phase-12-providers.md) individually
in the admin. They appear under **Streaming** in the desktop and Android
apps and need no provider login. The device mixer also works offline.

The server stores per-user provider IDs and metadata separately from scanned
files. It caches cover thumbnails and retrieves lyrics on demand. A track
can appear in a mixed queue, Tonearm favourites and listening history. It
cannot be downloaded or added to a file playlist. Unlinking removes the
credentials and preferences. It leaves the user's metadata and listening
records in place for a later relink.

Local app playback uses one progressive request for a song and a live
reader for radio. Casting a YouTube Music track needs a seekable input for
receiver requests, conversion and video rendering. The server stages up to
128 MiB per track in a temporary file. Up to four inputs are reused for
five minutes to cover repeated requests. Active receivers retain their
files, and converted versions use the existing bounded receiver cache.
Internet Archive recordings share these four temporary slots, with a
512 MiB limit per recording. Allow temporary space on the server. Live
radio stays audio-only. Ambient sound is generated on demand and uses
the existing encoder only when rendering video.

## TuneIn Radio

Enable **TuneIn Radio** and search for a station, or choose Trending, Music,
Local, Talk or Sports. Add a public TuneIn username to list Presets. Leave
the field empty to use the directory. A username is enough. Never enter
your TuneIn password or email.

Local stations and regional availability depend on the server's Internet
connection. Tonearm uses the RadioTime directory used by TuneIn. This
interface can change. Direct MP3 and AAC streams are supported. Some
stations only offer HLS, require a subscription or block playback in a
particular country. The server tries alternative direct streams when a
station fails to open. Radio is live and has no seek bar in the API.
Station subtitles reflect the directory at the time of the request.
The live metadata endpoint also reads ICY titles when available.

## Additional radio, recordings and generated sound

The [expanded provider guide](phase-12-providers.md) lists collections, quality
choices and playback calls. SUNSHINE LIVE, ORF Sound and ARD Sounds use the
same live radio handling as TuneIn. ORF Sound also offers **Catch-up**
by broadcast day and **Podcasts** by station. ARD Sounds has **Programmes**
with shows and episodes.
Both use [seekable recordings](phase-12-providers.md#broadcaster-recordings)
that can expire or be unavailable at the server's location.
Internet Archive provides public recordings
and live concerts, with item credits and preferred FLAC or MP3 playback.
Ambient sound offers 34 sounds across nature, everyday environments and
synthesis. The [catalogue guide](ambient-mixer-ui-plan.md) describes the
additional layers, control metadata and per-sound presets.
The [mixer contract](ambient-v2.md) covers generated PCM up to
384 kHz / 32-bit, adjustable effects, local preview and receiver limits.
The [soundscapes guide](ambient-soundscapes.md) covers scene presets, stereo,
5.1 and 7.1 playback, receiver support and ambient backgrounds over music.
The server can stream a mix as PCM or render Listening Room or Visualizer
video on compatible receivers.

## TIDAL

The server needs an application registered with TIDAL. Review the
[TIDAL developer quick start](https://developer.tidal.com/documentation/api-sdk/api-sdk-quick-start).
Use ordinary developer credentials for catalogue search. TIDAL's
[public playback guidance](https://developer.tidal.com/documentation/api-sdk/api-sdk-overview)
describes previews through its official Player module. TIDAL's
[device login documentation](https://github.com/tidal-music/tidal-sdk-android/blob/main/auth/README.md#device-login)
currently limits device login to its own applications. The experimental
device grant and full-track relay here need separate authorisation from
TIDAL. A subscription or ordinary developer registration alone cannot
enable this flow. Tonearm ships without credentials.

Set the following environment variables on the **running container** and
restart it. On TrueNAS, edit the Custom App environment. Building the
image needs no account secrets. The Compose example has commented entries.

| Variable | Value |
|---|---|
| `TONEARM_TIDAL_CLIENT_ID` | The application's client ID |
| `TONEARM_TIDAL_CLIENT_SECRET` | Its client secret, kept on the server |
| `TONEARM_TIDAL_COUNTRY` | Optional two-letter country such as `DE` for catalogue search before login |

1. Enable TIDAL. With a country configured, open **Browse** to check
   catalogue search with client credentials. Results in this mode have
   no playback URL.
2. With device access, choose **Link TIDAL**. Open the approval link or
   enter the short code on another device at [link.tidal.com](https://link.tidal.com).
   Approve in TIDAL. The server finishes linking even if the page closes.
   Reopen Providers to resume a pending sign-in. Cancel discards that code
   and preserves saved preferences. A client without device access may be
   declined at this step.
3. Browse favourite tracks, artists, albums and playlists. The linked
   account determines the country. Choose High, Lossless (default) or Max.
   Quality is a request. The actual format depends on the track, the client
   and the subscription.

The server requests full tracks and rejects previews and protected
manifests. Direct files can use byte ranges when the upstream supports
them. Clear FLAC in supported DASH manifests uses FFmpeg to remove the
MP4 container without re-encoding. This path streams sequentially. Use the
full or NVIDIA image for DASH. The slim image omits FFmpeg.

The server encrypts access tokens, refresh tokens and device codes in
SQLite with a key derived from the application credentials. Keep your
client secret separate from database backups. After changing credentials,
unlink and link the account again. Unlinking deletes the local grant.
Manage authorised devices with TIDAL to revoke access there too.

## YouTube Music (experimental)

Use your own YouTube Premium or YouTube Music Premium account. This is
an unofficial integration. YouTube can change availability, expire a
session or reject playback even when the library loads. This version
runs without a proof-of-origin service. It reports access failures to
the caller.

The full and NVIDIA images include the worker and its dependencies. Use
your usual build and update the running TrueNAS Custom App to the new
image, keeping the existing `/config` mount. There are no additional
containers, ports or account settings in Compose. The slim image omits
this provider's runtime.

1. In the server admin, open **Providers → YouTube Music → Enable**.
2. Link your own signed-in session for `music.youtube.com`. Use only the
   Cookie value. It grants access to your account. Keep it out of chat,
   screenshots, logs and deployment files. Use the default account in a
   dedicated browser profile. The integration currently uses account 0.
   - On HTTPS or localhost, use the masked field and **Link YouTube Music**.
   - On plain HTTP, the admin shows a filename such as `ytmusic-1.txt`.
     Place a private, single-line file with that exact name in the config
     dataset mounted at `/config`. Make it readable by the server user.
     Choose **Link and remove file**. If validation fails the file remains,
     so correct or remove it. Exclude temporary credentials from backups.
3. Check that the account name is correct. Select **High** and **Test
   playback**. The test requests the first 4 KiB of a sample M4A and shows
   the stream's reported bitrate and sample rate. High requests the best
   available stereo AAC, typically 256 kbps for Premium. Normal prefers
   approximately 128 kbps. A lower bitrate can reflect track availability
   or account permissions. Successful linking verifies the session only.
4. Choose **Browse**. Search or open Tracks, Liked, Albums, Artists or
   Playlists. Play a complete song and seek in the browser. The server
   waits for the track's availability time and streams the original AAC.
   A new seek can take several seconds. The browser needs AAC in MP4.
5. If the session expires, use **Link again**. A failed replacement
   preserves the old link. **Unlink account** removes the local session.
   Use Google's account security settings to revoke that sign-in at Google.

The server stores each user's session in SQLite encrypted with AES-256-GCM.
The key is generated in `/config/ytmusic.key` on first link. Protect that
file and the config directory. A backup containing both the key and database
can recover the sessions. The helper receives secrets on an anonymous pipe.
It can open streams only for the signed-in user's selected track IDs.
There is no permanent audio cache or automatic session renewal.

For a native server build, install Python 3.11 or later, Node.js 24 and the
[pinned Python packages](../crates/tonearm-server/src/api/providers/ytmusic/requirements.txt)
in a dedicated virtual environment. Set `TONEARM_YTMUSIC_PYTHON` to the
absolute path to that environment's Python executable. Docker sets this
automatically. The helper uses [ytmusicapi](https://ytmusicapi.readthedocs.io/)
and [yt-dlp](https://github.com/yt-dlp/yt-dlp).

### Developer playback check

The sample is [Monkeys Spinning Monkeys by Kevin MacLeod](https://incompetech.com/music/royalty-free/index.html?isrc=USUAN1400011)
([CC BY 4.0](https://creativecommons.org/licenses/by/4.0/), 2:05).
Run the public check in Bash from a checkout with FFmpeg, ffprobe and
yt-dlp installed. The tested host also had Deno available to yt-dlp.
The command ignores local yt-dlp configuration and uses no account.

```bash
set -o pipefail
yt-dlp --ignore-config --no-plugin-dirs --no-cache-dir --no-playlist --quiet --no-warnings \
  -f 'bestaudio[ext=m4a][protocol=https][acodec=mp4a.40.2]' -o - \
  'https://music.youtube.com/watch?v=NPdgPZ0u3zQ' |
  cargo test --locked -p tonearm-server --test api youtube_music_full_track -- --ignored --nocapture
```

Tonearm decodes a sequential stream, checks the first block arrives within
64 KiB, and counts decoded frames through the end. The test saves the
bytes in a temporary library because the existing receiver queue takes
library IDs. It then verifies unchanged AAC on a simulated Chromecast
and FLAC conversion for a simulated Sonos advertising only FLAC. Both
checks cover seeking during playback, HTTP ranges and revoking the media
URL on stop. The temporary library is deleted when the test ends.
For replay, reopen the track as the engine does. Seeking on an already
exhausted M4A decoder failed with the generated AAC fixture.

The public sample delivered 44.1 kHz stereo AAC-LC at 128 kbps. These
checks cover the decoder and library receiver paths. They cannot establish
Premium access or direct provider casting.

For an independently authorised high-quality copy of the same sample,
feed the original M4A bytes to the check. This rejects a fallback to
128 kbps. A locally re-encoded file only tests format compatibility.

```sh
TONEARM_EXPECT_256K=1 cargo test --locked -p tonearm-server --test api \
  youtube_music_full_track -- --ignored --nocapture < sample.m4a
```

## HTTP API

All endpoints are relative to `/api/v1/providers` and use the normal
Tonearm session or bearer token. See `/api/v1/openapi.json` for schemas.
Use HTTPS when accessing the server over an untrusted connection.

| Request | Scope | Purpose |
|---|---|---|
| `GET /providers` under `/api/v1` | read | Server settings, account status and collection names |
| `PUT /{provider}` | admin | Send `{"enabled":true}` or `{"enabled":false}` |
| `PUT /{provider}/account` | read + stream | Send `{"username":"public-name"}` for TuneIn or a quality for TIDAL (`high`, `lossless`, `max`) or YouTube Music (`normal`, `high`) |
| `POST /ytmusic/login` | read + stream | Send a write-only `cookie` over HTTPS or, as admin, `{"importAndRemove":true}` to consume the current user's config file. Returns 204 on success. |
| `DELETE /{provider}/account` | read + stream | Forget the account, preferences and pending login |
| `POST /tidal/login` | read + stream | Get or resume a device login with `loginId`, `userCode`, `verificationUri`, nullable `verificationUriComplete`, Unix `expiresAt` and polling `interval` in seconds |
| `GET /tidal/login` | read + stream | Read `linked` and the current user's nullable `pending` device login without contacting TIDAL |
| `DELETE /tidal/login/{loginId}` | read + stream | Cancel just that code, keeping the account and quality preference |
| `POST /tidal/login/poll` | read + stream | Wait `retryAfter` seconds between attempts until `linked` is true |
| `GET /{provider}/search?q=…` | read | Search just this provider |
| `GET /search?q=…` | read | Explicitly search available app providers concurrently and return groups with individual errors |
| `GET /{provider}/browse?kind=…` | read | Open a collection, or add `&id=…` for a category, artist, album or playlist |
| `GET /{provider}/now-playing/{id}` | read | Latest live radio metadata and actual quality when available |
| `GET /ambient/catalogue` | read | Control descriptions, defaults and single-layer presets for the 28 additional sounds |
| `POST /ambient/mix` | read + stream | Register `{"name":"Waves","mix":{"ocean":70,"minutes":60}}` and return a playable item |
| `GET /{provider}/stream/{id}` | stream | Play an item. TuneIn accepts `?prefer=mp3` for browsers without AAC |

Use the tuple `provider`, `kind`, `id` as the identity of a result.
Search and browse return `items` and a nullable `next` cursor. Pass that
cursor back as `cursor` on the same browse request. Use the authenticated
relative `stream` path for playback. It is null for containers and
unavailable tracks. Apps use the embedded `track` object instead. Use
`GET /ytmusic/browse?kind=track&id=…` for additional song and album details.
The [app contract](providers-app-ui.md) covers numeric IDs, queue hydration,
artwork, lyrics and the account boundary. A `live` item has no duration. A TIDAL response can
include `X-Tonearm-Quality`, `X-Tonearm-Sample-Rate` and
`X-Tonearm-Bit-Depth` when TIDAL supplies them.
YouTube Music uses provider ID `ytmusic`. Its stream can report
`X-Tonearm-Bitrate` in kbps, `X-Tonearm-Sample-Rate` in Hz and
`X-Tonearm-Quality` (`NORMAL` or `HIGH`). Collections return up to 50 entries
per page, up to 5,000 per collection.

For a quick test with TuneIn enabled and a read and stream token in
`TONEARM_TOKEN`, run the following from the server host.

```sh
base=http://127.0.0.1:8350/api/v1/providers
curl -fsS -H "Authorization: Bearer $TONEARM_TOKEN" "$base/tunein/search?q=Deutschlandfunk"
curl -fsS -H "Authorization: Bearer $TONEARM_TOKEN" "$base/tunein/stream/s42828" | ffplay -nodisp -i -
```
