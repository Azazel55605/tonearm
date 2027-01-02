# Tonearm

[![CI](https://github.com/Azazel55605/tonearm/actions/workflows/ci.yml/badge.svg)](https://github.com/Azazel55605/tonearm/actions/workflows/ci.yml)
[![Release app](https://github.com/Azazel55605/tonearm/actions/workflows/release-app.yml/badge.svg)](https://github.com/Azazel55605/tonearm/actions/workflows/release-app.yml)
[![Release image](https://github.com/Azazel55605/tonearm/actions/workflows/release-image.yml/badge.svg)](https://github.com/Azazel55605/tonearm/actions/workflows/release-image.yml)

A bit-perfect music player for your own library. The apps for Linux, Windows,
Android and Android TV play files on the device, stream from a server you run
yourself and send music to the speakers around your home.

![The desktop app: an album grid, with a track playing bit-perfect](docs/design/images/desktop.png)

## What it does

- **Bit-perfect playback.** PCM up to 32-bit / 384 kHz, from stereo to 7.1.
  Tonearm changes the audio only when you ask for it or the output needs it.
- **Signal Path.** A live report from the file to the output that says whether
  the audio is untouched, and names each step that changes it.
- **Your own server.** Runs in Docker. It scans tags, CUE sheets and artwork,
  streams originals or MP3, and has accounts, backups, a web admin with search
  and a [documented API](docs/development.md).
- **Offline music.** Download albums, playlists or the whole library, or let
  [dynamic downloads](docs/dynamic-downloads.md) keep a changing selection ready.
- **Casting.** Chromecast and UPnP / DLNA receivers, including Sonos, with a
  [picture and lyrics on the TV](#listening-room-on-chromecast).
  [Tonearm Connect](#tonearm-connect) hands the queue to your other devices.
- **Listening together.** [Rooms, collaborative playlists and guest
  requests](docs/shared-listening-ui.md), and synchronized groups with
  [Sendspin](docs/sendspin.md).
- **Discovery that stays at home.** [Mixes, radio, recaps, a music map and
  more](docs/discovery.md), worked out from your own library and history.
- **Sound.** A parametric equalizer, crossfeed, [loudness
  normalization](docs/loudness.md), crossfade and [smart fades](docs/smart-fades.md).
- **Ambient sound.** [34 generated sounds](docs/ambient-soundscapes.md), from
  rain and a forest at dawn to a coffee shop. They work without a server.
- **Extras.** [Listening scenes](docs/listening-scenes.md), [music
  cards](docs/music-cards.md), [Home Assistant](integrations/home-assistant/README.md),
  [Govee lighting](docs/lighting.md), [streaming services and internet
  radio](docs/providers.md), and a [player in the browser](docs/browser-player.md).

![Now playing, with the cover and the queue](docs/design/images/desktop-now-playing.png)

Tonearm has no telemetry, no ads and no central account. Online lookups start
off. That includes the check for new versions.

## Get started

**Only the app.** Get it for Windows or Linux from the
[releases](https://github.com/Azazel55605/tonearm/releases), or use an
[Arch package](packaging/arch). For Android phones and TVs, [build the
APK](docs/development.md#android-app) for now. On first start, choose **On this device**, add a folder and play. You can skip the setup
and open it later under **Settings → About**.

**With a server.** Copy [`docker-compose.example.yml`](docker-compose.example.yml)
to `docker-compose.yml`, set your music folder and start it:

```sh
docker compose up -d
```

Open `http://your-server:8350`, create the first account and add `/music`
under **Folders & scans**. In the app, choose **On a Tonearm server** and enter
the same address.

Keep the server and the apps on the same release, such as 0.2.x. The app tells
you when they don't match.

| Image | For |
|---|---|
| `latest` | Most servers. Includes FFmpeg for conversion and TV pictures. |
| `latest-slim` | Streaming original files only, without FFmpeg. |
| `latest-nvidia` | TV pictures up to 4K with an [NVIDIA GPU](#nvidia-acceleration-in-docker). |

## Status

Tonearm is under active development and hasn't reached 1.0. Automated tests
cover the engine, server and interface. Behaviour that depends on a particular
DAC, phone, TV or receiver is tracked in the [device
checklist](docs/testing/manual-checklist.md). DSD files, macOS, iOS and AirPlay
aren't supported yet. The [plan](docs/PLAN.md) lists what came when and what's open. The
source of the website is in [`apps/site`](apps/site).

## Music providers

Open **Providers** in the server admin to enable TuneIn Radio, TIDAL or
YouTube Music. Search, browse and test playback there. All sources start off.
Each Tonearm account has its own profile and credentials.

TuneIn works without a login. TIDAL catalogue search uses server credentials.
Device login and full tracks require additional access from TIDAL.
Experimental YouTube Music support uses your own session and runs inside
the full or NVIDIA server container.
See [provider setup and API](docs/providers.md) for TrueNAS settings,
supported formats and current limits.

You can also enable [SUNSHINE LIVE, ORF Sound, ARD Sounds, Internet Archive
and Ambient sound](docs/phase-12-providers.md) in the admin. These sources
need no provider sign-in. On desktop and Android, the 34-sound ambient mixer
also works offline without a server. [Soundscapes](docs/ambient-soundscapes.md)
combine moving layers and room reflections in 16 editable presets.
Music and ambient sounds support stereo, 5.1 and 7.1 PCM. Listen to a
scene on Android TV or add one behind music on desktop and phones.

## Online metadata

In the server admin, open **Folders & scans → Online metadata**. All
services start off. Each switch applies to the shared server library.
The server stores results separately from file tags. Your music files stay
unchanged. Music stored only on a phone or desktop stays local.

- **[MusicBrainz](https://musicbrainz.org/doc/MusicBrainz_API)** uses tagged
  release or recording IDs first, or searches by album and artist. It fills
  missing years, genres, disc and track numbers and recording and release IDs.
  Automatic searches need a unique edition and a consistent track list.
  The server paces requests, so large libraries can take time.
  In **Folders & scans → People**, an admin can look up a credited person
  by tagged artist ID or name.
  Name searches need admin confirmation before a profile is shared.
- **[Artist origins](docs/phase-28.md#admin--folders--scans--artist-origins)** uses
  MusicBrainz and [Open-Meteo](https://open-meteo.com/) with
  [GeoNames](https://www.geonames.org/) data. In **Folders & scans → Artist origins**,
  click **Place artists automatically** for a single library pass. The separate
  **Place new artists after scans** option starts off. Both require MusicBrainz.
  The server sends artist names or IDs, area IDs and place names to these services.
  It preserves existing and deliberately removed pins. Review uncertain results
  with **Place**. Check the suggested coordinates and source, then **Save place**.
  The automatic pass continues when you close the dashboard.
- **[Cover Art Archive](https://musicbrainz.org/doc/Cover_Art_Archive/API)**
  requests a front cover by release ID when the album lacks local art. If
  the exact cover is missing and a MusicBrainz release group is known, the
  server tries that group. Enable both sources for albums without tagged IDs.
  The Internet Archive delivers the images. Tonearm caches the cover and
  uses its normal thumbnail and colour pipeline. When a client asks for
  [additional album material](docs/album-materials.md), only the exact
  release can supply back covers, disc art and booklet pages. Local scans
  come first. Keep personal documents outside shared album and scan folders.
- **[LRCLIB](https://lrclib.net/docs)** receives the title, artist, album
  if known and duration when a client, download or Listening Room requests
  missing lyrics. Embedded lyrics and adjacent `.lrc` files take priority.
  Tonearm prefers timed lyrics and accepts plain text for a matching song.
  It caches successful results and waits a day before repeating a missing
  lyrics lookup. Temporary failures get a shorter retry.

Open **Review matches** to compare possible editions. Select one to preview
it on MusicBrainz, then choose **Use this release** to apply it. The list
shows ten albums at a time. To correct a result, open **Library → Albums**,
choose the album and expand **Online album details**. Paste a MusicBrainz
release link or ID, choose **Use local album only** to remove the online
album details and cover, or **Reset to automatic** to start over. These
actions leave file tags and local covers intact.

Turning a service off stops new requests and keeps cached results. The
existing track, album, artwork and lyrics APIs serve the results. Admins can
also read or update `/api/v1/library/enrichment` and
`/api/v1/albums/{id}/enrichment` with GET and PUT. See the server's
`/api/v1/openapi.json` for the request bodies.

### AcoustID recording identification

After upgrading, choose **Folders & scans → Scan now** once to read recording
tags from previously indexed files. Use **Scan again** for music on your device.
With online lookup off, Track details still shows embedded AcoustID and
MusicBrainz identifiers, fingerprint availability, ISRC, record label,
catalogue number, barcode, credits and ReplayGain values when present.
The apps never receive a fingerprint from the server.

1. In **Folders & scans → Online metadata → AcoustID**, enter an
   [application key](https://acoustid.org/new-application) and a
   [user key](https://acoustid.org/api-key). The public service is for
   non-commercial use. Its [API documentation](https://acoustid.org/webservice)
   requires the user key from 1 January 2027. The server stores these keys
   encrypted in the database. Back up `acoustid.key` from the configuration
   directory with it.
2. Select **Enable AcoustID** and **Save AcoustID settings**. Automatic
   lookup covers only tracks missing a title, artist or album and skips
   tracks with a known MusicBrainz recording ID. For manual lookup only,
   clear **Identify tracks with missing tags automatically**. Use the
   fingerprint button beside a track in an album or folder to look it up.
3. Check **Review recordings** for ambiguous or conflicting results.
   Compare the recordings on MusicBrainz and choose **Use recording** or
   **Use file tags only**. A single high-confidence match with consistent
   tags and duration can fill missing titles, artists and recording IDs.
   The separate MusicBrainz service can use that ID to find an album.

Tonearm sends the embedded AcoustID track ID when available. Otherwise it
sends a saved or locally generated Chromaprint fingerprint and the track
duration. Audio, file paths and titles stay out of these requests. A CUE
slice gets its own fingerprint. Tonearm decodes up to two minutes locally
with FFmpeg and `fpcalc`, included in the full and NVIDIA images. The slim
image can use existing tags. The server looks up one recording at a time,
spaces requests at least 400 ms apart and backs off on temporary errors.
It never submits new fingerprints to the catalogue or writes file tags.

Admin API clients use GET and PUT on `/api/v1/library/acoustid` for settings
and review, and `/api/v1/tracks/{id}/acoustid` for individual decisions.

## Govee lighting

Enable LAN Control for each compatible light in Govee Home. Open **Settings →
Playback → Govee lighting** for local playback and direct casts, or **Settings →
Govee lighting** on Android TV. For shared receivers, use **Cast receivers →
Govee lighting** in the server admin. Choose **Manage lights** to scan or add an
IP address. [Setup, timing and troubleshooting](docs/lighting.md).

## Casting

In the server admin, choose **Cast receivers → Scan server network**, then **Add**
beside a receiver. The scan reads each UPnP device's advertised description,
including Sonos and IKEA SYMFONISK speakers and DLNA consoles. It finds Chromecast
receivers via mDNS. If a Google TV Streamer or another receiver advertises DIAL over
SSDP, Tonearm can also find it by checking its Cast service on port 8009.
Receivers already in your list appear as **Saved** in the scan results.
You can still add a UPnP description URL or a Chromecast
host and port (default 8009) under **Add by address**. Open **Output → Receivers** on desktop
or mobile. Anyone with streaming access can select a saved receiver
to join its queue and control playback. Selecting a local output leaves the
hosted session playing.

For a receiver on the phone or computer's network, choose **Receivers → Scan
this network**. Playing directly from the app relays audio from the signed-in
server or serves a compatible downloaded original over the LAN. CUE cuts and
compatibility conversions of downloads still need the server. Tonearm grants
the receiver access to the current track and, when preloading, one upcoming
track. Stopping or replacing playback revokes these temporary URLs.

The Compose example uses host networking on Linux so the server can exchange
discovery packets on the same LAN as the receivers.
If you copied the earlier example with `8350:8350`, replace the `ports:` block
under `tonearm` with `network_mode: host` and run `docker compose up -d tonearm`.
Keep your existing volume mounts. If you used a different published port, set
`TONEARM_PORT` to that port. [Compose example](docker-compose.example.yml)

If you keep Docker bridge networking and a receiver shows up only in an app,
a server admin can choose **Save to server** beside it in the app's scan results.
The server checks the advertised address before saving it. For playback through
a port mapping or reverse proxy, set `TONEARM_CAST_BASE_URL` to a URL the speaker
or console can reach, such as `http://192.168.1.10:8350` with your server's LAN
address. This setting controls the media URLs. Discovery uses multicast.

The full server image includes FFmpeg for standalone CUE tracks and receiver
compatibility conversion. Saved receivers survive
server restarts. Active queues belong to the running server or app.

### UPnP receivers

In **Server admin → Cast receivers**, expand **Compatibility and diagnostics**
under a saved receiver. **Check receiver** refreshes its model, advertised
audio and video formats and supported controls. Volume and mute also appear
on the receiver page in the desktop and phone apps when available.

- **Auto** keeps a compatible original. If the receiver reports an incompatible
  format or the file exceeds your limits, Tonearm prefers FLAC, then PCM WAV,
  then MP3 among the supported formats. When the receiver omits format information,
  try a manual choice. **Original file** bypasses the limits. CUE cuts still
  need a separate file. No conversion edits your music.
- Set a **Maximum sample rate** and **Maximum bit depth** for each saved
  receiver. The app's Signal Path and the admin streaming line show the file
  sent to the receiver. Its decoder and physical output remain under its control.
- **Preload the next track** appears when the receiver advertises
  `SetNextAVTransportURI`. It's off by default for saved outputs. A compatible
  receiver can make the transition gapless. Direct app casts use automatic
  format selection and preload on receivers that support it.
- **Test playback** searches your library and plays the selected track on an
  idle receiver at its current volume. It replaces the stopped queue and
  turns repeat off. The test stays out of listening history.

### Sonos and IKEA SYMFONISK

Use the usual UPnP scan and save each room you want to control. Existing
receivers pick up the Sonos controls on their next check. Tonearm reads the
room topology directly from the speakers over the LAN.

From a free room, choose **Group with** and **Join group**. Open a member
to **Leave group**. The coordinator shows separate room and group volume
and mute controls on supported systems. The speakers handle synchronization.
Selecting a grouped member uses the coordinator's queue. Save the coordinator
too, or discover it on the same network for a direct cast.

Tonearm defaults to mono or stereo at up to 48 kHz on Sonos. It allows up to
24-bit FLAC and ALAC and limits PCM WAV and AIFF to 16 bits, following the
[Sonos format guide](https://support.sonos.com/en-us/article/supported-audio-formats-for-sonos-music-library).
For older systems try 16-bit FLAC. Both casting hosts give audio URLs the extension of
the file the speaker will receive. In **Auto**, if Sonos rejects the command
or never starts the track, Tonearm retries once with a 16-bit PCM WAV and
an empty metadata field. This keeps the queue and skips the retry on a
manually chosen audio format. For a saved receiver, **Cast receivers** shows
the retry or whether the speaker requested the file before stopping.
If the speaker never requests audio, check the server's LAN address and
`TONEARM_CAST_BASE_URL`. Room settings apply on the coordinator during a group
session. Group changes also affect other Sonos controllers.

### Listening Room on UPnP

Choose **TV display** on a saved video receiver for the same Listening Room
and Visualizer scenes as Chromecast. Start with **720p · 30 fps** and **Auto**.
The server sends H.264 with 48 kHz stereo AAC over a single MPEG-TS or
fragmented MP4 URL. Video audio is lossy. **Audio only** remains the default.

If the TV or console omits video support, set **UPnP video format** manually
to reveal **TV display**. Try MPEG-TS first, then MP4. On an Xbox, Auto uses
MP4, because it stalls after seeking in MPEG-TS. HEVC is experimental.
With a compatible receiver, select **4K · 60 fps** and **Auto** to try
[NVIDIA hardware encoding](#nvidia-acceleration-in-docker). Check the active
resolution, format and encoder in admin or Signal Path after starting a track.

Both are served like a file, with a fixed length and byte ranges. To make that
possible while the video is still being encoded, each 3.2-second segment is
padded to a fixed size. MPEG-TS therefore uses slightly more than the selected
bitrate. MP4 can use up to twice as much on a receiver that downloads the
padding instead of skipping it. If video preparation fails or the
receiver rejects startup, Tonearm tries audio. A TV can also report playback
while showing a blank screen. In that case select another format or
**Audio only** and restart the track. These features control renderers and
do not publish a browsable media library.

### Listening Room on Chromecast

In **Server admin → Cast receivers**, find your saved Chromecast and choose
**TV display**. Start a track on the saved server receiver in the phone or
desktop app. Changes apply when the next track loads. No Cast developer
account, receiver registration or TV installation is needed.

- **Audio only** is the default and keeps the normal audio path. Use this for
  lossless playback when the source and receiver support it.
- **Listening Room** shows the cover, track details and timed lyrics from
  embedded tags or a matching LRC file. Tracks without timed lyrics centre the
  cover. If analysis is ready, a waveform replaces the progress bar.
- **Visualizer** shows the cover and a picture of the playing audio. **Visualizer style**
  offers the styles of the apps: bars, curve, segments and spectrogram, meters as bars or
  needles, the waveform and the stereo field.

**Both video modes use lossy AAC stereo at 48 kHz, targeting 256 kbps.**
Signal Path shows the active mode. The server sends seekable H.264 over
HLS at 720p and 1080p. For 4K60 it sends HEVC and AAC as separate fragmented
MP4 tracks. **4K streaming format** defaults to **HEVC · HLS** and also
offers **HEVC · DASH**. Both use the same encoder and bitrate settings.
The server prepares short batches on demand. Stopping
or replacing the track revokes its temporary
media URLs. You can close the controller and join from a second app.

### Video settings for Chromecast and UPnP

In **Server admin → Cast receivers**, choose **Video bitrate** for each TV.
**High** remains the default. Existing **Standard** and **High** selections
retain their rates. Try **Ultra** or **Maximum** for more detail at 1080p.

| Video quality | Low | Standard | High | Ultra | Maximum |
| --- | ---: | ---: | ---: | ---: | ---: |
| 720p · 30 fps | 1.5 Mbps | 2.5 Mbps | 4 Mbps | 6 Mbps | 8 Mbps |
| 1080p · 30 fps | 3 Mbps | 4.2 Mbps | 8 Mbps | 12 Mbps | 20 Mbps |
| 1080p · 60 fps | 4.5 Mbps | 6.5 Mbps | 12 Mbps | 18 Mbps | 30 Mbps |
| 4K · 60 fps | 12 Mbps | 16 Mbps | 24 Mbps | 32 Mbps | 40 Mbps |

These are video targets. Static scenes can use less bandwidth. **Cover glow**
adds light in the colours of the artwork that responds to bass and volume in
both scenes. Choose **Subtle** (default), **Lively** or **Off**. **Ambient
sound** keeps its cover in the chosen scene, or fills the whole TV with its
moving picture. The picture stands still until its loop is ready. Changes
apply on the next track and are independent of glow settings on the controller.

Chromecast 4K uses 3840 × 2160 HEVC Main level 5.1. Check Google's
[Cast media support](https://developers.google.com/cast/docs/media) for
compatible receivers. If the Chromecast rejects the stream or stays at the
start for 12 seconds, Tonearm retries the same track at 1080p60. If that
also fails to start, it tries audio only. The saved quality stays at 4K60.
The receiver's startup note shows how far it got with the first stream,
including whether it requested the playlist, initialization or media segments.

**Auto** tries NVIDIA NVENC and Linux VA-API before software. If neither
hardware encoder can start at 4K60, Auto uses 1080p60 software encoding for
that track and keeps your saved choice. **Software** uses libx264 for AVC
and libx265 for HEVC. Software encoding at 4K60 can require a fast CPU.
The server admin and Signal Path show the encoder and resolution in use.

Use the full Docker image for software encoding or the NVIDIA override
below. On a native server, install FFmpeg with HLS, DASH, libx264, libx265, AAC, libass,
showvolume and showfreqs, plus a font such as DejaVu Sans. If video fails
to start or the TV rejects the stream, Tonearm tries the regular audio stream.
App-hosted casting and known audio-only Cast receivers use audio only.

### NVIDIA acceleration in Docker

Version tags publish the NVIDIA build for **Linux amd64** alongside the full
and slim images. For TrueNAS Custom Apps, select
`ghcr.io/azazel55605/tonearm:latest-nvidia` (or pin a version such as `0.1.5-nvidia`), assign
the GPU and set `NVIDIA_DRIVER_CAPABILITIES=compute,video,utility`. Keep your
music and config mounts and network settings.

On the Linux server, install the NVIDIA driver and configure the
[NVIDIA Container Toolkit for Docker](https://docs.nvidia.com/datacenter/cloud-native/container-toolkit/latest/install-guide.html#configuring-docker).
Check that `nvidia-smi` shows the GPU. Keep your existing `docker-compose.yml`
in the Tonearm checkout, including your music and config mounts.
To build locally, the [NVIDIA override](docker-compose.nvidia.yml) builds an image with
NVENC-enabled FFmpeg and [requests one GPU](https://docs.docker.com/compose/how-tos/gpu-support/).
Use both Compose files for updates.

```sh
docker compose -f docker-compose.yml -f docker-compose.nvidia.yml up -d --build tonearm
docker compose -f docker-compose.yml -f docker-compose.nvidia.yml exec tonearm nvidia-smi
```

In **Server admin → Cast receivers**, choose **Listening Room** or
**Visualizer**, **4K · 60 fps** and **Auto**. Start a new track on the
saved server receiver. On Chromecast look for
**3840 × 2160 · 60 fps · HEVC / HLS · NVIDIA NVENC** under that TV
with the default 4K format, or **HEVC / DASH** if you selected DASH.
This reports the stream the server sends. The TV can apply
its own display settings. The CPU still draws graphics and processes audio.

If Docker cannot reserve a GPU, check the host toolkit setup or run
`docker compose -f docker-compose.yml up -d tonearm` without the override.
If the container starts but the stream shows Software, check
`docker compose -f docker-compose.yml -f docker-compose.nvidia.yml logs tonearm`
for encoder warnings. The [hardware test](docs/development.md#docker-image)
checks NVENC independently of the TV.

## Tonearm Connect

Update the server and both apps, then sign in to the same server on each.

1. On the device that should play, enable **Settings → Tonearm Connect → Use this device as a player**. Give it a name and choose its audio output. Leave Tonearm running.
2. On the controller, open **Output → Tonearm Connect**. Select a player and choose **Connect** to follow its queue and Signal Path. Change its output, EQ preset, bypass or crossfeed here. **Disconnect** leaves the music running.
3. To transfer playback, select a player and choose **Move my queue here**. Once connected, choose **Move here** to bring the queue back to your device. A paused queue stays paused. The destination opens the same track before the source pauses.

Players are private to your account by default. **Share with other accounts** lets other signed-in listeners on the server see and control live playback, including the output and sound settings. The playing account records history. Saved positions and alarm management stay private.

Connect uses the server library. A player with device files queued or one controlling another receiver temporarily leaves the list. Both apps make outbound connections to the server, so no additional network ports are needed.

### Resume and alarms

**Resume here** in Tonearm Connect restores your account's latest saved server queue even when the previous player is offline. **Pause history** also pauses saving positions on that device. **Forget** removes the saved queue. Playing again saves a new position.

For a music alarm, queue a song or album, open **Tonearm Connect → New alarm**, and select the current song or whole queue, one of your players, its output and a start time. Choose **Set alarm**. The server runs the schedule once or every 24 hours, even if the controller closes. Repeating alarms use a fixed interval, so local time can shift with daylight saving.

The player must stay signed in and running with the selected output available. Android may suspend or close an idle app. A missed alarm appears under **Tonearm Connect → Alarms** and never switches to a different player. After signing out of a target, recreate its alarms for the new login.

Under **Settings → Playback**, choose what happens at the end of the queue. With repeat off, the player can stop, replay the queue or shuffle the server library. A sleep timer takes priority.

### Sendspin and browser players

Open `/kiosk` on your Tonearm server to use a browser as a named player.
A one-use code pairs it with your account. Choose the group in Tonearm
Connect to play server library tracks. See [pairing and group controls](docs/sendspin.md)
for the current setup, native receiver support and format requirements.

### Music cards and Home Assistant

[Music cards](docs/music-cards.md) link printable QR cards and
NFC stickers to albums, playlists, saved radio stations and listening scenes.
On Android, tap **Scan a music card** beside Downloads in Library or tap an
NFC sticker. Music switches on the player you control or on this device if
it's playing. When idle, choose this device, a Connect player, a group or a
receiver. Pasted and externally opened links always ask for confirmation.
Phones and tablets need no reader pairing. A dedicated USB reader plays
automatically on the output you select in Settings. The
[Home Assistant integration](integrations/home-assistant/README.md) exposes
selected players, controls and buttons. Make and print cards under
**You → Music cards** in the app. Pair or redirect USB readers in
**Settings → Music cards**. Server admins can manage and reprint all users'
cards under **Music cards** and pair Home Assistant under **Integrations**. The integration
is installed manually for now.

## Personal library tools

On desktop and phones, open **You → Discover → Tags** to organize tracks, albums and
playlists. Use **Tracks and lyrics** in Library search to combine tags and
filters such as `genre:jazz year:1970-1980`. Timed matches let you play
from a line. Open a track’s menu to save bookmarks and jump to chapters.
To loop a passage on this device, turn on **Show A–B loop** in
**Settings → Playback**, then use **Set A** and **Set B** in Now Playing.

**Playlists** supports private folders, version history and M3U, M3U8 and
XSPF files. Restoring a version preserves sharing and saves a new revision.
Track and album notes start private. You can publish individual reviews
for other users of the same server.

Check **You → Discover → New music** after a scan. Choose folders and opt into
notifications in **Settings → Library updates**. Notifications run while
Tonearm is open or playing in the background. After upgrading the server,
run a scan to include existing LRC files in [lyric search](docs/personal-library.md#search).

## Shared listening

Update the server and apps together. To collaborate on a server playlist,
open **Share** and enter another account's username. Viewers can play and
download the playlist. Editors can also rename it and change the track list.

Open **Tonearm Connect → Shared listening → Create room**. On phones, start
under **Output**. Choose a leader and enable guest access to share the link
or QR code. Guests can search the server library, request songs and vote from
a browser without an account. The highest-voted request plays next. Ties go
to the earliest request.

Choose **Add output** to bring in up to seven more players. Connect players
use a shared clock. Chromecast and UPnP timing depends on the receiver.
**End room** leaves the leader playing. See the [shared listening guide](docs/shared-listening-ui.md)
for timing, invitation and API details.

## Endless mixes and radio playlists

Open the **⋯** menu on a track, artist, album, folder or playlist and choose
**Start radio** for a fresh mix. Choose **Save station…** to play it again
from **You → Discover → Your stations**. To keep an existing queue going, choose
**Continue with similar music** in the queue. Automatic continuation is off
by default. See the [radio guide](docs/radio.md) for the discovery slider,
Android TV controls and receiver playback.

In **You → Discover**, choose **Build a mix** to set a length, tempo range
and energy curve. Save the tracks in order as a playlist or save a recipe to
pick fresh tracks each time. For a shared programme, create a **Scheduled
station** and invite other accounts on your server. Listeners can join
mid-song on desktop, phone or Android TV. See the [Discover guide](docs/discovery.md).

## Track analysis and immersive playback

Update the server and apps together. The server analyses existing and newly scanned tracks one at a time, including individual CUE ranges. The first pass can take a while on a large library. Playback and seeking work immediately. Opening a track gives it priority in the queue. The server caches results in its database and leaves the music files untouched. Both server images support analysis.

[Loudness normalization](docs/loudness.md) is off by default. The server
keeps earlier track measurements during a one-time background pass for
album loudness. Choose **Settings → Playback** on desktop and phone, or
**Settings → Loudness normalization** on Android TV. Direct casts follow
the app. For shared receivers, open **Cast receivers → Audio settings**
in the server admin.

- Open **⋯ → Info** on a server track or **Now playing → Details**. Audio analysis shows estimated tempo and key, integrated loudness in LUFS, true peak in dBTP, peak-to-loudness ratio (PLR) and loudness range in LU. Tempo and key use up to the first five minutes. A dash means no useful reading. The waveform replaces the seek line when ready. Device files, offline playback and unsupported formats keep the standard seek bar.
- Use the expand button in **Now playing** to enter the listening room and switch between the cover and the visualizer. On Android, the button appears only in landscape. Rotating to portrait returns to the player and keeps the music playing. Use the collapse button or press Escape on desktop to exit. **Visualizer → Spectrum → Spectrogram** shows eight seconds of sound, with low frequencies at the bottom and new sound arriving on the right. Visualizers require local playback. While ambient sound plays, **Fill the screen** spreads its moving picture across the whole room, and the controls fade after a few seconds until you touch the screen, move the pointer or press a key. On Android this also works upright.
- On desktop, the window button beside expand opens a separate visualizer with independent fullscreen and play/pause controls. **Settings → Keyboard shortcuts** lets you change, clear or reset shortcuts for the main window. The defaults are Space for play/pause, left/right for ten seconds back/forward, Shift with left/right for previous/next, S for shuffle, R for repeat, F for the listening room, V for the visualizer window and M for the mini player.
- Under **Settings → Appearance**, choose Dark, Light or Follow system. **Match theme to album artwork** is off by default. When enabled it switches between the two themes according to the current cover and keeps your choice as the fallback.
- With **Server** selected, open **You → History → Stats → Annual recap**. Choose a year and select a month to see its listening time. Each recap comes from that account’s counted plays, grouped by calendar year in UTC. Paused history adds no plays. Clearing history removes the source data. The server stores no separate recap.

## Offline playback

Update the server and apps together. Stay signed in to the same library.
**Settings → Streaming and offline playback → Offline mode** shows downloaded
music and lets you use your device library. It pauses server requests, sync
and downloads, even after a restart. Choose **Go online** to reconnect.

- Use **Download** on a server track, album, artist, folder or playlist.
  **Keep offline** on favourite tracks and mixes follows changes to the list.
  **Settings → Downloads** also lets you download the entire library, set a
  storage limit and manage saved music. Only files in your server library
  can be downloaded.
- Downloaded folders include all subfolders. After a server scan, open the
  app online. It checks for changes on reconnect, on return to the app and
  once a minute while visible. Use **Settings → Downloads → Sync downloads
  now** for an immediate check. A track removed from a collection stays on
  the device if another download needs it. If a folder disappears or comes
  back empty, Tonearm keeps the saved copy and shows a warning.
- On Android, downloads default to Wi-Fi only. A dedicated service keeps
  active transfers running in the background without playing music. Brief
  interruptions retry automatically. If Android stops the app, reopen it to
  resume the queue. Completed files stay saved and the interrupted track
  starts again.
- Streaming and new downloads default to **Original**. You can choose MP3 at
  128, 192 or 320 kbps separately for streaming and downloads, with a separate
  mobile data setting on Android. Conversion requires FFmpeg on the server
  (included in the full image). Signal Path shows the conversion. Saved
  collections keep their quality setting when they sync. Playback prefers an
  existing download, including one shared with another collection.
- [Dynamic downloads](docs/dynamic-downloads.md) can rotate recent additions,
  favourites, frequent plays and daily discovery picks within a separate
  allowance under the overall download limit. In **Settings → Downloads**,
  choose **Set up dynamic downloads…** and **Preview changes** to see what
  will fit. Manual downloads take priority. Choose **Keep offline** on any
  rotating track to keep it even if you turn dynamic downloads off.
- Streaming uses a separate 1 GB cache by default. Change its size, clear
  it or turn it off without affecting downloads. **Prefetch the following
  track** can cache one more track beyond the next song, on Wi-Fi only on
  Android. To guarantee offline access, use **Download**.

## Design

Smoked-acrylic glass over a warm near-black base, lit only by the album that
is playing. One component library serves the server admin UI, the desktop app
and the mobile app. See the [design language](docs/design/design-language.md).

## Development

Requirements: Rust (stable), Node 24+, pnpm, Docker. Full build and test
instructions, including building the Linux app and Android APK and testing
components on a phone, are in
[`docs/development.md`](docs/development.md).

Edit [`versions.json`](versions.json) and run `pnpm version:sync` to update
[component versions](docs/development.md#component-versions) and the Cargo lockfile.

For Google Play and direct installation on Android phones and TVs, see
[building signed APKs and app bundles](docs/development.md#android-releases).

```sh
cargo test --workspace
pnpm install && pnpm test
pnpm --filter @tonearm/design dev   # design gallery
cd apps/tonearm-app && pnpm tauri dev   # Linux player; see docs for Android
docker build -t tonearm . && docker run --network host -v "$PWD/config:/config" \
  -v /path/to/music:/music:ro tonearm   # then open http://localhost:8350
```

## Repository layout

```
crates/   Rust workspace: core, library, decode, engine, client, cast, server
apps/     desktop + mobile player (Tauri 2, native audio, shared React UI)
ui/       design tokens, shared components, admin UI
docker/   container build
docs/     plan, architecture decision records, design guide, test checklists
fixtures/ data shared by Rust and TypeScript tests
```

## License

[MIT](LICENSE). Third-party dependencies keep their own licenses; `cargo deny check`
keeps Rust dependencies to an allow-list of permissive and weak-copyleft licenses.
ffmpeg, in the default container image, runs as a separate program and is not linked
(see [ADR 0005](docs/adr/0005-transcoding-and-ffmpeg.md)).
