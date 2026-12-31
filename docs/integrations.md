# Phase 26 · Listening services, podcasts and Discord

## Where to find the controls

| Surface | Controls | Entry point |
| --- | --- | --- |
| App → Settings → Integrations | Personal ListenBrainz link and sharing switches. The desktop also has a separate Discord switch. | [App bridge](../apps/tonearm-app/src/integrations.ts) |
| App → You → Discover | ListenBrainz picks from the server library, plus recent listens. | `integrations.listenBrainzDiscover()` |
| App → Streaming → Podcasts | Add a feed, manage subscriptions and play episodes. Keep TV and Android Auto focused on browsing. | [Provider bridge](../apps/tonearm-app/src/providers.ts) and `integrations.status()` |
| App → Server album → Details | Show the confirmed Discogs edition with its credits and track list. | `integrations.discogsRelease(albumId)` |
| Server admin → Providers | Enable Podcasts or connect the server’s Discogs account. | `api.enableProvider("podcasts", enabled)` and [admin calls](../ui/packages/admin/src/integrations.ts) |
| Server admin → Library → Album / edition | Search Discogs, preview a candidate, confirm or remove the match. | `api.integrations.discogsSearch`, `discogsPreview`, `discogsMatch` |

The [shared TypeScript definitions](../ui/packages/design/src/types/integrations.ts)
describe the payloads. In the native apps import `integrations` from
`./integrations`. In admin use `api.integrations`. Existing Home Assistant
methods are unchanged. Only the admin bridge exposes Discogs management.

### Common contract

- Account calls use `POST /api/v1/integrations` with a JSON `type` matching
  the method name. Omit methods that belong to Tauri or provider browsing
  when calling this endpoint. For example, `{"type":"podcastRefresh","id":"…"}`.
- `status()` only reads the signed-in user's settings. It returns
  `{ listenBrainz, podcasts, discogs }`. Personal account and feed mutations
  return this same snapshot. Use the returned snapshot to refresh the screen.
  Discard late responses after switching account or server.
- The endpoint requires read and stream permissions. Reading a confirmed
  Discogs release needs only read permission. Discogs management also needs
  admin permission. An admin sees only their own feeds and listens.
- All times exposed to the UI are Unix milliseconds. Handle older servers
  without these routes by hiding the integration controls. Treat 409 as a
  settings conflict and 502 as an upstream failure. Keep the existing
  screen usable when a service fails.
- Use masked fields for tokens and subscription links. Clear them after
  submitting. Keep them out of URLs, saved form state, diagnostics and error
  notices. Use HTTPS between the app and server for real credentials.

## ListenBrainz

**Linking and sharing are separate.** A user can use discovery without
sending a single play. Sharing is off by default.

