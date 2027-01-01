# Tonearm roadmap decisions and examples

These notes describe the planned [next cycle](PLAN.md#next-cycle). The
checklists in the project plan track implementation.

## Library and playback choices

| Feature | What a listener would do | First version |
|---|---|---|
| A–B repeat | Tap **A** at 1:12 and **B** at 1:28 to repeat those 16 seconds. | Add waveform controls for seekable playback. Make the active loop visible and easy to clear. |
| Playlist folders | Put *Rainy days*, *Instrumental* and *Deep work* under *Focus*. | One private level per user. Removing a folder returns its playlists to the top level and preserves collaborators. |
| Personal tags | Apply *Bass test* to a track, album or playlist and find it later. | Share the same picker and tag list between screens. Use tags in search and smart playlists. |

Use a searchable bottom sheet on phones and show only a few chips plus an
overflow count. Renaming a tag updates every use, including saved rules.
Keep hearts for favourites. Star ratings and typed custom fields are outside
this cycle.

Two other choices affect existing behaviour.

- **Headphones.** Keep an active session playing through a route change. For
  auto-resume, remember whether disconnection caused the pause. Offer a short
  reconnect window per trusted device. Starting a deliberately paused or older
  session on every connection would require a separate preference.
- **Personal radio.** A saved station still gives its owner a fresh queue.
  A scheduled station has a shared clock. If a track began at 08:02, a listener
  joining at 08:03 hears it a minute in. Start with a schedule of known track
  lengths so the server can calculate the current position while idle. Decide
  later whether a listener can pause privately and jump back to live.

## Album material and people

Start with files beside the album and existing tags. Tonearm's current
[online matching](../README.md#online-metadata) can provide the release ID.
Expand the optional [Cover Art Archive lookup](https://musicbrainz.org/doc/Cover_Art_Archive/API)
to list images for that exact edition. [Artwork types](https://musicbrainz.org/doc/Cover_Art/Types)
include back covers, media and booklet pages. Availability varies. Show the
images that exist, keep their source visible and avoid filling gaps with
pages from another edition. Use generated test images to exercise the reader
even when the local collection has no scans.

Make a credited person clickable even when offline. For example, selecting
a mastering engineer lists their other records on this server. With online
metadata enabled, use a confirmed [MusicBrainz relationship](https://musicbrainz.org/doc/MusicBrainz_API#Relationships)
or identifier for additional credits and profile links. Ask for review
when names collide. A web biography is optional and needs a source.

## Home Assistant

Publish a Tonearm-maintained integration in the [built-in Marketplace](https://contributors.home-assistant.io/blog/2026/12/01/new-integrations-go-to-the-marketplace/).
Home Assistant curates Core separately. Use a dedicated integration repository
with a setup flow and versioned releases. Follow the [packaging guide](https://contributors.home-assistant.io/marketplace/guides/integrations/),
test via **Add from link**, then pass Hassfest and Marketplace validation,
publish a stable release and submit to the [public catalog](https://contributors.home-assistant.io/marketplace/guides/catalog/).
Keep the link available during review.

Build a small integration that runs in Home Assistant. The administrator
pairs it to Tonearm with access to selected outputs and actions. Each exposed
Connect player, receiver or group appears as a [media player](https://contributors.home-assistant.io/core/entities/media-player/).
Home Assistant sends controls to Tonearm, which continues handling the audio.
Start by [polling a shared snapshot](https://contributors.home-assistant.io/core/integrations/fetching-data/)
and add event updates for playback changes. Use stable IDs and mark unavailable
players offline instead of creating duplicates on reconnect.

For a first test, expose one browser kiosk, start a playlist, adjust volume,
pause from the phone and verify the dashboard follows. Then trigger a Tonearm
scene from an automation. A doorbell automation could briefly lower the room's
volume and restore it only if nobody adjusted it in the meantime.

## Music jukebox

**First version with a phone**

1. In Tonearm, select an album, playlist, station or scene and choose **Make
   music card**. The server stores a revocable card ID and its selection.
2. Print the QR code next to the cover or write the same reference to an NFC
   sticker. The card contains no login credentials or permanent stream URL.
3. Scan with a signed-in phone. Preview the selection, choose a permitted
   output and play. Reassigning the card later keeps the printed artwork usable.

**Hands-free version for a room**

Pair a dedicated reader to one output. A small computer with a USB NFC reader
can send the card ID to Tonearm on the LAN. Ignore repeated reads until the
card is removed. An unknown card or offline room should never redirect playback
to another speaker. A camera or USB QR scanner can use the same mapping.

Alternatively, Home Assistant documents a [tag-based jukebox](https://www.home-assistant.io/integrations/tag/#automation-building-an-rfid-jukebox).
Its automation can use the scanned tag to select music and the reader ID to
choose the Tonearm player. One album card could play through the Sonos in the
kitchen or the Google TV in the living room depending on where it is tapped.

Try a real QR print and NFC sticker, repeat a scan while playback starts,
revoke the card, and try again from a second account. Test reader reconnects
and an offline output. Check that stale requests never restart playback later.

## Visualizer prototypes

### Shader effects

A [fragment shader](https://developer.mozilla.org/en-US/docs/Web/API/WebGL_API/Tutorial/Adding_2D_content_to_a_WebGL_context#fragment_shader)
is a small GPU program that calculates pixel colours. Feed it Tonearm's
spectrum, bass, loudness, beat timing and artwork palette. A scene could
look like an aurora in the cover colours, with bass bending the ribbons and
high frequencies bringing out fine particles. The existing controls could
offer a style, intensity and motion speed.

This is a low priority. Start with one built-in effect on desktop. Compare frame time and power
usage on phones and TV. Stop rendering when hidden and offer a still image
for reduced motion. For Listening Room video, the server would render
frames before encoding. Measure render and encode time separately and fall
back to the current cover scene if the server cannot keep up.

### Spatial visualizer

Show this style in Visualizer only when the active output carries surround
audio and channel levels are available. Draw the listener in the centre and one meter per
channel of the current output. In a 5.1 soundscape, a train could light up
the left surround, then the front left and centre as it passes. Show the
low-frequency effects channel separately. In 7.1, show side and rear pairs.
Hide the style for mono, stereo and downmixed output to stereo, even on a
surround-capable receiver. Switch back to the last available style.

The [analysis tap](../crates/tonearm-engine/src/analysis/tap.rs) keeps
stereo PCM and, for [spatial subscribers](phase-28.md#spatial), lightweight
peak and average levels per channel after routing and before any AC-3
encoding. Label the measurement point. It describes the signal Tonearm sends. It cannot verify the speakers
in the room or reconstruct exact object positions from ordinary music.
For generated soundscapes, a separate overlay could show the source positions
already known to the renderer. Check the display with one channel active at
a time, then compare with physical 5.1 playback.
