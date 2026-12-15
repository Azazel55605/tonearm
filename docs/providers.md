# Music providers

Open **Providers** in the server admin. Each source starts disabled. Enabling
a source makes it available to all server users. Profiles, linked accounts
and quality settings belong to each signed-in Tonearm user. Disabling a
source blocks new requests and keeps those settings. Unlinking removes the
current user's stored account, even while the source is disabled.

Use **Browse** to test a source. Play sends audio through the server into
your browser. Stop or close the browser panel to release the stream.
The provider API is separate from the file library. Provider items do not
yet appear in desktop or mobile queues, shared receivers, listening history,
playlists or downloads. No Music Assistant installation is required.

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

## HTTP API

All endpoints are relative to `/api/v1/providers` and use the normal
Tonearm session or bearer token. See `/api/v1/openapi.json` for schemas.
Use HTTPS when accessing the server over an untrusted connection.

| Request | Scope | Purpose |
|---|---|---|
| `GET /providers` under `/api/v1` | read | Server settings, account status and collection names |
| `PUT /{provider}` | admin | Send `{"enabled":true}` or `{"enabled":false}` |
| `PUT /{provider}/account` | read + stream | Send `{"username":"public-name"}` for TuneIn or `{"quality":"lossless"}` for TIDAL |
| `DELETE /{provider}/account` | read + stream | Forget the account, preferences and pending login |
| `POST /tidal/login` | read + stream | Get or resume a device login with `loginId`, `userCode`, `verificationUri`, nullable `verificationUriComplete`, Unix `expiresAt` and polling `interval` in seconds |
| `GET /tidal/login` | read + stream | Read `linked` and the current user's nullable `pending` device login without contacting TIDAL |
| `DELETE /tidal/login/{loginId}` | read + stream | Cancel just that code, keeping the account and quality preference |
| `POST /tidal/login/poll` | read + stream | Wait `retryAfter` seconds between attempts until `linked` is true |
| `GET /{provider}/search?q=…` | read | Search just this provider |
| `GET /{provider}/browse?kind=…` | read | Open a collection, or add `&id=…` for a category, artist, album or playlist |
| `GET /{provider}/stream/{id}` | stream | Play an item. TuneIn accepts `?prefer=mp3` for browsers without AAC |

Use the tuple `provider`, `kind`, `id` as the identity of a result.
Search and browse return `items` and a nullable `next` cursor. Pass that
cursor back as `cursor` on the same browse request. Use the authenticated
relative `stream` path for playback. It is null for containers and
unavailable tracks. A `live` item has no duration. A TIDAL response can
include `X-Tonearm-Quality`, `X-Tonearm-Sample-Rate` and
`X-Tonearm-Bit-Depth` when TIDAL supplies them.

For a quick test with TuneIn enabled and a read and stream token in
`TONEARM_TOKEN`, run the following from the server host.

```sh
base=http://127.0.0.1:8350/api/v1/providers
curl -fsS -H "Authorization: Bearer $TONEARM_TOKEN" "$base/tunein/search?q=Deutschlandfunk"
curl -fsS -H "Authorization: Bearer $TONEARM_TOKEN" "$base/tunein/stream/s42828" | ffplay -nodisp -i -
```