1. Open [ListenBrainz settings](https://listenbrainz.org/settings/) in the
   user's browser to get a user token. Send it once with
   `listenBrainzLink(token)`. Show `listenBrainz.username` after validation.
   Replacing a token clears the old queue and turns off sharing.
2. Offer **Share server music with ListenBrainz**. Explain that ListenBrainz
   receives the artist, title, album, play time, Tonearm version and a valid
   recording MBID when available. `listenBrainzSharing(true)` starts with
   newly counted plays. It never imports earlier history. This includes
   downloaded server tracks, direct playback and server-counted receivers.
   Skips, generated sounds, streaming providers and podcasts are excluded.
3. In the native apps offer **Also share music on this device** only when
   account sharing is active. Load `deviceListens()`. Display the switch as
   checked only when the server generation is non-null and matches the
   device generation. Call `setDeviceListens(generation)` to opt in on this
   installation, or `setDeviceListens(null)` to turn it off and discard its
   local pending items. Never enable it during a settings refresh.
4. Show the existing **Pause history** state. It stops counting new plays
   on that player. Earlier eligible listens can still finish uploading.
   Show `listenBrainz.pending` and `lastSent` and, separately, the
   installation's pending count. `listenBrainzRetry()` retries one server
   batch. `error` can be `retry` with `retryAt`, `relink` for a credential
   problem, or `skipped` for a rejected listen.
5. `listenBrainzSharing(false)` clears the server queue. `listenBrainzUnlink()`
   also forgets the credential. Clear the local switch with
   `setDeviceListens(null)` in both cases. Revoked generations on other
   devices fail the metadata-free preflight and discard pending items on
   their next upload attempt. Already submitted listens remain on ListenBrainz.

The native worker reuses the history counter and reconnect logic. It retains
up to 5,000 pending device listens per enabled account. The server accepts
up to 100 per request within 90 days. Retries reuse play IDs. No paths,
audio, cover files or local track IDs are sent. The server keeps device
metadata only while pending and keeps a timestamped receipt for duplicate
detection. Device listens do not become server-library tracks or duplicate
the server's own history. No UI upload loop is needed.

**Discovery** is user initiated. `listenBrainzDiscover()` returns
`{ recommended, tracks, recent, recentUnavailable }`. Queue `tracks` directly.
Those are exact MusicBrainz recording matches, in recommendation order,
with one available server edition per recording. A positive `recommended`
with no tracks means none matched. Zero can mean the account has no
recommendations yet. The last 20 `recent` rows are display data. Never guess a
playable match from their titles. See the [ListenBrainz account and listens
API](https://listenbrainz.readthedocs.io/en/latest/users/api/core.html) and
[recommendation API](https://listenbrainz.readthedocs.io/en/latest/users/api/recommendation.html).

## Podcasts

**Server admin** turns on `podcasts` in Providers. The switch is off on
upgrade. Turning it off suspends refresh, playback and browsing for everyone.
People can still remove their saved subscriptions.

- `status().podcasts` has `enabled` and `feeds`. A subscription has
  `id, title, author, artworkId, episodes, refreshed, nextRefresh, failed`.
  Show failed refreshes beside the last successful time. The previous good
  list stays playable while its audio links still work.
- **Add podcast** uses `podcastAdd(url)`. Public and token-bearing private
  links use the same flow. The server must be able to reach a public HTTPS
  RSS 2.0 or Atom feed and its HTTPS audio enclosures. URL credentials,
  cookies, HTTP Basic Auth and private network hosts are unsupported.
- **Refresh**, **Replace subscription link** and **Unsubscribe** call
  `podcastRefresh(id)`, `podcastReplace(id, newUrl)` and `podcastRemove(id)`.
  Replacement is for rotating the link of the same show. A failed
  replacement keeps the old feed. Unsubscribing removes its catalogue
  entries and revokes future requests. It cannot retract audio already sent.
- Browse with `providerApi.browse("podcasts", "subscriptions")` and open a
  returned show with `providerApi.browse("podcasts", "album", show.id, cursor)`.
  Show **Podcast** and **Episode** in this context. Each episode has an
  optional `publishedAt`, a nullable duration and the standard queue-ready
  `item.track`. Use the authenticated `artworkId` loader. Pass the next cursor
  until `next` is null. A page contains up to 50 episodes.
- For a search restricted to subscribed shows, use
  `GET providers/podcasts/search?q=…&cursor=…`. It searches the episode,
  show and author stored on this server. Global streaming search also
  includes these results and still sends its search to other enabled sources.
- Casting uses the existing provider relay. Remind listeners that sending
  an episode to a shared room makes its title and playback visible there.
  Private audio links remain on the server. Seek support depends on the
  upstream host's byte-range support. Receiver paths that stage a whole
  episode require a known content length, a file up to 512 MiB and a
  download that finishes within 90 seconds.

Limits are 100 subscriptions per account, 4 MiB per XML document and the
first 500 playable entries in feed order. The server periodically replaces
the snapshot, retaining IDs by feed and GUID or Atom ID. Items that leave
the snapshot are retired. Successful refreshes run about every six hours.
After a failure, automatic refresh retries in an hour. This is streaming,
without an episode download archive.

## Discogs

Use one server-managed token. `status().discogs` gives `linked` and
`canManage`. Show the following controls only to an admin.

1. Obtain a personal token from [Discogs developer settings](https://www.discogs.com/settings/developers).
   `discogsLink(token)` checks the account and returns `{ linked: true }`.
2. From a specific server album, call `discogsSearch(albumId)` on demand.
   Only the album title and artist are sent as search terms. Show up to
   20 `items` with year, country, formats, labels and catalogue number.
3. Use `discogsPreview(releaseId)` for a result or a manually entered
   numeric **release** ID. Show its track order, labels and credits before
   confirmation. A master ID identifies a different kind of entity.
4. `discogsMatch(albumId, releaseId)` saves the choice for all listeners.
   Pass an explicit `null` to remove one match. Both return `{ release }`.
   `discogsUnlink()` removes the token and **all** shared links, so confirm
   that action in the UI.
5. On a server album, `discogsRelease(albumId)` returns `{ release: null }`
   when unmatched. Hide the section then and while Discogs is disconnected. Never update local tags or
   assume a release for another edition. Refresh on opening. Only the
   release ID persists, with a 15-minute in-memory metadata cache.

Next to each preview, result or release, link **Data provided by Discogs.**
directly to the supplied `url`. Include the application notice specified
under attribution in the [Discogs API terms](https://support.discogs.com/hc/en-us/articles/360009334593-API-Terms-of-Use)
when publishing the UI. Do not retain response data in the offline album
store. The server builds links from numeric release IDs.

## Discord Rich Presence

On desktop, open Discord and turn on **Settings → Integrations → Discord →
Show what I’m playing on Discord** in Tonearm. The app includes Tonearm’s
public Discord application ID. You don’t need a developer account, a token
or a Tonearm server to share music stored on your computer.

**Advanced** lets you save a different application ID from the
[Discord developer portal](https://discord.com/developers/applications).
**Use default** restores the ID bundled with your build. Neither action
changes whether sharing is enabled. Upgrades keep a valid saved ID and your
sharing preference.

Custom builds can set `TONEARM_DISCORD_APPLICATION_ID` at compile time.
Keep IDs as strings throughout the bridge so JavaScript preserves every
digit. Never bundle a client secret or bot token.

- `integrations.discord()` and `integrations.setDiscord(enabled, applicationId)`
  return `{ enabled, applicationId, defaultApplicationId, status }` from
  `discord_get` and `discord_set`.
  Poll only while this panel is visible. States are `disabled`, `waiting`,
  `connecting`, `connected`, `active`, `unavailable` and `rejected`.
  The desktop retries after 15 seconds if Discord is closed.
- The switch starts off. It publishes only native music playing on this
  desktop, including device tracks. It sends title, artist, timing and
  process ID via [Discord local RPC](https://docs.discord.com/developers/topics/rpc).
  Pause, stop, Pause history and disabling clear the activity. Provider
  streams, podcasts, ambient playback and mirrored playback stay excluded.

### The track is missing from my Discord profile

When Tonearm says **Discord received the current track**, the desktop
client has acknowledged the activity. Tonearm cannot check who can see it.
In Discord, check **User Settings → Activity Sharing → Share my activity**
and choose the audience you want. This setting also affects other apps.
If the application is listed under **Registered Games**, check its individual
visibility setting too. Try playing a new track and open your full profile.
Look for Tonearm or the name of your custom application.
See [Discord’s activity sharing guide](https://support.discord.com/hc/en-us/articles/7931156448919-Activity-Sharing-on-Discord-FAQ).

## Operations and later candidates

No additional container is needed. The config directory must be writable
for `integrations.key`. Preserve it with the original database when moving
a live server. Sanitized Tonearm backups omit credentials, feed subscriptions
and pending submissions. After restoring one, reconnect the accounts and
resubscribe. Confirm behavior using the [manual checklist](testing/manual-checklist.md#additional-integrations).

| Candidate | Next useful test |
| --- | --- |
| Last.fm | Reuse the counted-play boundary with independent consent. Get an application registration and a test listener before testing session authorization and scrobbling. |
| [OpenSubsonic](https://opensubsonic.github.io/docs/endpoints/stream/) | Try a reference server and a test music library. Compare original and transcoded streams, seeking and stable IDs. |
| [Jellyfin](https://typescript-sdk.jellyfin.org/classes/index.Jellyfin.html) | Test a dedicated user with library restrictions, server discovery, music metadata and direct playback. |
| [Audiobookshelf](https://api.audiobookshelf.org/) | Test multi-file books, chapter boundaries and progress conflicts on a second device. |
| [Bandcamp](https://bandcamp.com/developer) | Verify a supported route for a listener's purchased collection and playback before implementing sign-in. The reviewed developer endpoints did not establish one. |
| TIDAL and hardware candidates | Retain the [roadmap gates](PLAN.md#phase-26--additional-integrations) for full-track access or compatible hardware. |
