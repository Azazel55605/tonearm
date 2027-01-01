# Manual test checklist

Things automated tests and CI cannot prove. Tick them on real hardware before
calling a phase done, and note the device, OS and version you used.

## Phase 0

### Container on a NAS or Linux host

- [X] `docker compose up -d` with `docker-compose.example.yml` (paths and ids adjusted).
- [X] `docker ps` shows the container as `healthy` within a minute.
- [X] `curl http://<host>:8350/healthz` returns `{"status":"ok",…}`.
- [ ] Files created in `./config` are owned by the configured `PUID:PGID`.
- [ ] `docker exec tonearm ps` shows `tonearm-server` running as that user, not root.
- [ ] `docker stop tonearm` finishes in under 2 seconds (clean SIGTERM handling).
- [X] The `/music` mount is read-only: `docker exec tonearm touch /music/x` fails.
- [ ] On an arm64 NAS, the image pulls and starts without emulation warnings.

### Design language in target browsers and webviews

Open the gallery (`pnpm --filter @tonearm/design build`, then serve
`ui/packages/design/dist`) and check:

- [X] Glass blur is visible (not plain dark boxes) in Chromium, Firefox and Safari.
- [X] On desktop, in the server admin and on a phone, compare 0%, 65% and
      100% glass transparency over album colours. Compare the area where the preview
      panes overlap with each single pane.
- [X] Compare grain at 0%, 35% and 100% on a large background and a glass panel.
      Check for repeating blocks, toggle fine grain off and back on, then reopen
      the app or browser and check that the strength was remembered.
- [X] Scrolling the album grid stays smooth with glass panels on screen.
- [ ] With the OS "reduce transparency" setting on (macOS/iOS), glass turns opaque
      and the ambient light disappears.
- [ ] With "reduce motion" on, sheets and dialogs appear without sliding.
- [X] Tab through the desktop frame: every control shows a focus ring, order is logical.
- [X] Open the Signal Path sheet from the player bar: focus moves into it, Escape closes it,
      focus returns to the button.
- [ ] VoiceOver / TalkBack / Orca reads the trace as "Signal path, Bit-perfect…".

- [X] Now Playing: the cover morphs from the player into place (Chromium-based
      engines; elsewhere the view switches instantly), the background drifts only
      while playing, and lyrics follow the song and pause following when scrolled.
- [X] Changing track crossfades the ambient light and the glass tint over about 0.7 s.
- [X] Queue: drag a row by its handle; with the handle focused, arrow keys move it
      and a screen reader announces the new position.

In the player and server admin, right-click the page and try F5, Ctrl/Cmd+R,
Ctrl/Cmd+plus and Ctrl/Cmd+wheel while editing a field. Check that the edit,
normal scrolling and keyboard paste still work.

### App skeleton on devices

Build as described in [development.md](../development.md#desktop-and-mobile-app),
open **Diagnostics** and record, per device: OS version, webview version, which
features are supported, and the frame rate while scrolling the album grid.

- [X] Arch Linux. Download the release PKGBUILD, run `makepkg --verifysource`,
      then build and install it on a clean system. Start Tonearm from the
      desktop menu and check the version against the desktop release.
- [X] Linux (WebKitGTK): the window opens, Diagnostics shows `linux · desktop` and
      the engine bridge shows a bit-perfect Signal Path.
- [X] Linux: glass blur renders; the app stays smooth (note fps) on integrated graphics.
- [X] Linux, X11 and Wayland sessions both work.
- [X] Android phone: the APK installs and opens; Diagnostics shows `android · aarch64`
      and the engine bridge works.
- [X] Android: force-stop and reopen Tonearm several times with a saved server,
      then in device-only mode with a large local library. Each cold start
      restores the chosen library without a `server_status` error or a flash
      of the Connect screen. Check a fresh install still opens Connect.
- [X] Android: content sits clear of the status bar, notch and gesture bar; Now
      Playing's background reaches the screen edges.
- [X] Android: swipe down on the top of Now Playing closes it. The system back
      gesture closes the open sheet before returning to the album or library.
- [X] Android: note fps for the album grid and Now Playing on a mid-range phone; if
      blur is slow, turn off **Settings → Advanced materials → Glass surfaces** and compare.
- [X] Android: rotating the phone and using split screen keep the layout usable.

Checked so far (development machine, not real hardware): Linux release build
starts on Wayland; Android 16 emulator (x86_64, WebView Chrome 158) installs and
runs the app, all five webview features are supported, the engine bridge
returns a bit-perfect Signal Path, and Now Playing fills the screen edge to edge.
After deferring the main window until app state is ready, a fresh Android 16
emulator install opened Connect. Five forced cold starts restored the empty
device library and five restored a saved test session with its server offline.

Webviews still to check: WebView2 (Windows), WKWebView (macOS, iOS), and Android
System WebView on older phones.

## Phase 1

### Server on a NAS or Linux host

- [X] With a real library (thousands of albums), the first scan finishes and
      the admin shows the expected album and track counts. Note the time.
- [X] A second scan with no changes finishes in seconds and reports no changes.
- [ ] Retag one album with a tag editor, scan: only that album updates and its
      track ids (and any app queue) stay valid.
- [ ] Albums with CUE sheets show one track per CUE entry with correct starts.
- [ ] Odd files (DSF, APE, WavPack, ALAC in M4A, Opus) are listed with the
      right format, or counted as unreadable without stopping the scan.
- [ ] A music folder on a network share (SMB/NFS) scans; a share that goes
      away is reported as "Not found" rather than emptying the library.
- [X] Streaming a hi-res track to a browser or `curl` with seeking (Range)
      plays and matches the file (`cmp`).
- [X] Apps or `avahi-browse -r _tonearm._tcp` see the server on the LAN with
      `network_mode: host`.
- [X] Admin UI in Firefox, Chrome and Safari: setup, sign-in, add folder,
      scan with live progress, add/delete users, sign out.
- [ ] Ten wrong passwords lock that username for 15 minutes; others can still
      sign in.

Reported so far: the container installs and starts from the compose example,
the first scan of a real library finishes and lists it, and the admin UI works
in Firefox. Safari, network shares and mDNS are still to check.

### Library folders, exclusions and the folder view

- [X] Two or more library folders (in Docker: separate mounts added with
      Choose…) scan together; each shows its own track count.
- [X] Choose… opens folders on the server (the container's view in Docker)
      and adds the chosen one; hidden folders are not listed.
- [X] Excluding a subfolder (from the folder table or the Folders tab)
      removes its albums at once; a full rescan keeps them out.
- [X] Include again, then scan: the music returns with the same album artwork.
- [X] The Folders tab matches the layout on disk for a large library, including
      folder names with non-ASCII characters, and opens deep folders quickly.
- [ ] Folders on a network share can be excluded and browsed.

## Phase 2

### Engine: ALSA output on Linux

`cargo run -p tonearm-engine --example alsa-devices` lists devices; with a
device, rate and bit depth it opens the device and prints what the driver
accepted, without playing anything.

- [X] Every sound card's `hw:` devices are listed, with names matching `aplay -l`.
- [ ] A USB DAC opens at 44.1, 48, 88.2, 96, 176.4 and 192 kHz in 16 and
      24 bits; the reported rate and format match what was asked for.
- [X] Opening a `hw:` device that PipeWire or PulseAudio holds fails with a
      message saying the device is in use, not a crash.
- [X] Playing a 24/96 FLAC album through the player to a `hw:` device: the
      DAC's display (if it has one) shows 96 kHz, tracks join without clicks
      or gaps, and switching to a 44.1 kHz album changes the DAC's rate.
- [X] Pausing and resuming doesn't skip or repeat audio; seeking is immediate.
- [ ] Unplugging the DAC mid-track reports a device error and stops cleanly.

Checked so far (development machine): the onboard ALC256 opens as
`hw:CARD=Generic,DEV=0` at 96 kHz/24-bit (S32_LE) and 44.1 kHz/16-bit
(S16_LE) with matching reported values; no audio was played.

### Desktop app with a server

Run a server (`cargo run -p tonearm-server`, or the container), then
`pnpm tauri dev` in `apps/tonearm-app`.

- [X] Connecting with a wrong password shows the server's message; the right
      one opens the library, and the app stays signed in after a restart.
- [X] Albums show their covers; Folders matches the server's layout; Search
      finds artists, albums and tracks as you type.
- [X] Playing an album on the **silent output** advances through every track
      with the position moving, and Next/Previous/seek work.
- [X] Playing a 24/96 FLAC album to a `hw:` device: the Signal Path shows
      every stage bit-perfect, the DAC runs at 96 kHz, tracks join without gaps.
- [X] Playing to **Default** (PipeWire): sound comes out, other apps keep
      sound, and the Output stage says Unknown with a note.
- [ ] Choosing a `hw:` device while PipeWire holds it shows the "in use"
      message instead of failing silently.
- [ ] A CUE-split album plays each track from the right point.
- [X] Stopping the server mid-track shows an error and the app recovers when
      the server is back.
- [X] Disconnect forgets the session (no `server.json` left).
- [X] Library → Folders: tiles show each folder's cover (its own album's, or
      one from inside); the list view shows small covers; the choice, the
      folder and the track order are remembered after a restart.
- [X] In a folder with several albums, tracks follow album and track number;
      "Title" and "File name" reorder them.
- [X] Closing Now playing, or Back from an album, returns to the same folder
      and scroll position.
- [ ] An HTTPS server with a self-signed certificate is refused with a
      certificate message, and connects with "Accept a self-signed
      certificate" ticked; the sidebar then shows "Certificate not checked".

- [ ] Select a USB DAC or Bluetooth endpoint, set its maximum rate, unplug it
      during playback and reconnect. Verify the pause, restored route and rate.
      Repeat while casting and check that the receiver keeps playing.
- [ ] On Windows, compare shared and exclusive WASAPI on the same DAC.
      Check the reported mixer rate and listen to a 24-bit integer FLAC in both.

## Phase 3

### Android releases

- [X] Follow the [signing instructions](../development.md#android-releases).
      Verify both artifacts use the intended certificate, version code and
      package ID `com.tonearm.player`. Confirm the keystore is backed up outside the checkout.
- [X] Install the APK on a test phone, download music and update to a higher
      version code signed by the same key. Check that the session and downloads
      survive and that playback, the USB output and background downloads work.
- [X] Sideload the APK on an ARM Android TV. Launch from the TV banner with
      only the remote. Check the first field has a visible ring, Up and Down
      move without opening the keyboard, and OK opens it on each field.
      On Google TV, enter the address, username and masked password in
      succession. Choose Done for each, reopen all three, and verify that
      Cancel preserves the original and OK saves a correction. Use Back to
      hide the keyboard without exiting setup. On older WebViews without
      native editing support, verify typing directly into the form.
- [X] With blank fields, move past the disabled Connect button and select
      Use without a server. On a fresh setup, sign in with the remote,
      including toggling the certificate checkbox. Check a failed login is
      easy to correct and holding OK does not submit twice.
- [X] Scroll down several album rows, open an album, play it, then use Back
      to return to the same cover. Check navigation into the sidebar and
      player, seek, media keys, and Back from menus, pickers and dialogs.
- [X] Upload the signed AAB to Play internal testing. Check device compatibility,
      install through Play and test an update from the same track.

On the Android 16 Google TV emulator (x86-64, 1080p), the native editor
accepted the server address via ADB and the username and password via Gboard
and D-pad presses. Cancelling an edit preserved the previous value. Reopening
the password field after a rejected login and correcting it opened the test
library. The playhead advanced and Back returned focus to the album cover.
The emulator ran without audio output. Physical ARM TV checks remain open.

### Android Auto

Use Google's [Desktop Head Unit](https://developer.android.com/training/cars/testing/dhu)
with a physical phone. For a sideloaded media APK, enable
[Unknown sources in Android Auto developer settings](https://developer.android.com/training/cars/testing#allow-unknown-sources)
for the test. A separate test package has its own login, music folders,
download store and Android permissions.

- [x] Confirm Tonearm works in the Desktop Head Unit with the sideloaded test APK.
- [X] Open the phone app once, grant local network access if prompted, sign
      in or add a device folder, and select Android system output. Check that
      Tonearm appears in the car launcher after reconnecting.
- [X] Browse Home, Library, Offline and Streaming. Check covers, favourites,
      recently played tracks, artists, albums, folders, mixes and playlists.
      Scroll to More in a large collection and choose a track on the next page.
- [ ] Leave the phone locked. Check pause, resume, previous, next, seek,
      queue selection, shuffle, repeat and the heart. Open the phone and
      confirm the same queue and position. Dismiss the phone app from Recents
      and reopen it. The car should keep playing through both steps.
- [ ] Ask the assistant to play a song, artist, album and playlist. Try an
      unknown title and cancel a slow selection by pressing Pause.
- [ ] Check a downloaded folder and a device track without network access.
      Verify only saved files appear in a partially downloaded collection.
      Reconnect and try a TuneIn preset and YouTube Music. Live stations
      should have no seek control.
- [ ] Start with the phone app process closed. Connecting should stay silent.
      Resume the last track, then disconnect and reconnect the DHU. Check
      focus loss during calls and navigation on a parked vehicle.

The Android instrumentation suite `CarBrowserTest` binds without an activity.
On a dedicated test install, pass `-e carTestAlbum Drive` for the transport
test with a two-song album named Drive, or substitute another album with
two distinct, searchable tracks long enough to seek past five seconds.
Pass `-e openPhone true` to open, finish and reopen the activity during
playback and check both the WebView and the continuing media session.
The emulator checks do not cover the Android Auto launcher, real assistant,
physical audio routing or an in-car head unit.

### Android TV interface

Run the [TV interface](../android-tv-ui.md) on the Google TV Streamer
using the remote.

- [X] Confirm the Streamer starts `tv.html` in the same APK that opens
      `index.html` on a phone and a landscape tablet. Verify the existing
      session, the native keyboard for search and login, and Back at the root.
- [ ] With an existing download on the TV, turn on **Settings → Connection →
      Offline mode**, disconnect the network and restart. Play the saved track
      from Home and from Library → Downloads. Check that device folders remain
      accessible. Restore the network and use **Streaming → Open Settings** to
      turn off Offline mode. Check focus, the signed-in account, the server
      library and the saved file. Repeat with no downloads.
- [ ] On a clean TV profile choose **Use music on this device**. With the
      remote, cancel the system picker once, then add a music folder from
      Home. Check scan progress and play a track. Reboot and confirm the same
      folder still opens. Add a track, rescan from Settings, then cancel and
      confirm folder removal. Verify the files remain on disk. On a TV
      without a system picker, check the message and the route back to sign-in.
- [X] Compare cold startup and scrolling against the previous test build
      using the same library. Hold Right along an album row during playback.
      Check input latency, missed keys, frame timing, memory and audio dropouts.
      Return to the same album after opening it. Check the first and last
      items in a large folder, a playlist with unavailable tracks and a mix.
- [X] Start a collection from the second page, enqueue another next, then
      jump and shuffle. Change the queue from another Tonearm Connect client.
      Verify the track, progress, Signal Path and current queue page agree.
- [X] Hide Tonearm, skip with media keys and reopen. Check that the progress
      feed sleeps while hidden and resumes without a full queue refresh.
      Sign out and use a server with overlapping cover IDs. Verify old
      thumbnails and collection handles are discarded.

### Android

Verified on the Android 16 x86-64 emulator with a separate Tonearm server and
two generated FLAC tracks. Sign-in rejected an untrusted HTTPS certificate and
succeeded with the connection-specific exception. Album artwork, library
browsing, search, lyrics, details, queue and Android Back worked in the APK.
Android reported an active 44.1 kHz AudioTrack and switched to 96 kHz on skip.
With the screen off, media keys and server Pause/Stop controlled the native
player. Reloading the WebView kept playback running. A cold launch restored
the second track paused at its saved position. The optimized APK also passed
the screen-off playback and server transport checks.

- [X] On a phone, connect to the server over Wi-Fi and play through the speaker,
      wired headphones and Bluetooth. Unplug headphones and check that playback pauses.
- [X] On Android 17+, grant nearby devices access and connect to a LAN server.
- [X] Lock the phone for several tracks. Check the title, position, seek,
      play/pause and skip controls on the lock screen and a Bluetooth headset.
      An incoming call or another app taking audio focus should pause Tonearm.
- [ ] On Android 14+, select a USB DAC in Output. Play 16/44.1 and 24/96
      lossless tracks. Check the DAC's rate display, listen across a gapless
      boundary and compare the reported mixer, rate and PCM container in Signal path.
- [ ] Try a DAC without bit-perfect mixer support and a pre-14 phone.
      Check that playback works through the shared mixer and reports Modified.
- [X] Disconnect the DAC during playback, select Android system output, and
      resume. Reconnect the DAC and check that it reappears in Output.

#### Android background and high-resolution audio

On the Android 17 emulator, a stereo 24-bit/192 kHz WAV streamed from the
server for five minutes with the screen off. The media position advanced five
minutes and AudioTrack counted zero underruns. The virtual speaker mixed at
48 kHz. With a 32-bit/384 kHz source, the shared AudioTrack accepted 32-bit
PCM at 192 kHz and Signal Path reported the conversion.

With the emulator screen on, High-resolution AudioTrack and AAudio each played
a server-hosted 24-bit/384 kHz stereo FLAC at 192 kHz for over five minutes.
Both reported zero underruns and a 400 ms buffer. AAudio reported 48 kHz/16-bit
hardware on the shared virtual speaker. A virtual SBC receiver decoded the
997 Hz test tone through both Android system output and the named Bluetooth
device. The 96 kHz cap, settings persistence and copying the live report were
also exercised in the installed app.

- [X] On the Xiaomi 17T Pro, stream a long 24-bit/192 kHz track over Wi-Fi.
      Lock the screen for at least five minutes. Listen for slowing or dropouts
      and compare elapsed time, play position and the Signal Path underrun count.
- [X] With the MOONDROP Pudding connected, play a known track through Android
      system output and then the named headphones in Automatic. Listen on both
      routes and copy the Android audio report from Diagnostics. Compare the
      source and stream PCM with the active Bluetooth codec, sample rate and
      bit depth in Android developer options.
- [X] With the DUSK DSP cable and the screen on, play the same 384 kHz file for
      five minutes in High-resolution AudioTrack and AAudio. Try the system
      output and the named USB DAC. Compare no rate limit, 192 kHz and 96 kHz.
      Record the actual PCM rate, USB mixer or sharing mode, device queue,
      underruns, longest feed gap, network read-ahead and the rate on the DAC
      if available. Check pause, seek and switching modes during playback.

On Android 17, the USB host permission dialog granted access to a virtual UAC1
DAC. A streamed 384 kHz FLAC played through its fixed 48 kHz/16-bit endpoint.
The virtual LHDC V5 headphones started at 48 kHz. After Android granted the
per-headphone association, Tonearm requested 96 kHz and Android reported
96 kHz/24-bit. The receiver got LHDC media packets. With **Match the track**,
changing tracks switched the link from 44.1 to 96 kHz. During playback, forcing
48 kHz in Android developer options briefly changed the link to 48 kHz, then
Tonearm restored 96 kHz/24-bit. The emulator's Bluetooth audio driver rejected
192 kHz after the Bluetooth stack acknowledged the request.

- [X] Select the DUSK output labelled **USB exclusive**, allow USB access, and
      play a 384 kHz track with **Maximum PCM rate** set to **No limit**. Check
      the reported DAC clock, significant bits and stream container. Check
      mute, volume, pause, seek, unplug and switching back to the Android output.
- [X] Select the Pudding and set **Bluetooth codec profile** to **Highest
      supported**. Grant access to the named headphones. Compare the requested
      and active wireless codec, rate and depth in Diagnostics with Android
      developer options. Try **Match the track** across different sample rates,
      then reconnect the headphones and check that their profile is reapplied.

On the Android 17 emulator, attaching a virtual USB DAC during a 96 kHz FLAC
opened Android's permission dialog while playback continued. Granting access
switched to USB exclusive with zero reported underruns. Unplugging paused the
track. Reconnecting on a different USB address restored the DAC's 96 kHz cap
and kept the same queue and position. A paired Bluetooth headset also regained
its saved shared mode and 192 kHz cap after Android assigned it a new port.

- [X] On the Xiaomi, connect the DUSK during playback, select USB exclusive,
      and move between screens during the handoff. Unplug and reconnect it,
      check its saved rate cap and resume the same track. Repeat with the
      Pudding and its Bluetooth profile. Connecting either device while casting
      should keep the receiver in control.

#### Android touch controls

- [X] Pinch and double-tap in the library, then swipe between views and drag
      the seek slider. The page should retain its scale.

The Android 16 emulator passed library swipes, breadcrumb navigation, search,
filters and switching between tiles and rows in a folder containing only tracks.
Now Playing passed cover swipes, the lyrics transition, queue dismissal with
Android Back, and closing with a tap or downward swipe on the handle. On a
ten-minute FLAC with about 3:29 cached, the seek thumb followed a drag to 9:01.
Native playback kept its position during the drag, then resumed at 9:01 and
fetched audio there. Playback controls were reachable in landscape.

- [X] Open a deep folder on a phone. Tap its parent in the compact path, then
      open the ellipsis and jump to an earlier folder. On a slow connection
      the path and its sheet should stay usable while folder contents load.

On the 360 CSS-pixel-wide Android 16 emulator, the compact path stayed on one
line through five folder levels. The parent button and the ancestor sheet both
navigated by touch and kept the path mounted. The Linux app and the server admin
use the full-width breadcrumb. The Android emulator, WebKitGTK desktop app and
Chromium server admin restored the saved grain strength after reopening settings.
The signed APK also retained a touch-selected 82% after a cold start.
Android and Chromium screenshots showed separate single- and double-pane regions
and increasing grain at 0%, 35% and 100%.

- [X] On a phone, drag the seek thumb back and forth on a long track over
      Wi-Fi. Release beyond the buffered section and check where playback resumes.
- [X] Open Now Playing and immediately swipe down. Reopen it, swipe the cover
      left and right, then scroll through lyrics without closing the player.
- [X] Open a deep folder, switch between tiles and rows, and play the last
      track. Check the last row clears the floating player and navigation bar.

On the Android 16 emulator, the visible part of the library matched pixel for
pixel before, during and after a held downward drag on Now Playing. Opening an
album, artist or folder showed the selected name on the next animation frame
with the local fixture server. The emulator also exercised album sorting in
Filters, cover and lyric transitions, downward dismissal of Queue and Details,
and scrolling the parent-folder menu in a 20-level collection. Android's system
media card displayed the matching cover on two albums and cleared it on the
track without artwork.

- [X] On a phone, open a large album over Wi-Fi, drag Now Playing partway down,
      pause your finger, and check that the same library content is visible.
      Release, then tap a folder immediately after swiping to the Folders view.
- [X] In Android's media controls, play two albums with different covers and
      then a track without artwork. Check the notification shade and lock screen
      after each change.

On the Android 16 emulator, the browse bar stayed pinned while a folder
scrolled. Swiping to Artists and immediately tapping Folders restored the
same path and scroll position. The cover and title each moved 154 CSS pixels
with the finger during a drag. Reversing kept the native queue on the original
track. Completing the gesture brought the already loaded neighboring cover into
view. The search outline had room on both sides. During a seek to 1:01, the
thumb kept its color while the decoder caught up. Keyboard focus showed the
outline and the right arrow advanced playback by one second.

- [X] On a phone, scroll a folder, swipe the browse bar toward Artists, then
      reverse before lifting. Check the selected tab, folder path, and scroll
      position. Complete the swipe and immediately tap Folders to return.
- [X] Queue two tracks with different covers. Drag slowly, reverse, then swipe
      again to skip. Check the cover and title against your finger and watch
      the seek bar for a flash during several quick scrubs.
- [X] Turn a phone to landscape. Check that the tab bar and mini player share one
      row, the library title, browse tabs, source switch and tools share another,
      and nothing hides under a display cutout on either side. Open Now playing,
      an item menu and the filters, then rotate back to portrait mid-sheet.
- [X] On an Android tablet, check the sidebar layout with the player bar in both
      orientations: system bars and cutouts stay clear, the back button leaves
      detail pages and Now playing, and a split-screen window narrower than a
      phone switches to the tab bar layout and back.

### Server admin on phones and tablets
- [X] Open the admin page in a phone browser. Check the tab bar, the More sheet,
      Sign out, and that user, folder and scan rows read as stacked blocks
      without scrolling sideways. Repeat in landscape and on a tablet, which
      gets the sidebar.

### Desktop app: playback controls and the system

- [X] Media keys (play/pause, next, previous) control Tonearm; the desktop's
      media widget (GNOME/KDE) or `playerctl metadata` shows the track, album
      and cover, and seeking from there works.
- [X] Play next / Add to queue on tracks and albums; in Now playing the queue
      can be reordered, items removed, cleared, and a row plays when chosen.
- [X] Shuffle keeps the current track and shuffles the rest; turning it off
      restores the order. Repeat all wraps the queue, repeat one replays the
      track, Next still moves on. Shuffle library plays random tracks.
- [X] Quitting and restarting the app shows the same queue and track, paused
      at about the same position; Play continues there.
- [X] Switching the output device while playing carries on with the same
      track and position on the new device.
- [X] Lyrics show in Now playing for tracks with embedded lyrics or a `.lrc`
      file next to them; synced lyrics follow the song.
- [X] On the server and in an Android device folder, put `01.song.LrC` beside
      `01.song.flac`. Rescan and verify the timed lyrics. Rename the sidecar
      to `01.song.lrc`, edit a line, then remove the sidecar. Verify that
      lyrics and search results follow each change after scanning.
- [X] Linux desktop (WebKitGTK): play a track with a synced sidecar longer than
      the Lyrics tab. The current line stays centred during playback, after
      a seek and when returning from Queue. Scrolling by hand pauses following,
      then it resumes. The first and last lines can also centre in a short window.

### Server: streams and users

- [X] Now streaming lists each playing app (device, track, format, output);
      Pause and Stop there reach the app within a few seconds.
- [ ] Switch from a playing server track to a device file on desktop and
      Android. Repeat while paused. Check Now streaming on the next refresh.
      The entry should disappear without waiting for a timeout. Try a pending
      admin Stop during the switch and check that device playback continues.
      Return to the server and verify Pause and Stop work on the new stream.
- [X] Users: display names, last active and sign-ins show; Edit renames an
      account (the old name stops working), Sign out everywhere ends sessions.

### PipeWire output

- [X] Output → This device → "PipeWire (follows each track's sample rate)":
      sound comes out, other apps keep sound.
- [X] Playing a 96 kHz album then a 44.1 kHz one: `pw-top` shows the graph
      switching rate, and the Signal Path's Output stage shows the graph rate
      (Unknown when it matches the track, Modified when PipeWire resamples).
- [ ] With another app playing at a different rate, the Signal Path says
      PipeWire resamples.

### Windows (WASAPI)

- [ ] The installer (.exe or .msi from the Release app workflow) installs and
      the app starts.
- [ ] Output → This device lists each endpoint as "(exclusive)" plus "System
      default (Windows mixer)".
- [ ] Exclusive: a 44.1 kHz and a 96 kHz track both play; the DAC shows the
      track's rate; the Signal Path shows Bit-perfect; other apps are silent
      meanwhile.
- [ ] A rate the DAC doesn't take falls back (Signal Path shows the resample).
- [ ] Shared: plays alongside other apps; Signal Path shows Unknown.
- [ ] Pause, seek, skip and gapless album playback in exclusive mode.

### Album colours, cover tilt and the light theme

- [X] Desktop app: playing a strongly coloured cover tints the glass outline
      and the Now playing background with its colour (not grey-beige), and
      the colours change with the next track.
- [X] Desktop app: blur shows through glass with fine grain on.
- [X] Now playing (desktop): the cover leans toward the mouse anywhere in the
      view and settles when the mouse leaves.
- [X] Phone: Settings → Advanced materials → "Tilt the cover with your phone":
      the cover leans as the phone moves; off by default; off again stops it.
- [X] Theme → Light (cream) in the app and the server admin: text readable
      everywhere, including Now playing with a dark cover and menus over a
      black cover. Match system follows the OS setting while open.
- [X] Phone: tilt in every direction with a light and a dark cover. The cover
      and its shadow are never cut off, and no dark rectangle shows at its
      corners. Repeat in landscape.
- [X] Phone: pull Now Playing down slowly, let it go back, then dismiss it. The
      library sharpens as the player fades, with no hard edge. Do the same
      with the system back gesture and the handle.
- [X] Phone: scroll a folder list, open a folder, then swipe right slowly. The
      parent sharpens behind it at its old scroll position. Try cancelling,
      the system back gesture and the breadcrumb, also in a folder with
      hundreds of items, and check that it stays smooth on a slower phone.
- [X] Phone: drag Now Playing down slowly and quickly over a long album list,
      and swipe up out of a folder with hundreds of tracks. No grey or black
      blocks appear and nothing flickers, also on an older phone.
- [X] Phone: flick Now Playing closed quickly, then straight away tap a library
      tab and the mini player. Each reacts to the first tap.
- [X] Phone: open folders several levels deep, swipe back part way and all the
      way, and wait. No blur stays over a folder once it has settled.
- [ ] Repeat both with reduced motion and with reduced transparency.
- [X] Open and close Now Playing ten times with a long album list and a long
      queue, on a phone and in the Linux app. It never hitches, and the
      library is at its old scroll position afterwards.
- [X] Desktop: close Now Playing. The player bar's cover stays put while the
      large one shrinks onto it, with no gap or flash when it lands.
- [X] Linux app: drag along the seek bar with and without a waveform. The time
      and playhead follow the pointer, also past the bar's edge, and playback
      jumps once on release.
- [X] Narrow phone: both times and the repeat button stay well inside the
      controls panel, also for a track over an hour long.

### Receivers

- [X] Desktop: Output in the sidebar opens tabs for This device, Receivers and,
      when signed in, Tonearm Connect. This device lists only this computer's
      outputs. Phone: the Output tab lists the same destinations.
- [X] Each receiver shows a status within a few seconds of opening the screen:
      Available when idle, Playing with a Tonearm session, Offline when
      unplugged, and Checking… only briefly.
- [X] Chromecast: casting YouTube (or another app) to it shows In use; Take
      over asks first, then stops the other app and plays your queue.
- [X] UPnP / DLNA renderer playing from another app shows In use.
- [X] Play here with your queue paused starts it on the receiver; the page
      becomes the remote (now playing, volume slider, queue edits apply to
      the receiver).
- [X] A second device sees the receiver as Playing and can Join; both see
      queue edits.
- [X] Disconnect leaves the receiver playing; Stop playback stops it.
- [X] An offline receiver says when it was last seen; Check again updates it
      once it is back.
- [X] Server admin → Cast receivers shows the same status badges.

### Player volume

See the [control placement and call contract](../volume-and-tidal-ui.md).

- [X] With the amplifier turned down, play local PCM on desktop. Check
      100% unmuted on a bit-perfect path, 50% at about −12 dB, mute and
      unmute. Listen for clicks while dragging. Check the saved level after
      switching outputs and restarting. Repeat with EQ, resampling and a sleep fade.
- [X] On shared and direct UPnP and Chromecast sessions, change volume from a
      second controller. Check level and mute on the first. Try a turn of the
      slider followed immediately by a receiver switch. The new output should
      keep its level. Check the queue, playback position and history owner.
- [X] On Android, try the volume keys while casting to SYMFONISK with Tonearm
      open, in the background and with the screen locked. Check 2-point steps,
      volume limits, pause and mute. Check the phone's media level is preserved
      and that the keys control local audio again after disconnect.
- [ ] Group two Sonos rooms. Verify keys and the main fader change group
      volume while room controls stay independent. Leave the group and retest.
- [X] On a phone while casting, open the volume sheet from Now playing and
      from the speaker button in the compact player. Drag, use −/+ and mute;
      check the percentage follows volume keys and a second controller, and
      that a Sonos group says "Group volume". Check the button stays out of the
      action row in landscape and that local playback shows no volume button.
- [X] On desktop, check the player bar and Listening Room sliders while casting
      and playing locally, that the output name stays visible when casting in a
      narrow window, and that a Tonearm Connect player shows no slider.

### UPnP and Sonos

Basic Sonos playback was confirmed on SYMFONISK. The group, recovery and
hardware volume checks below are separate.

Follow the [receiver setup](../../README.md#upnp-receivers). Record the model,
firmware, reported formats, active stream and any manual overrides.

- [X] Scan from the server and each app. Confirm the Xbox and SYMFONISK show
      once per route. Check an existing saved room without adding it again.
      Compare volume and mute with the physical controls and the Sonos app.
- [X] On an idle receiver, search for a test track and start and stop it.
      Check artist, album and artwork. Verify history stays unchanged.
      Start the same track from another controller and check that Stop test
      leaves the new session playing.
- [X] On SYMFONISK try Auto with FLAC, MP3 and a high-rate source from a
      saved receiver and a direct sender. Check for audible playback and
      seeking. On a failed start verify a single 16-bit WAV retry with the
      same queue, then a useful startup note in admin if it fails. Check
      that choosing a specific audio format prevents the retry.
- [X] Try an original file, 24/192 converted to 16/48 FLAC, PCM WAV, MP3
      and a CUE cut. Compare Signal Path and admin, seek in both directions
      and check settings after a restart. Repeat with direct app casting,
      a local track and an offline download.
- [X] Enable preloading on a compatible renderer. Play a continuous album,
      listen across boundaries and check the queue and history advance once.
      Repeat with shuffle, repeat one, a queue edit, a skip and a manual stop.
- [ ] Check an existing Sonos group, then join a standalone room from a
      second controller. Confirm synchronized playback, separate room and
      group volume and mute, one shared queue and one history entry per play.
      Leave a group and verify the other rooms continue. Regroup in the Sonos
      app and verify Tonearm refreshes. Try the phone as a direct sender too.
- [X] On the Xbox or a UPnP TV try both video scenes, first H.264 MPEG-TS,
      then fragmented MP4. Check timed lyrics, pause, resume, time seeks,
      25.6-second encoder boundaries, track changes and automatic audio
      fallback on rejection. Record formats that require a manual override.
- [X] On Xbox compare Low, Standard, High, Ultra and Maximum with the same dark artwork at
      1080p30 and 1080p60. Check for rings in the background, crawling noise
      and stalls. Confirm the new bitrate applies on the next track and
      Maximum targets 20 Mbps at 30 fps and 30 Mbps at 60 fps.
- [ ] On a compatible 4K screen try experimental HEVC with 4K60 Auto.
      Confirm 3840 × 2160 at 60 fps and NVENC in admin and Signal Path,
      verify GPU activity and watch for dropped frames and audio drift.
      Disable GPU access and check the 1080p60 software fallback.

### Listening Room on Chromecast

Follow the [TV setup](../../README.md#listening-room-on-chromecast).
Record the model, firmware, network setup, FFmpeg build, GPU and quality.

- [X] Save a Google TV Streamer. Verify Audio only by default. Switch to
      Listening Room at 720p30, start playback and check the cover, ambient
      colour, title, artist, album and waveform. Confirm Signal Path shows
      lossy AAC stereo at 48 kHz.
- [X] Try timed embedded lyrics and a matching LRC. Check progress and the
      highlighted line after pause, resume, large seeks in both directions
      and across 25.6-second encoder boundaries. Listen for gaps or clicks.
      Check a CUE cut, missing artwork and a track without timed lyrics.
- [X] Join from another app, close the first, then skip, adjust volume,
      pause and resume. Check automatic advance, reconnect and Stop.
- [X] Choose Visualizer during playback. Verify the current track continues
      and the next gets the live spectrum. Try both 1080p rates and both
      encoder settings. Check server load, startup time and GPU activity.
- [X] On Chromecast and UPnP try Subtle, Lively and Off for Cover glow.
      Check bass hits and silence with centred artwork, lyrics and spectrum.
      Look for flashes after seeks or at 25.6-second boundaries. Verify the
      artwork stays still and each receiver remembers its own choices.
- [X] On both receivers, play Rain at the window for at least 90 seconds
      with NVENC, 1080p60, Maximum (30 Mbps) and Lively glow. Repeat with
      a single ambient sound and Subtle glow. Check for pauses every 5–10
      seconds or near 25.6 and 51.2 seconds, listen for audio gaps and
      check the gradients around the cover for banding. Compare Govee Reactive on and
      off. Record any `Slow Cast video segment` warnings and their wait times.
- [ ] Start the [NVIDIA Compose override](../../README.md#nvidia-acceleration-in-docker).
      On a Google TV Streamer, select 4K at 60 fps with Auto. Check both scenes
      at Standard and High. Check for sound and moving video after the Cast
      logo, across 25.6 seconds, after seeks in both directions and on Next.
      Confirm 3840 × 2160, 60 fps, HEVC / HLS and NVIDIA NVENC in admin
      and Signal Path. Repeat with HEVC / DASH under 4K streaming format.
      Check GPU encoder use on the host while the server generates segments.
- [ ] On a Chromecast that rejects 4K or stays at zero while loading, check
      for a 1080p60 retry on the same track after rejection or 12 seconds
      of buffering. Confirm only one history entry and no queue changes.
      Check which files the receiver requested in its startup note.
      A manual pause or ordinary rebuffer after playback must not restart it.
- [ ] With GPU access disabled, repeat 4K60 Auto and confirm the stream shows
      1080p60 Software. Ensure the saved preference remains 4K60.
- [X] Rescan and restart the server. Confirm settings survive per receiver.
      Verify fallback with missing FFmpeg or a TV rejecting video, then
      check normal audio on Cast speakers, UPnP and direct app casts.
- [X] Return to Audio only and start a track. Check the original audio path
      and confirm that the previous playlist, segment and cover URLs expire.

### Item menu

- [X] Desktop app: right-clicking a track, album, artist or folder opens its
      menu at the pointer (no WebKit menu); Escape or a click outside closes
      it, and focus returns to the item. The Menu key and Shift+F10 open it
      for the focused item.
- [X] Phone: long-pressing a card or row opens the sheet with a short
      vibration, without selecting text and without also opening the item;
      scrolling a list never opens it. Swipe down closes the sheet.
- [X] Phone: track rows show only "⋯", which opens the same sheet.
- [X] Play and Shuffle on a folder include its subfolders; on an artist they
      play every album.
- [X] Show in folder opens the Folders view at the track's folder.

### Offline downloads

Verified with the Linux release app on a virtual display with reduced motion
and on an Android 16 emulator. Both downloaded the same 24-bit / 96 kHz FLAC
and played it after a cold start with the server unreachable. The Linux app
restored a named PipeWire sink and its 48 kHz limit. The Android download
waited for Wi-Fi and matched the original file's SHA-256 after completing.

- [X] Download a track, take the server offline, restart Tonearm and play it from
      Manage downloads. Seek and check for the downloaded original in Signal Path.
- [X] Queue a download with Wi-Fi off on Android. Reconnect and check that it
      finishes automatically and still plays after restarting without the server.

- [X] Download an album from its menu: the Library header button shows a
      progress ring; its panel shows the album with progress, Pause and
      Cancel; Pause all stops it and Resume all continues.
- [X] When it finishes, the album card and its tracks show the downloaded
      icon, and the menu offers Remove download.
- [X] Download a track of that album: it's done at once (already stored).
      Removing the album keeps that track marked.
- [X] Settings → Downloads → Storage limit 5 GB: downloading more than fits
      says how much is needed and how much is left.
- [X] Manage downloads: sorting by size, Show tracks, Remove all (asks
      first). Downloads survive restarting the app.
- [X] Phone: the header button, the panel as a sheet, and Settings →
      Downloads with "Download over Wi-Fi only".

## Streaming and offline playback

- [X] Download a parent folder. Add a track inside an existing child, a new
      subfolder and a similarly named sibling outside the parent. Rescan.
      With the app visible, only the first two additions download within a
      minute. Repeat with **Sync downloads now** and after reconnecting.
- [X] Go offline during sync. Only complete tracks appear. Restart, browse
      the folder tree, open Show in folder and play the new tracks. A missing
      or empty server folder leaves the saved copy in place.
- [X] Turn **Offline mode** on with a reachable server. Restart, verify no
      new server requests or downloads, play a saved track and a device track,
      then choose **Go online** and verify the queue resumes.
- [X] On a physical Android phone, queue a large folder without playing audio.
      Switch apps, lock the screen and check several tracks finish. Interrupt
      Wi-Fi with Wi-Fi-only enabled, reconnect and check progress. Pause,
      resume and finish the queue. Verify the download service stops.
- [X] Keep favourite tracks and a mix offline. Change favourites, a smart
      playlist rule and a saved playlist on a second client. Check the saved
      lists and verify a separately downloaded track survives removal.
- [ ] Stream an original over Wi-Fi and MP3 over mobile data. Check Signal
      Path, seek and play across track boundaries. Download MP3, restart
      offline and verify playback, including a CUE track. Check the server
      original is unchanged.
- [ ] Set a small streaming cache, replay a song and skip ahead. Check the
      cache stays within budget, prefetch stops on mobile data and clearing
      the cache leaves saved tracks playable.

### Dynamic downloads

- [X] Preview all four sources with a small shared budget. Put the same
      track in multiple sources and a pinned album. Check it is saved once.
      Preview again without saving and verify the download list is unchanged.
- [X] Save different qualities per source. Check Signal Path offline, including
      a CUE track. Change one quality and interrupt the transfer. Verify that
      the prior copy plays until the new file is complete.
- [ ] Add a track on the server and change favourites on another device.
      Check automatic rotation and **Sync downloads now**, including a
      previously empty source. Pin a rotating track while offline, restart,
      turn off rotation and confirm it and all manual downloads survive.
- [ ] Lower the overall limit, then queue a large manual folder. Check automatic
      items give way first. Test a nearly full volume and a failed replacement.
      Free space and retry. A partial file must never be shown as playable.
- [X] On Android, switch between Wi-Fi, metered Wi-Fi, mobile data and wired
      Ethernet where available. Verify the global Wi-Fi switch and the extra
      automatic policy. With charging required, unplug mid-transfer, lock the
      screen and reconnect. Verify foreground restrictions and resume after
      reopening the app. Repeat on a laptop with battery and AC power.
- [ ] Disable automatic downloads or switch accounts while the server is slow.
      A late response must never recreate a removed item or affect the new account.

## Offline mode and music on this device

- [X] With a saved server that is switched off, the app opens straight into
      the library, which shows downloads only ("Downloads" above the title,
      "Shuffle downloads").
- [X] Desktop footer: "Offline · showing downloads" with a countdown; Try now
      checks at once. Phone: the Offline pill opens a sheet with Try now,
      Server settings and Disconnect.
- [X] Start the server again: within a minute (or on Try now, returning to
      the app, or a network change) "Back online" shows and the full library
      returns without leaving the current screen.
- [X] Offline, Download needs the server. Show in folder opens the saved
      location when available. Play and Shuffle work for downloaded tracks.
- [X] Download a folder with subfolders, plus an album from another folder,
      then go offline: Folders shows the library folders with the same
      subfolders and breadcrumbs as online, and the album sits in its own
      folder. Playing a folder plays it folder by folder.
- [ ] Revoke the session on the server: the app asks to sign in again and
      doesn't keep retrying.
- [X] Connect screen → Use without a server opens the This device library;
      Settings → Server → Connect to a server returns to the Connect screen.
- [X] Settings → Music on this device → Add folder opens the system folder
      picker (desktop dialog; Android Storage Access Framework). The folder
      is listed with its track count; Scan again and Remove work, and files
      are never changed.
- [X] While scanning, "Scanning… N tracks" shows under the Library header and
      new albums appear.
- [X] Android: a folder picked from the SD card or internal storage still
      plays after restarting the phone.
- [X] Play a local track: Signal Path's transport reads "Local file". Cast a
      local track to a receiver on the network through the app's relay.

## Playlists

Needs the server API, `api_send`, `local_send` and the downloads change from
`docs/superpowers/specs/2026-12-11-playlists-design.md`.

- [X] Desktop: Playlists in the sidebar opens the grid; the most recent playlists are listed under it and open in one click.
- [X] Phone: the tab bar shows Library, Playlists, Output and Settings; Diagnostics opens from Settings, and Back returns to Settings.
- [X] New playlist with a name and description; it appears first in the list and in the sidebar.
- [X] Add to playlist… on a track, an album, an artist and a folder; the notice counts tracks that were already there.
- [ ] Save as playlist from the queue; with server and device tracks in the queue, only one library's tracks are saved and the notice says how many were left out.
- [X] Reorder by dragging, and with the arrow keys on the handle; the order survives reopening the app.
- [X] Remove a track; rename; delete (asks first).
- [X] A server playlist made on one device shows up on a second device signed in as the same user.
- [ ] Delete a file on the server and rescan: its entry shows "Unavailable track", Play skips it, and Remove works. Put the file back and rescan: the entry plays again.
- [X] Download a playlist; tracks already downloaded with an album aren't downloaded again (storage use doesn't grow for them).
- [X] Add tracks to a downloaded playlist: they start downloading, with a notice.
- [X] Offline: server playlists still show, read-only; tracks that aren't downloaded are dimmed and skipped; editing says "Needs the server".
- [X] This device: device playlists work without a server, and stay after disconnecting.

## Widget and background playback

Needs the native work in
`docs/superpowers/specs/2026-12-11-widgets-and-background-design.md`.

Android widget:

- [X] Add the Tonearm widget from the launcher; the picker shows the 4 × 1 preview.
- [X] Resize it through 2 × 1, 4 × 1, 2 × 2 and 4 × 2: each size switches to its layout right after the resize (2 × 2 shows the cover with the title band, 4 × 2 a square cover) and nothing is cut off. On MIUI too.
- [X] Play, pause, previous and next work from the widget with the app in the background and the screen recently unlocked (Android 12+ and an older version).
- [X] Track changes update the title, artist and cover within a second; the 4 × 2 widget shows the Signal Path status in words with its colour.
- [X] Switch the system between light and dark mode: the widget follows, glass included, without the app sending an update (Android 12+).
- [X] The glass looks like the app: a faint glow and rim in the album's colours that change with the track, a light edge and soft shadow around the cover, and the 2 × 2 band frosted over the cover. Text stays readable with a white cover and with a black one.
- [X] The trace matches the app's mini player for the same track (Source to Output, colours and grey gaps); TalkBack reads "Signal path:" and the status in words.
- [X] A track without artwork, and the empty widget, show the same generated cover as the app.
- [X] Play/pause from the widget responds as quickly as before, and the app doesn't stutter on track changes while the widget redraws.
- [X] Swipe the app away, and restart the phone: every size shows "Nothing playing" and "Tonearm" with Play only, and Play opens the app.
- [X] Open the app with a paused queue, without pressing play: the widget shows that track with Play, before playback has ever started.

Desktop:

- [X] With "Keep playing when the window is closed" on, closing the window keeps the music playing; Show Tonearm brings the window back, Quit Tonearm stops everything.
- [X] With it off, closing the window quits.
- [X] Starting Tonearm a second time shows the running window instead of opening another.
- [X] Tray menu: the first line shows the current song; Play/Pause, Previous and Next work, also while casting to a receiver.
- [ ] Linux, GNOME without the AppIndicator extension: the desktop's media controls bring the window back.
- [X] Hyprland: "Mini player" in the tray menu and `tonearm --mini` open the mini player in the chosen corner; changing the corner in Settings moves it.
- [X] Hyprland with `layerrule = blur, tonearm-mini`: the panel is blurred glass; without the rule it is opaque and readable.
- [X] Hyprland with a Lua config whose `tonearm-mini` blur rule sits in a file loaded with `require`: the panel is blurred glass. Comment out the `require`, restart the app and check that the panel is opaque.
- [ ] KDE Plasma (Wayland) and Sway: the mini player opens in the corner too.
- [ ] GNOME: the mini player opens as a small window that can be dragged by its top.
- [X] Unpinned, the mini player closes when another window is clicked; with Keep open it stays. Escape and ✕ close it.
- [ ] Windows: left-clicking the tray icon opens the mini player above the tray (taskbar at the bottom and at the top); right-click shows the menu.
- [ ] Windows 11: the mini player has Mica behind its glass; Windows 10: Acrylic.
- [X] Mini player: the signal line opens the Signal Path in the main window; the output name opens the output picker there; Open Tonearm shows the main window.
- [X] The mini player follows the music within a second when the track changes in the main window, and the other way round.

## Visualizer

- [X] On PipeWire and ALSA `hw:` with a USB DAC, check that the spectrum, meters and scope follow audible transients. Pause and let the display settle, then seek across a loud-to-quiet transition and check for stale audio. A 1 kHz tone should peak in the 1 kHz band.
- [X] On Android, try system output and a USB DAC. Check smooth movement at 30 fps. Compare battery use over ten minutes of the same track with the visualizer open and closed, then background the app and check that only playback continues.
- [X] Play a clipping file and a clean master. Check the Clip indicator against each and compare true peak to sample peak on an inter-sample test tone.
- [X] Open the visualizer during bit-perfect playback and confirm that Signal Path still reads Bit-perfect.
- [X] Start casting with the visualizer open. Check for “Not available while casting” and a still glow. Switch back to this device and confirm live frames resume.
- [X] Try Off, Subtle and Lively glow in both themes on desktop and phone. With reduced motion enabled, check for a still glow and four visualizer updates per second.
- [X] On the phone, with Subtle and Lively glow, the light behind the cover spreads past the cover's sides into the background, like on desktop. Play for a few minutes, swipe between tracks and open the visualizer: no grey or blank blocks appear anywhere in the app.
- [X] Desktop with Subtle and Lively glow: the cover lights the mini player and moves with the music. Turning off **Also in the mini player** leaves it without the glow. With the mini player hidden for a minute, CPU use matches the glow being off.

## EQ, crossfeed and crossfade

- [ ] Play a track through an exclusive USB DAC. Choose Bass boost and listen for the bass change. Signal Path should show Modified, the preset name and dither to the DAC's active integer depth. Choose None and confirm that Bit-perfect returns.
- [ ] Drag a graphic slider and a parametric dot during playback. Listen for a prompt change without a click. Switch outputs and reopen the editor to check each output's saved settings.
- [ ] Import a headphone AutoEQ file containing an unsupported filter and check the skipped-filter notice. Export the preset to Downloads on desktop and through the Android share sheet. Import the export and compare the bands and preamp.
- [ ] On headphones, try Light, Medium and Strong with a hard-panned recording. The opposite channel should become progressively louder. Play a mono file and check that crossfeed disappears from Signal Path.
- [ ] On Android, listen with system output and direct USB. Reconnect the DAC and check its saved sound settings. Compare ten minutes of battery use on the same track with processing on and off.
- [ ] Set a six-second crossfade and play a shuffled queue containing different albums. Check the overlap, the new track position and the Crossfade stage. Try a same-album pair, a short track, a format change and Repeat one. Each should play through without a fade. During a fade, try Next, seek and Stop.
- [ ] Play a loud file with a boosted EQ and Auto headroom off. Check for Clipped in Signal Path. Lower the preamp and check again.
- [ ] During DSD or DoP playback, confirm that the Sound card shows “Not applied to DSD” and Signal Path shows no sound processing. Cast a track and confirm that the Sound card shows “Not applied while casting”.

## Favourites, history and mixes

- [X] Favourite a server track, album and artist on the phone. Reopen Favourites on desktop with the same account and check all three. Switch to another account, then This device, and check that each has its own list.
- [X] Play downloaded server tracks in airplane mode past half their length or four minutes. Restart the app and reconnect. Check that History shows each play once at its original start time.
- [X] Load a queue on a server receiver and close the app. Control playback from another account. Only the account that loaded the queue should see the plays.
- [ ] Enable Pause history on one phone and load a new shared queue. Resume history on the phone and confirm that the receiver still records nothing until the queue is replaced. A second device on the same account should still record its own plays.
- [ ] Cast directly from the app. Check that device tracks appear only in device history and server tracks only in the signed-in account. Confirm that pauses and seeks add no listening time.
- [ ] Skip a track longer than 30 seconds three times within its first 30 seconds, with no counted play in the last 90 days. Check that it leaves the ready-made mixes. Play it past the counting threshold to make it eligible again.
- [ ] Save a smart playlist with a favourite rule. Change a heart, reopen the mix and compare the tracks and duration with the editor preview. Check that removing an individual play and clearing history update Stats and mixes without removing favourites.

## Smart fades

See the [settings and playback rules](../smart-fades.md). Choose long, rhythmically
steady tracks from different albums with the same sample rate, depth and channel count.
Use an obvious beat in the first track's outro and the second track's intro.

- [ ] On desktop, phone and TV, compare Off, Fixed and Smart at six seconds. Reopen
      settings and check that presets, gain and the chosen length survive. Listen for
      aligned attacks without a pitch change or a cut to the start of the second song.
- [ ] Check Signal Path during the overlap. Try speech or a quiet outro for a fixed
      fallback. Same-album tracks, Repeat One, DSD, a track under 12 seconds and a
      format change should keep their usual transitions. Turn off other processing
      and verify bit-perfect output outside the fade on a compatible DAC.
- [ ] Play a long track and a CUE cut, then re-scan a changed file. Check both ends
      of the new analysis and confirm previous waveform and album loudness data
      remain readable during the upgrade.
- [ ] On a phone, repeat a downloaded and a device-only queue offline with the
      screen locked. Check first-play battery use and replay after caching. Try
      pause, seek, skip, stop, queue edits and a sleep timer near the overlap.
- [ ] Use a shared Sonos room, an audio-only Google TV Streamer and an audio-only
      UPnP receiver. Join from a second controller. Check incoming title, art, lyrics,
      elapsed time, logical skips and history at the transition. Seek within both
      tracks. Change one receiver's setting and verify others keep theirs.
- [ ] Enable video on Chromecast and UPnP. Check that the picture, glow and normal
      track changes remain active with the receiver's smart setting saved.
- [ ] Test direct casts of server, downloaded and device tracks. Try a renderer
      forced to a compressed format and confirm that it still plays individually.
- [ ] Group a timed browser and a Tonearm Sendspin player. Listen through a join,
      then pause, seek, edit the queue and change the group's length. Check that a
      basic browser switches the group to individual playback. Separate and rejoin.
- [ ] Give a synchronized room follower a different fade length from its leader.
      Check for early advances or rewinds, then leave the room and confirm the
      player's own setting still works. Check reactive lights on measured beats
      and through the unmeasured middle of a long track.

## Endless mixes and radio playlists

See the [radio guide](../radio.md) for the controls on each platform.

- [ ] On desktop, phone and TV, start from a track, artist, album, nested folder and playlist. Check the first track comes from the source. Save a station and start it again. With a large library the later selections should vary.
- [ ] Add songs to the source playlist and rescan a source folder. Reopen the stations. Remove and restore a CUE file, checking that the right segment returns. Check that removing playlist access makes the station unavailable.
- [ ] Compare Familiar and Discovery with a mix of favourites, unheard songs and repeated skips. Sign in elsewhere with the same account and check the saved stations. Change accounts and confirm the list is private.
- [ ] Continue an existing queue, reorder and insert songs near the end. Verify generated tracks follow the manual additions. Try Repeat, Stop radio, Clear upcoming and Stop during a refill. A sleep timer must still stop at the chosen boundary. Check that playback stays stopped after a delayed response.
- [ ] With the Android screen off, cross two batches. Reopen the app and confirm the playing track, queue and station state. Test device music without a server and completed server downloads in offline mode. Try a one-song library and a two-song library.
- [ ] Test a direct receiver with device files. Start a server station on a shared Chromecast and UPnP receiver, close the controller and join from a second device. Verify refills, history ownership and Stop radio. Check that a Connect player on the same account can host a station, while a shared guest cannot start one.
- [ ] Let a long session pass 120 played entries. Check the playing title and position when the oldest entries are trimmed, Previous, and any remaining manually queued tracks.

## Sleep timer, Quick Settings tile and lock screen

- [ ] Start a bit-perfect PCM track on Android, set **15 min** and turn off the screen. Check for a ten-second fade and pause. During the fade, Signal Path should show “Modified” and “Sleep fade”. Resume and check that full volume and Bit-perfect return.
- [ ] Replace a timer, cancel it and try pausing by hand. Only the current timer should fire. Seek during a fade and check that playback continues at full volume. Native DSD and DoP should pause immediately at expiry.
- [ ] Turn crossfade on. Try **End of track** and **End of album** with two tracks from one album followed by a different album. Check that the selected boundary has no overlap, the next track waits at zero and the timer clears. Repeat with Repeat one and at the end of the queue.
- [ ] Try all three timer modes with the screen off on both a shared receiver and a direct receiver. A minute timer pauses in place. A track or album timer pauses the next track and rewinds it to zero. Check the notice when the receiver stays unreachable through the retry.
- [ ] Switch between this device and a receiver with a timer running. Check that the timer follows the selected output and that the local track and controls return when leaving the receiver.
- [ ] On Android 13 or later, choose **Settings → Playback → Add to Quick Settings**. Cancel once, then add the tile. Check that the row disappears after adding it and returns when you remove the tile and reopen Settings.
- [ ] With Tonearm in the background, tap the tile to pause and resume. Check the icon and track subtitle, long-press to open Tonearm and tap with nothing loaded to open the app.
- [ ] Check the notification and lock screen for the Signal Path verdict and output format. Note which surfaces show the line on this Android version. Try the heart for device and server tracks, including a failed offline write. Check that the app follows each change. Toggle shuffle and confirm that it disappears while casting.

## Tonearm Connect

- [X] Sign in on desktop and Android. Confirm neither device is advertised until enabled. Enable the desktop, name it and play a server album through a USB DAC. On the phone, open Output → Tonearm Connect, select the desktop and choose Connect. Compare queue, output, playback position and Signal Path.
- [X] Seek, reorder and remove tracks from either app. Change the desktop output, EQ preset, bypass and crossfeed from the phone. Check the actual DAC and the desktop settings. Close the controller and reopen it. The desktop should keep playing.
- [ ] Move a shuffled queue with repeat enabled to the phone and back, including a CUE track and duplicate entries. Check the same order, current entry and position. Try an unavailable output or missing file and check that the source keeps playing.
- [ ] Enable the phone as an idle player. Load its first song from desktop. Verify the widget, Bluetooth media keys and lock screen. Lock the phone, let playback advance and recreate the app view. Check the queue, shuffle and repeat.
- [X] Try a second account before and after enabling sharing. Check live control and revocation. Saved positions and alarms must stay private. Queue a device file and confirm the player disappears from Connect.
- [X] Listen for a few seconds, pause, then quit the source. Resume on the other device before the play counts in History. Exercise Pause history, Forget and a server restart. Verify a single History entry after a full play.
- [ ] Schedule a song and a queue on named outputs. Close the controller and check the time and output. Cancel one, disconnect the output for another and try an offline player. Confirm a missed start stays silent. Check the next occurrence of a repeating alarm.
- [ ] With repeat off, try Stop, Play the queue again and Shuffle server library. Check that manual Stop and sleep timers for minutes, track and album prevent an automatic restart.
- [X] With the same account on two devices and the phone idle, start music on the desktop. Within about 15 seconds the phone shows "Playing on <name>" with Control; choosing it connects. The notice doesn't return while that music keeps playing, comes back after pausing and playing again, and never appears while the phone plays or controls a player.

## Sendspin and browser players

Use the [pairing guide](../sendspin.md) and a server library track with clear
transients. Start at a low volume on each output.

- [ ] From a signed-in controller pair a fresh browser profile at `/kiosk`.
      Verify code expiry, replacement, single use and isolation from other
      accounts. Confirm the player cannot browse the library or open admin
      without signing in.
- [ ] Choose Start audio, connect from the app and check Listening Room,
      Cover, Lyrics, Visualizer, Audio only, fullscreen, reduced motion and
      wake lock. Reload and verify the chosen view and saved pairing.
      Check basic playback separately, including pause and seek.
- [ ] Join a second browser during a track. Move a member, rename, separate
      and rejoin it. Change group and member levels, test both mutes and
      confirm that a solo group label survives a custom rename.
- [ ] Enable receiver mode on desktop and Android. Check metadata, media
      keys, headphone and speaker outputs, screen-off playback and switching
      outputs. Confirm local playback and sign-out release the receiver.
- [ ] With two real outputs, compare sharp transients at startup, after
      seek and track changes and after 30 minutes. Record the measured
      offset, drift and any dropouts. Check that adding 100 ms delay to the
      earlier speaker moves it later. Repeat with a higher-latency output.
- [ ] Interrupt Wi-Fi for ten seconds. Check that the player rejoins the
      current group without replaying old audio. Restart the server and
      verify saved membership, member levels and delays. Forget a player
      during playback and check that its previous credentials stop working.
- [ ] On TrueNAS verify discovery and approval on the LAN, then reconnect a
      previously approved player. Test the kiosk over HTTPS with WebSocket
      upgrades enabled. Check a device that lacks wake lock support.

## Shared listening

See the [shared listening screens and API](../shared-listening-ui.md).

- [ ] Upgrade a populated server. Check existing private and downloaded playlists, then share one with a second account as a viewer. Try playing, downloading, adding, removing and reordering from both accounts. Verify an unrelated account cannot find the playlist. Device playlists should have no sharing controls.
- [ ] Promote the viewer to editor. Edit the same order concurrently on phone and desktop and check the conflict reload. Verify edits update downloads after reconnect. Try self-removal, owner revocation and owner deletion. Check that shared playlists disappear from the list on refresh.
- [ ] Open the same room from two signed-in host devices. Join using the link and QR code from signed-out phone browsers. Test a server behind a proxy. Check the browser clears the fragment and sends only the guest bearer on guest calls. Verify no admin, stream, path or transport access.
- [ ] Nominate two songs, vote twice, undo, tie and change the lead. Close the controller and check automatic start, the locked winner and the order of the remaining queue. Check host Next, Pause, Stop, Repeat one, dismissing a request and removing a requested file during a rescan.
- [ ] Remove a guest, rotate the link and disable guests. Check old sessions and old links after rotation. End the room or sign out of the creating login. Check the leader continues, room-controlled followers stop and a locally replaced follower queue is left alone. Confirm a server restart clears rooms.
- [ ] Use desktop and Android as Connect leader and follower in both directions. Compare an audible click track at join, after a seek, on pause and resume, across a gapless transition and after 30 minutes. Record measured offset and drift separately from the reported values. Repeat with the screen locked, a USB DAC and Bluetooth. Check only one History entry and resume position.
- [ ] Repeat separately with a Google TV Streamer, Xbox UPnP and Sonos, including a grouped speaker. Try them as leader and follower. Measure audible skew, adjust positive and negative delays and try Resync. Interrupt one output or change its group. Check the other outputs keep playing and verify recovery or a clear reconnect message.

## Track details and immersive playback

- [X] Upgrade a populated server and play a track during the first analysis pass. Check that the normal seek bar works until peaks arrive. Compare Info and Now playing → Details. Try a CUE album, silence, a damaged file and a hi-res FLAC. Replace a file, rescan, and check that its waveform updates.
- [X] Seek by mouse, touch and keyboard. Compare the playhead with elapsed time. Check that local files and offline downloads still seek without a network connection.
- [X] Open the listening room from Now playing in wide and narrow desktop windows. Switch between the cover and visualizer, press Escape and check that the previous window size returns.
- [X] On an Android phone and tablet, check that the expand button appears only in landscape, including when starting the app in landscape. Open the listening room, switch to the visualizer and rotate to portrait. Check that Now playing and the system bars return, music continues, and rotating back restores the button without reopening the room. Check that local lyrics and visualizer still work and rotation leaves a TV's Listening Room running.
- [X] Open the desktop visualizer twice. Check for one resizable window and try fullscreen. Run the spectrogram alongside the main window and mini player glow. Minimize and close each in turn. Verify that casting stops local visualization and local playback restores it.
- [ ] Reassign a shortcut, test a duplicate, clear one, restart and reset. Verify that typing in search, choosing menu items and moving sliders still work normally.
- [X] Try bright, dark and missing covers with artwork matching on. Check contrast on glass, in the mini player and on Android system bars. Disable matching and confirm the fallback remains selected.
- [X] Open Annual recap with two accounts. Check year changes, month selection and totals around January 1 UTC. Pause history, skip a track, remove a play and clear history. Reopen the recap after each change and check that only recorded plays remain.

## Online metadata

Use the [online metadata settings](../../README.md#online-metadata) with a
small library containing tagged and untagged albums.

- [X] With all sources off, scan and play a track with no art or lyrics.
      Confirm no external requests. Enable MusicBrainz and Cover Art Archive
      and verify existing albums start processing without another scan.
- [ ] Compare an album with a tagged release ID, an unambiguous untagged
      album and two similar editions. Check local year and genre win, missing
      fields appear, and the ambiguous choice awaits review. Preview, select,
      correct by release URL, then restore local-only details.
- [X] Check an exact front cover and a release-group fallback on desktop,
      phone, TV and a receiver. Check thumbnails and the album colours.
      Add a local cover, rescan, and check the local one wins after restart.
- [X] Enable LRCLIB. Check timed scrolling, a plain text result and an
      instrumental. Put a matching sidecar next to a previously cached song,
      open it again, and confirm the local text wins. Test a new download
      offline and a Listening Room cast.
- [X] Block internet access. Check scanning and playback continue, cached
      results remain, and the server retries temporary failures after reconnecting.
      Verify the music files and original tags are unchanged.
- [ ] Check a regular listener can see results but cannot change sources or
      pick editions. Confirm changes survive a server restart and an unchanged
      full rescan.
- [X] With AcoustID off, scan an existing library for changes and rescan
      device music. Compare Track details against a Picard-tagged FLAC,
      MP3 and M4A. Check IDs, label, ISRC, catalogue number, credits and
      partial ReplayGain. Verify that raw fingerprints stay private.
- [X] [Enable AcoustID](../../README.md#acoustid-recording-identification)
      on the full or NVIDIA server. Check a tagged ID, a saved fingerprint
      and an untagged CUE album. Verify automatic lookup skips complete
      tracks and known recording IDs. Request one manually in a folder.
- [X] Approve a recording, search for its title and reopen Track details.
      Undo it and check the file tags. Disable AcoustID mid-queue and
      verify requests stop. Forget the keys and restart the server.

## Server music providers

- [X] Start with all providers off. Enable TuneIn in Providers, search for a
      local station and play it. Check AAC and MP3, including a station with
      redirects. Stop and close the panel and check that traffic stops.
- [X] Save a public TuneIn username. Check Presets and verify a second user
      cannot see the first user's profile. Disable TuneIn and try a new stream.
- [ ] On TrueNAS, set TIDAL credentials and a catalogue country on the running
      container. Check search before linking and verify that playback stays unavailable.
- [ ] Start TIDAL login and reopen Providers in another tab under the same
      account. Verify the same code and one-click link. Cancel and check the
      saved quality. Start again, close both tabs and approve on a phone.
      Confirm the account linked without an open admin page. Repeat with
      a server restart before approval and check another user sees no code.
- [ ] With an approved TIDAL device client, try an expired code and then approve
      a fresh code. Check saved tracks, albums, artists, playlists and pagination.
      Restart the container and verify that the account survives and refreshes.
- [ ] Try High, Lossless and Max. Verify actual stream headers, direct file seeks,
      sequential DASH playback and a clear error for a protected or unavailable track.
- [ ] Unlink TIDAL. Verify a new private collection request and playback both fail.
      Check that no client secret, device code, bearer token or signed CDN URL
      appears in normal server logs or the browser's provider responses.

### YouTube Music

- [X] Upgrade a TrueNAS installation with a persistent config dataset. Confirm
      YouTube Music starts disabled. Follow [account setup](../providers.md#youtube-music-experimental).
      Verify the file disappears after a successful import and a failed
      replacement leaves the existing link intact.
- [X] Select High and use Test playback on a Premium account. Compare the
      reported bitrate with Normal. Keep cookies and upstream URLs private.
- [X] Search and browse private playlists, liked songs, albums and artists.
      Play a full track, seek and stop. Restart the server and play another
      track. Check that a second user cannot access the linked library.
- [ ] Try a rejected session, relink, disable the provider and unlink while
      disabled. Verify that playback and private queries then fail.

## Desktop and Android providers

After connecting the [app UI](../providers-app-ui.md), check both builds.

- [X] On a server with no scanned albums, open a provider collection. Search
      files only, then include online results. Check that failing one provider
      leaves file results and the other provider usable.
- [X] Open a YouTube Music album, artist, liked songs and a multi-page playlist.
      Verify cover art on rows, Now Playing and the Android lock screen.
      Check a song with timed lyrics, one with plain text and one without lyrics.
- [X] Play a complete Premium track at High, check the reported AAC bitrate,
      seek both ways, pause and skip in a mixed queue. Repeat with the screen
      locked. Verify a TuneIn station opens live with no seek bar.
- [ ] Heart a song and a station. Confirm the same account on another device
      can play them from Favourites and History after a server restart.
      Check another account cannot retrieve their tracks, covers or lyrics.
- [X] Try shared and app-managed playback on a Google TV Streamer and
      SYMFONISK. Seek the song, change volume, skip and stop. Check cover
      and lyrics on a TV in shared Listening Room mode. Try live radio.
      Confirm receiver URLs are temporary and contain no upstream credentials.
- [ ] Disable or unlink a source during testing. Confirm a fresh play fails
      clearly and no provider item can be downloaded. Relink and retry.
- [X] On a phone in portrait and landscape and on desktop, switch the library
      between Server, This device and Streaming. Check the Streaming option only
      shows while a service is on, the picker fits on a narrow phone, and the
      Server search offers "Search streaming services". Press Back on Android
      from a provider album and from a search.
- [X] Play a station and check Live in the player bar, mini player, Now playing
      and Listening Room, that Stop ends it, and that lyrics stay hidden.
- [X] Change YouTube Music quality and the TuneIn username in Settings, then
      unlink and remove them. Check the change shows on a second device.
- [X] Take the server offline and sign out: the Streaming option disappears
      from the library picker, and comes back once the server is reachable.
- [X] Resize the desktop window on Linux and Windows from full width down to
      the phone layout and back. Between 721 and 1100 px the sidebar is an icon
      rail with tooltips, and also below 560 px tall; check the account footer
      when online, offline and signed out, and that nothing scrolls sideways.
      Repeat on an Android tablet in portrait.
- [X] Tile the desktop window to a quarter of the screen (for example in
      Hyprland or Windows Snap) and open Now playing: the cover shrinks so the
      title stays visible, and the player bar stays on screen.

## Expanded providers

Use the [Phase 12 UI handoff](../phase-12-providers.md) for the routes and
native calls. These checks cover the screens and physical devices.

- [X] Upgrade a server with existing TuneIn and YouTube Music favourites.
      Verify those still play and the five new sources start off. Enable them
      individually. Check another user can browse without provider credentials
      and sees only their own favourites and history.
- [X] On desktop and phone, play SUNSHINE LIVE as 192 kbps MP3 and 64 kbps
      AAC. Check the actual codec and bitrate, current title changes, and
      station identity in Favourites. Stop, change stations and reconnect.
      Repeat on TuneIn with an M3U or PLS station and a station without titles.
- [X] Browse all nine ORF regions and play FM4. Open an ARD broadcaster and
      play a station. Confirm the regional notice mentions server location.
      Try radio on a shared Sonos and a direct receiver. Check Stop, no seek,
      no lyric requests and no stale title after switching away.
- [ ] In ORF Sound → Catch-up, open yesterday on FM4 or Ö3, pick a
      multi-part show and play it. Check artwork, airtime, part order,
      pause and seek. Reopen a favourite and check an expired broadcast
      fails cleanly. Open Podcasts → Ö1 → Ö1 Journale and play an episode.
      Switch back to live radio and check live titles.
- [X] In ARD Sounds → Programmes, browse a channel and a show. Load older
      episodes, play one, seek, and find the same episode in Streaming
      search. Check its heart and history. Try both broadcasters in admin,
      on a phone, desktop, Android TV and Android Auto. Cast a recording to
      a shared and a direct receiver, and check duration and seeking.
- [X] Search Internet Archive and page through concerts. Open a recording
      with both encodings and usage terms. Choose each format, seek near
      the end, and check the artwork and source link. Cast a recording to
      Chromecast and UPnP. Check unavailable items leave the rest usable.
- [ ] Without a server or music folders, play each built-in sound. Save a
      custom mix, edit it and restart. Confirm the queued sound stays the
      same after deleting the preset. On Android check screen-off playback,
      lock screen controls, battery use and the sleep timer. Try a direct
      WAV-capable speaker on the LAN without an Internet connection.
- [ ] Cast a custom server mix to a speaker with video disabled and without
      FFmpeg. On the Google TV Streamer and Xbox test Listening Room and
      Visualizer with glow, long seeks, pause and a second controller. Check
      that stopping releases the encoder and no full mix file accumulates.
- [ ] In Android Auto or the DHU browse enabled providers, open a broadcaster
      and an Archive concert, then play and stop a station and an ambient mix.

## Ambient mixer

Use the [mixer handoff](../ambient-v2.md) on desktop and Android.

- [X] Open a preset saved before the mixer update and restore a queued mix
      after restarting offline. Choose a starter for each layer while another
      layer plays. Check that the other levels, blended artwork, quality and
      length stay intact. Change the seed, save, reopen and seek.
- [X] Compare short and long wave intervals, breaking foam and undertow.
      Listen for light and heavy rain on different surfaces, scattered drips
      and optional thunder. Compare gust intervals and slow swells. Check
      mono noise, cutoffs, modulation and the three noise colours.
- [X] Preview a local mix while playing. Drag several sliders quickly, revert,
      seek and change output. Listen for clicks or gaps and check that the
      timer and elapsed time continue. Change tracks during a drag and
      confirm the next item stays unchanged.
- [X] On a phone, check the power warning before Play at 96, 192 and 384 kHz.
      Compare Auto on Bluetooth and USB with explicit rates in Signal Path.
      Test a six-layer mix with the screen off. Check CPU use, battery drain
      and dropouts. Seek near the end of a six-hour 384 kHz mix.
- [X] On a capable UPnP receiver play a short 96 kHz / 24-bit mix directly
      and from the server. Compare reported output and audible playback
      with Chromecast and Sonos. Check that a six-hour mix retains its full
      length when quality steps down. On Connect verify the server recipe,
      artwork and edits after replay, including when a second client joins.

## Expanded ambient sounds

Use the [34-sound mixer plan](../ambient-mixer-ui-plan.md). The following
checks need the new picker or direct calls to the native commands.

- [ ] While signed out, audition all 28 additions and each sound's three
      presets. Check variety over several minutes. Listen especially for
      clipping, repeated patterns, abrupt transitions, overly sharp crackles
      and whether the synthetic birds, crickets and crowd are convincing.
- [X] Start a fresh Mixer and add Fireplace. Compare with Fireplace on
      Sounds. Both should play only the fire. Explicitly add White noise,
      save and reopen to confirm that the selected noise is preserved.
- [X] In Fireplace, turn down Fire intensity, Embers and Pop frequency.
      Compare the short runs of cracks and pauses in oak, pine and birch.
      Check Wooden cabin with only the hearth enabled as well.
- [X] In Forest, turn down leaves and insects to hear the gaps between
      bird calls. In Coffee shop, isolate dishes and then the espresso
      machine. In Airplane cabin, isolate the engines, add ventilation,
      then turbulence. Check the quiet passages on headphones and speakers.
- [X] Check River with the source controls at maximum at a comfortable
      output volume. Listen for distortion. Compare surf, rain and wind
      on speakers with a subwoofer and check for excessive low rumble.
- [X] Compare River → Gentle stream with Rocky rapids and Wide river.
      Listen for individual ripples at low flow. Check Waterfall up close
      for a steady level and compare with Across the valley.
- [X] In Summer night, turn down the animals and vary Warm summer breeze
      from 0 to 100%. Save and reopen. In Pond, isolate Frogs and listen
      for two distinct callers with pauses between calls. In Forest, solo
      Rustling leaves and listen for flutter moving across the canopy with
      brief contacts. Check for repetitive footsteps or paper tearing. Add
      birdsong, then compare the wildlife in Mountain.
- [X] Compare Forest and Deep woods at a fixed listening volume. Mute and
      restore Rustling leaves during a bird call. Check that birds and insects
      stay audible through strong gusts, then sweep Tree density from 0% to
      100% and listen for a change in overlap without a jump in volume.
- [X] Check Thunderstorm → Overhead for a deep impact followed by rolling
      thunder in stereo and mono. In Dry thunder, set the interval to 90 s.
      Listen for reflections spreading out after the central strike. Compare
      Rolling thunder at 0% and 100%. At maximum, listen for a clean roll
      still audible 12–16 seconds after the strike, fading into silence.
- [X] In Underwater, solo Current and listen for a smooth wash without a
      regular buzz. Add bubbles and distant waves. Compare Diving with Deep
      ocean for less treble at depth. In Cave, mute the stream and set a
      long drip interval. Compare Limestone with Vast chamber and seek into
      the longer reverb tail to check it against uninterrupted playback.
- [X] In Cave, mute Dripping water and leave Underground stream on. Move
      Resonance from 0% through 72% to 100%. Check the stream gets more
      spacious without a large level jump. Mute both sources for silence.
- [X] In Coffee shop, compare Opening time and Lunch rush. Solo Distant
      conversation. Listen for a muffled murmur with natural pauses and
      check for any prominent robotic vowels. Bring back dishes and the
      espresso machine. The cups and pump should sound closer and clearer.
- [X] Let Coffee shop run for several minutes. Listen for abrupt dips when
      tables overlap or the espresso pump starts. Sweep Crowd density
      during playback and mix in gentle rain. Check for dropouts and
      sudden changes to the rain, especially on high-rate USB outputs.
- [X] In Train carriage, listen for rail joints through the softer track
      sound. In Airplane cabin, toggle Air conditioning while the engine
      runs. In Electric fan, change speed and blade count with Motor hum off.
- [X] In Car interior → Wet streets, mute Rain on windshield and check
      the tyres still spray. Switch to dry asphalt, then bring back the
      rain. Check the muffled taps through the windshield for any pitched
      plops. Compare with Nature's brighter window rain.
- [X] In Library, solo Page turns. Listen for a corner lifting, paper
      sliding across the book and a soft landing without a bass thump.
      Solo Typing and listen for dry key presses with lighter releases.
      In Wooden cabin, solo Hearth and compare its crackles, embers and
      larger pops with Fireplace.
- [X] In Vinyl, solo Dust pops and check the mark repeats once per turn
      at 33⅓, 45 and 78 rpm. Restore Crackle and Surface noise. Check the
      ticks remain distinct when comparing Fresh pressing with Old single.
- [X] At a fixed volume on headphones and phone speakers, compare Spaceship
      presets. Listen for console notes on Bridge, moving machinery in
      Engine room and an uninterrupted, softer wash in Sleep pod.
- [ ] Play a fireplace-only recipe. Add forest and original wind. Change
      the wood, time of day and wind settings, then preview and revert.
      Test a level sum above 100. Mute one row, save, reopen after restart,
      restore the level, change the seed and verify the blended cover.
- [X] With headphones compare green, blue and violet noise at low volume.
      Test binaural beats with left and right channels separate and confirm
      the headphone hint disappears when muted.
- [X] In Deep space, switch Style at a fixed level. Listen for slow chord
      changes in Cinematic, low swells and distant signals in Dark, and
      both together in Hybrid. Check the bass stays present in mono.
      Compare Nebula, Dark matter and Slow orbit. Sweep Drift and seek
      during a swell. Reopen an older mix and check it selects Hybrid.
- [X] On Android check screen-off playback, live edits, battery use and
      temperature at Auto and 96 kHz. Compare Signal Path and actual output
      on USB, Bluetooth and a desktop DAC. Try a busy mix before 384 kHz.
- [ ] Verify a new sound through provider search, on Android Auto, through
      direct and shared WAV receivers, and in Listening Room video. Seek a
      long way into a seeded mix from a second device. Confirm replay after
      stopping and editing a saved preset.

## Soundscapes and surround

See the [soundscapes guide](../ambient-soundscapes.md) for the controls
and playback routes. Use a comfortable low volume for the channel test.

In an isolated PipeWire graph, Tonearm played a 48 kHz / 16-bit 5.1 WAV
into a six-channel virtual sink. After aligning the start, the monitor
recording matched every input sample on all six channels. Night train
used six channels there and rendered directly to two on the stereo sink.
A second run with a 7.1 speaker check matched all eight channels sample
for sample. Night train reached all eight channels. Replaying the same
7.1 file through virtual 5.1 and stereo sinks routed all eight test calls
to the expected speakers. Night train rendered directly for each sink.
An eight-port 5.1.2 virtual sink selected 5.1 and left height rendering
to the system. Physical speaker placement and headphone virtualization
still need listening tests.

- [ ] On a 7.1 PCM route, play a speaker identification file at low volume.
      Check side and back pairs separately, centre and LFE. Limit that
      output to 5.1 and check both left calls reach the left surround and
      both right calls reach the right surround. Repeat in stereo. Restore
      Auto during playback and check the position and Signal Path.
- [ ] Change the output, then return to it after restarting. Check that the
      channel limit, EQ and crossfeed remain independent for each device.
      Play stereo music under Auto and 7.1 and confirm it stays stereo.
- [X] Open Sounds → Soundscapes. Play a combination, search by layer, open
      it for editing, and save a copy. Play a single sound on a surround
      route and check rear ambience. Verify binaural beats stay stereo.

- [ ] Scan a 48 kHz, six-channel 5.1 PCM speaker identification file into
      a library. Check front left, centre, front right, surround right,
      surround left and LFE individually. The supplied test announces
      the bass check through the centre before three quiet LFE pulses.
      Check the receiving device's PCM format and any bass management.
- [X] On the Google TV Streamer over HDMI, open Tonearm directly. Under
      Ambient sound → Soundscapes, enable Auto surround and start Night train. Check
      the TV playback line, HDMI receiver, pause and seek. Reopen the app
      and check the preference. Try the same scene on a stereo route.
- [X] With an HDMI sink advertising stereo PCM and AC-3 5.1, use Auto and
      confirm **Modified · AC-3 5.1 · 48 kHz**. Check the active Tonearm
      track in `adb shell dumpsys media.audio_flinger` and the receiver's
      input display. Listen to the speaker identification file at low
      volume. Check each speaker and the LFE pulses individually.
- [ ] Let Hidden chamber play for ten minutes. Listen for interruptions
      and check underruns. Seek, pause, skip and stop. Check that the old
      scene is silent after a seek or change. Switch to Bluetooth, then
      return to HDMI. Try a native 5.1 PCM output and confirm it skips
      AC-3. Turn Auto surround off and select the scene again for stereo.
- [ ] On a laptop select the multichannel audio interface, verify the
      speaker labels, then switch to headphones and back during playback.
      With a virtualizer select its multichannel input. Compare its spatial
      output with direct stereo at matched listening levels.
- [ ] In the desktop and phone mixer, solo one layer. Move it around
      the listener, near and far, and across the rear boundary. Compare
      Dry, Studio, Hall and Cavern at zero and medium reverb. Change the
      cycle and evolution, then seek, preview, revert, save and reload.
      Check the cover, older presets, binaural isolation and power warning.
- [ ] Apply a scene over music. Sweep the background level to zero and
      back. Pause, skip, seek, change output, play DSD and an ambient
      track, then return to music. Check the Signal Path step and verify
      bit-perfect playback returns when the background is removed from
      an otherwise unprocessed path. Restart and confirm it stays off.
- [ ] Compare direct and server-managed UPnP with explicit 6- and
      8-channel WAV sinks and a stereo speaker. Check Chromecast, Sonos and video
      use stereo. Seek through long hosted WAV and CAF mixes and check
      continuous playback across range boundaries.

## Govee lighting

Follow the [setup guide](../lighting.md). Record the model, firmware, controller,
output and light delay for each run. Start with one light at low brightness.

- [X] Check the LAN Control switch and discovery for H6076, H6046, H6065,
      H6008 and H600C where available. Confirm that scanning alone leaves
      every light unchanged. Try manual entry and a light with LAN Control off.
- [X] Play locally on desktop, phone and Android TV. Use the remote to enter
      a name and IP on TV. Try a known cover, a track without art and an
      ambient soundscape. Switch outputs, lock the phone and hide the desktop
      window. Confirm that only assigned lights respond and Signal Path is
      unchanged.
- [X] On desktop and phone, test a direct receiver separately from local
      playback. Play a rhythmic track, compare delay at 0 and 500 ms, then
      seek, skip and pause. Tune smoothing. Confirm a live cast without PCM
      stays ambient.
- [X] On the server, check Chromecast, UPnP and a grouped Sonos room. Let a
      second client take over, then disconnect both controllers. Compare
      the timing against what each speaker plays. Check two simultaneous
      receivers with different tracks and assignments.
- [X] Start with the light off, then repeat with RGB and warm white at
      different brightness levels. Check restoration on pause, stop,
      queue end, sleep timer, disabling, removal and normal host shutdown.
      Test a lost lamp connection and UDP 4002 in use. Audio should continue.

## Playback continuity and diagnostics

- [ ] On Android, start with a 10,000-track queue, including some downloaded
      tracks. Skip, seek and lock the phone. Check that the webview no longer
      writes the queue to local storage every five seconds. Restart offline
      with a fully downloaded queue and check the track, position and paused
      state. Repeat after upgrading an install with a legacy webview save.
- [ ] On a disposable server, save a queue partway through the highest-ID
      track and download it individually. Play it offline on a phone. Remove
      the original, finish a scan, restart the server, then add a different
      recording under a different name and rescan. Reconnect. Check that the
      new song has a fresh ID, the old queue reports the missing track, the
      pin still plays the original and the delayed listen has the old title.
      In a browser revisit Tracks after 30 seconds and check the new row.
- [ ] Sign into two devices with the same display name. Pause one from Now
      streaming, then stop the other. Check independent control. Disconnect
      a playing device before it can receive a Stop, close admin for more
      than 45 seconds, then reconnect. The expired Stop must stay cleared.
- [ ] Replace a downloaded WAV with different audio of the same size, keeping
      the filename and timestamp. Run a full scan. Interrupt download sync
      and verify the prior copy still plays offline. Finish sync, restart
      offline and listen for the new version. Repeat with an automatic MP3
      download and confirm a second unchanged scan causes no repeat transfer.
- [ ] On desktop, phone and TV, save a shuffled queue with duplicate tracks,
      repeat and a nonzero position. Close while playing and reopen. Check
      the order, current occurrence, position and silence until Play. Reopen
      the Android UI during background playback and check it keeps playing.
- [ ] Open two named saves, including device music and completed downloads
      offline. Try a missing file and a different account. Neither should
      replace a working queue with a partial one or expose another user's saves.
- [ ] Undo and redo queue replacement, removal and reorder. Edit from a
      second Connect controller while the first menu is open. Check that the
      stale action cannot overwrite the new queue.
- [ ] Move a station with manual additions between same-account Connect
      players. Listen beyond the transferred queue. Check discovery, recent
      tracks and a single refill owner. Check guest, older player and room
      follower views for private station data.
- [ ] Drop the network during a stream with a matching completed download.
      Repeat with a CUE track and with explicit offline mode. Listen for
      position jumps and check for further network requests. Try again
      without a download and restore the connection during retries.
- [ ] Disconnect and reconnect a Chromecast and a UPnP receiver during
      direct and shared playback. Check the retained stream and position.
      Repeat after Pause, Stop and a takeover by another app. Tonearm must
      leave the new media alone.
- [ ] On Android, switch to Bluetooth and USB headphones during playback.
      Test disconnect and reconnect with the screen locked, first with the
      option off, then enabled for just one device. Check the 60-second
      window and both shared and exclusive USB. Listen for speaker leakage.
- [ ] Repeat with a different headset, missing permissions, a deliberate
      pause, stop, timer expiry, output change and active cast. None should
      trigger a local restart.
- [ ] Mark a glitch during a stalled stream. Match the trace ID in app and
      admin, inspect buffering and transfer speed, then check encoder speed
      on a video receiver and drift in a synchronized room. Compare the
      preview and exported report. Check for paths, names, credentials and
      URLs, then switch accounts and check the old app trace is gone.

## Library management and recovery

Use a disposable server, a **copy** of a multi-disc album and a private
backup dataset. Keep the music mount read-only in Tonearm. Follow the
[API and restore guide](../library-management.md).

- [ ] On a disposable copy of the TrueNAS catalogue, time the upgrade and
      compare track counts, folder order, exclusions and artist locations.
      Start audio and rescan a moved folder while switching between health
      filters. Check dismissed findings, time to first audio over Wi-Fi and
      any playback gaps. Compare with the [local timings](bugs-improvements.md#optimization-results).
- [ ] Run a baseline scan. Add a duplicate, a different encoding, a broken file,
      a track gap and a small cover. Check grouping and severity, dismiss one
      finding, restore it, then add an LRC and rescan only its folder.
- [ ] Set a description, cover and playback defaults. Exclude a subtree from
      discovery. Confirm it remains browsable and downloadable, while random
      tracks, mixes and radio avoid it. Check sibling folders with similar names.
- [ ] Save a playlist, favourite, play, track and folder stations, and phone
      downloads containing multiple CUE offsets. Unmount the music root and
      scan. Check the root warning and unchanged catalog, then remount.
- [ ] Move both discs on the NAS. Review old and new paths, restore a changed
      CUE sheet after testing rejection and approve the complete move. Check
      IDs, cuts, audio bytes, activity, stations and artwork. Repeat with
      ambiguous copies. Confirm independent files are never silently merged.
- [ ] Sync the phone and desktop, disconnect, restart offline and play the
      renamed folder and a separately saved track without downloading them again.
- [ ] Compare editions, change the preferred album, separate an untagged copy,
      rescan and undo the split. Confirm the original audio is unchanged.
- [ ] Run a scheduled snapshot to the intended share. Check permissions, a
      failed write, last success, retries and retention of unrelated files.
      Validate a copy and check that a damaged copy fails before replacement.
- [ ] Stop the test server. Restore into an empty configuration using the
      reviewed checksum. Reattach the same music mounts, sign in and verify
      personal data, artwork, settings, revoked sessions and credentials that
      need re-entry. Repeat over a test instance and check its rollback files.

## Listening scenes

Use a low listening level on the test output. Record the OS, model, route and
[scene setup](../listening-scenes.md) for each check.

- [ ] Save a scene on desktop, open it on a second installation and confirm it
      requires a local mapping. Verify another account sees none of its details.
      Edit offline on both devices and resolve the conflict in each direction.
- [ ] Connect two identically named devices. Only the mapped device may run
      the scene. Deny a USB permission, then grant it from Output. Verify that
      missing or ambiguous endpoints leave playback unchanged.
- [ ] Unplug a mapped output, disable its trigger and reconnect it. Confirm
      the scene stays off. Remap to a different device and verify that the
      connection trigger needs a new opt-in.
- [ ] Set a 40% ceiling and move the starting volume slider to its maximum.
      Confirm both values save as 40%. Use the TV remote to preview, run and
      restore the scene from Settings and Now Playing.
- [ ] Switch Bluetooth codecs with a headset connected. Confirm no extra run.
      Reconnect after a disconnect pause, then after a deliberate pause. Verify
      the Phase 18 opt-in and timeout. Test startup with the headset connected.
- [ ] Schedule a one-shot and a weekly scene in local time. Verify the app in
      the desktop tray and the phone with the screen locked. Check skips during
      local and receiver playback, then run manually during playback.
- [ ] Launch Android shortcuts and the Listening scenes widget from a cold
      start and a warm app. Edit, remap and delete scenes. Check stale pinned
      shortcuts and account changes cannot trigger the old action.
- [ ] Compare ambient source and overlay. Restore a paused queue, edit the
      queue manually and repeat. Check the Signal Path and DSD protection.
- [ ] Change the volume, mute, a sound setting, light brightness and timer
      while a scene is active. Restore, restart and verify manual edits survive.
      Check volume ceilings on desktop, the cast slider and Android volume keys.
- [ ] Test a shared receiver, Connect, Sendspin and an existing room. Pause
      and resume with guest requests queued. Check the leader, followers and
      admin defaults. Remove a receiver or end the room and preview again.

## Personal discovery and radio

- [ ] Upgrade a populated server. Play during backfill and check waveform,
      level and fade data remain available. Try a silent file, a CUE cut and
      a long recording with a late change of tempo. Check Info uses the
      whole-track measurements and labels uncertain evidence conservatively.
- [ ] Compare two accounts and a fresh device library. Verify favourites,
      recent skips, unheard tracks, 90-day rediscovery, folder exclusions and
      tag fallback. Confirm device analysis starts disabled. Enable it with
      loudness off, restart, pause the work and rescan a changed file.
- [ ] Preview a mix with two sources, tempo bounds and rising energy. Change
      the order and replace one track. Compare the transition markers with
      smart fades, a same-album pair and a format change. Save the exact
      playlist and a fresh-draw recipe. Move a folder and an album with CUE cuts.
- [ ] Publish a private station with a playlist, mix, cover and local weekly
      starts. Invite a second account and join mid-track on desktop and TV.
      Compare programme position with the server, including after an idle
      interval and a server restart. Check a programme cutoff and a zone change.
- [ ] Enable requests. Queue a track from the invited account, try a duplicate,
      turn requests off, and revoke access. Check that the other account
      cannot edit the schedule, see private sources or keep following it.
- [ ] Leave the phone locked beyond six track changes. Try a brief network
      interruption, a sleep timer, manual pause, seek and Rejoin live. Load a
      different queue while joining. Confirm an old station cannot reclaim it.
- [ ] On Android TV, use the remote to open a scheduled station in Discover.
      Confirm **Join live** gets focus. Pause, rejoin and leave. Change accounts
      and check the former account's station no longer appears in Now Playing.

## Albums and credits

Use the [Phase 22 setup and sample filenames](../album-materials.md#what-gets-indexed).
Keep online sources off for the first two checks.

- [X] Upgrade an existing server and device library. Rescan normally, then
      scan again unchanged. Confirm existing track IDs and playlists survive
      and tagged credits appear without an external request.
- [ ] Open a two-disc album with a back image, embedded disc art, numbered
      scans (2 and 10), UTF-8 liner notes and a PDF on desktop and Android.
      Check page order, repeated embedded art, removed files, unsupported
      documents and folders excluded from the library.
- [X] Enable online cover art. Try an album with no local scans, a partial
      archive, a different edition in the same release group and an outage.
      Verify provenance, local-first display, cached pages, usable empty states
      and no borrowing of pages between editions.
- [ ] Open the same reader from a playing album and Listening Room. Turn pages
      with touch, keyboard and TV remote. Change albums while loading, rotate
      the phone, press Back and confirm playback and focus are preserved.
- [ ] On a fresh launch, open a multi-page PDF, zoom, turn pages and reopen
      it. Close it once while the file is still loading. Check playback and
      focus after returning to the album on desktop, phone and TV.
- [ ] Follow a performer with multiple instruments and a producer with two
      roles to their other albums. Check a tagged MusicBrainz ID and two
      namesakes. Review, select, ignore and reset as admin. Confirm that an
      ordinary listener sees the shared profile and cannot see candidates or
      change decisions. Verify the original audio files remain unchanged.
- [X] Sync old downloads. Check that offline credits work with the extras
      switch off. Opt into one album, test Wi-Fi only, pause, a low budget and
      retry. Restart in offline mode and open the saved scans and PDF. Remove
      the extras while keeping the music, then remove the last saved song.
      Switch accounts and confirm cached material stays with its owner.

## Home Assistant and music cards

- [ ] On an Android phone and tablet, tap Scan beside Downloads in Library.
      Test camera permission, denial, cancel and retry, rotation, and an
      existing wallet card. From idle, choose a Connect player without pairing.
      Disconnect before confirmation and check that no other output starts.
- [ ] Open a card menu before its preview finishes. Check that Change card
      waits for the preview. Rename an existing card without replacing its
      music, then check that a missing selection can still be replaced.
- [ ] From server admin, search by owner for another account's private card.
      Reprint it, rename it, change what plays, share and make private again.
      Verify the owner and QR stay the same. Revoke and rescan the original.
- [ ] Change an external reader's output while a card is present. Remove it
      and scan again using the original key. Only the new room should start.
- [ ] Create album, playlist, station and scene cards. Preview each on a
      signed-in idle phone. Scan a QR and tap a sticker during local playback,
      on a paused Connect player, a group, a shared speaker and a direct cast.
      Check each replaces the current selection on the same output exactly
      once. Pause local playback and check the picker returns. Paste and open
      a link while playing and confirm both wait for approval. Change outputs
      mid-scan, try cold launch, switching accounts, no Play services,
      invalid links, revoked cards and a server outage.
- [ ] Check the private default, opt into sharing, then remove sharing.
      Change a selection while another phone has its preview open. Require
      a refresh. Delete the selection, repair the mapping and use the same
      printed code. Verify old Home Assistant card approvals stop working.
- [ ] Print wallet, square and postcard designs on A4, Letter and single
      sheets from desktop and Android. Measure at actual size, check marks,
      artwork, long labels, page breaks and duplicate copies. Scan after
      cutting. Try a missing cover, Save as PDF and cancelling print.
- [ ] Write and read an NFC sticker. Check disabled NFC, cancellation,
      timeout, a full or locked tag, an unrelated record and explicit
      replacement of a Tonearm sticker. Verify contents with a second phone.
- [ ] Pair two readers with different rooms. Hold a card across a reconnect
      and a server restart, remove and present again. Try the same card
      in both rooms. Disconnect a player, change a receiver group and
      revoke a reader. Check for duplicate starts and fallback playback.
- [ ] Pair Home Assistant to a browser player, a Connect app and a physical
      receiver. Check supported controls, hidden metadata, a synced scene,
      an approved card and a disabled permission. Reconnect and verify stable
      entities. Replace and revoke credentials and restore a server backup.
- [ ] Test Home Assistant installation from the standalone repository link
      and upgrading an existing installation without recreating automations.

## Personal library tools

- [X] Upgrade a populated server and device catalogue. Check the baseline
      versions, existing sharing settings and zero inbox backlog. Move a
      shared playlist to different folders on two accounts. Remove a folder
      and verify both still have the same music and permissions.
- [ ] Edit simultaneously on two devices. Preview a previous order, change
      it elsewhere and verify the stale restore is rejected. Compare editor
      and viewer permissions. Restore a missing track, then return its file
      and CUE sheet. Confirm the new revision, relinking and downloads.
- [ ] Round-trip M3U, M3U8 and XSPF on desktop and Android. Check cancellation,
      accented filenames, missing entries, duplicate filenames in separate
      roots, CUE offsets and a large list. Review ambiguous rows manually.
      Check exported text for absolute server paths and access tokens.
- [X] Create and merge tags on tracks, albums and shared playlists. Check
      smart rules, revoking playlist access and a second account. On a
      small phone with the keyboard open try long names, many tags, a
      quoted search and removing chips. Match a phrase in timed and plain
      lyrics, edit and remove a sidecar, rescan, and seek to a timed match.
- [ ] Bookmark and seek to a CUE cut and chapters in a long file. Compare
      streamed, downloaded and device playback. Turn on **Show A–B loop** in
      Settings → Playback, then loop with crossfade enabled.
      Try invalid markers, pause, clearing, seeking outside the range and
      changing tracks. Check the controls disappear on live and remote audio.
      Start a bookmark jump on a slow receiver and switch to another player
      already playing the same track. Its position should stay unchanged.
- [X] Publish and unpublish a track review and delete an album note. Check
      private text stays private across logins and device notes stay local.
- [ ] Add a folder of music while Tonearm runs. Check digest counts, opening
      older groups, read progress on a second device and filtering all, one
      or no sources. Rescan without duplicate alerts. Decline Android
      permission, enable later, and try Windows and Linux notifications.
      Turn them off and verify the inbox still works.

## Additional integrations

- [ ] Upgrade a populated server. Confirm no services are linked and no
      existing history is submitted. Check that the [integration
      settings](../integrations.md) are separate across two signed-in users.
- [X] Link ListenBrainz with sharing off. Try a new account without picks
      and one with recommendations that match MusicBrainz-tagged tracks.
      Turn sharing on. Check one counted server song, a skip, Pause history,
      a downloaded track, direct casting and a shared receiver with two
      controllers. Check the credited listener and duplicate counts.
- [X] Opt into device listens on a phone only. Play a local file offline,
      restart and reconnect. Repeat after changing accounts and revoking
      sharing on desktop. Check that revoked plays stay private. Test a
      lost connection, token rejection, retry and disconnect.
- [ ] Enable Podcasts. Subscribe to public RSS, Atom and a private feed with
      a rotating link. Check artwork, paging, durations, search, byte seeks,
      TV, Android Auto and a cast receiver. Rotate the URL, refresh with the
      network down and wait for an automatic refresh. Confirm account
      isolation and that URLs stay out of responses, logs and screenshots.
      Disable the provider, unsubscribe and verify access is revoked.
- [X] Connect Discogs in admin. Compare two editions, preview by number and
      match one. Verify the app shows the correct track order, labels,
      credits and linked attribution. Clear the match, reconnect and
      disconnect. Verify a non-admin cannot change the settings or matches.
- [X] On a fresh desktop install, verify Discord sharing starts off and can
      be enabled without entering an ID. Check a previously saved custom ID
      after upgrading and try **Advanced → Use default** with sharing off.
      Try desktop presence with Discord closed, then open it during playback.
      Check title, artist and timeline on Windows and Linux. Seek, pause,
      switch to a podcast, enable Pause history, revoke presence and quit.
      Verify the activity disappears. Test a rejected application ID.
- [ ] Restore a sanitized backup on a separate server. Reconnect credentials
      and subscriptions manually. Confirm no queued listens were sent or
      private links restored.

## Browser player

- [ ] Scroll past 3,000 tracks on a low-memory phone. Rotate, jump with the
      scrollbar and play a track in the middle. Check the next track and
      the menu actions. On desktop check Tab and Shift+Tab at both edges
      of the visible rows and the position announced by a screen reader.
- [X] Open `/player` and the admin dashboard in the same browser with two
      different accounts. Check deep-link refresh, sign-out in each direction,
      a stale second player tab, a password reset and an expired session.
      Verify the paired kiosk and shared guest links still work independently.
- [X] On desktop Chrome, Firefox and Safari, Android Chrome and iOS Safari,
      play an original file, a file needing conversion and a CUE album.
      Seek during and after buffering, skip rapidly, pause, lock the screen
      and resume. Test a blocked autoplay request and system-only volume.
- [X] Check automatic fallback and explicit quality with and without FFmpeg.
      Compare Signal Path and admin Now streaming, including FLAC and 320 kbps
      MP3. Verify that admin pause and stop reach the correct tab.
- [X] Browse nested folders, search, play an album, check artwork and lyrics.
      Try private, viewer and editor roles, unavailable entries and concurrent
      playlist reorders from two accounts.
- [ ] Select an authorized Connect player, a Sendspin group, Chromecast and
      UPnP. Check seek, available volume controls, queue changes from another
      controller and loss of permission. Switching outputs or signing out
      must leave existing remote playback alone.
- [ ] Open two tabs. Rename one and control it from desktop and Android.
      Move a paused and a playing queue, then try a fresh browser with
      autoplay blocked. Check that the source keeps playing on failure.
      Check phone volume buttons on a browser with adjustable volume.
      Verify that another account cannot see the tabs. Disable control,
      select a remote, close a tab, disconnect the network and sign out.
      Confirm the right target disappears and old commands cannot replay.
- [ ] Through the deployed HTTPS reverse proxy, test a large high-resolution
      album, a slow connection and an interrupted range request. Check the
      player cookie scope and verify that no credentials appear in media URLs.

## Phase 28 soundscapes and visuals

Use the [UI handoff](../phase-28.md) for the controls and test inputs.

- [ ] Play **A passing storm** locally, on a direct receiver and on a
      server receiver. Seek to 15, 24, 43 and 54 seconds. Listen for jumps
      or dropouts. Reopen a saved timeline, move a sound across the rear
      speakers, edit a room, preview and revert. Check an existing static
      preset and the old blended covers.
- [ ] Start with weather off. Check that opening the mixer makes no weather
      or location request. Search a town, try the optional current fix,
      deny or revoke while pending, go offline and disconnect. Check plain
      playback every time. Try Android with location disabled, an actual
      phone and a TV with no location provider.
- [ ] Switch from headphones to a shared room with room permission off.
      Confirm the base mix is used. Grant room permission explicitly and
      retry. Inspect a saved preset and the queued track for any place,
      latitude or longitude. Check for new requests during playback.
- [ ] On device and server, play an unmapped artist. Verify that excluded
      folders stay hidden. Check an admin correction, an ambiguous lookup,
      a rejected preview and a reset from a second account. Verify a
      non-admin cannot change the server pin or request online lookup.
- [ ] Under **Folders & scans → Artist origins**, try a tagged band, two
      namesakes and a performer with only a current base. Resize the window
      across the mobile breakpoint with a draft open. Confirm **Save place**
      writes exactly the displayed coordinates and source.
- [X] Start **Place artists automatically**, close admin and restart the
      server during a lookup. Confirm it resumes and a manual pin, removed
      pin and excluded artist stay untouched. Check the second account's map.
- [X] Enable **Place new artists after scans**, scan a new artist, then
      scan again unchanged. Confirm no repeat work. Disable MusicBrainz
      during a pass. Confirm that work stops and the preference turns off.
- [X] Open the universe on an empty, partially analysed and large library.
      Pick a neighbour, play it, refocus and return to the overview. Check
      the accessible list, phone sheet and TV D-pad navigation.
- [X] Compare the vinyl arm with pause, seek and repeat. Check missing
      artwork, reduced motion and low power. Confirm hidden views stop
      rendering and release subscriptions.
- [ ] Play the channel check over HDMI on Google TV and a multichannel
      interface. Compare each isolated speaker including LFE with the meter.
      Force a stereo downmix and verify that the previous style returns.
      Check a real 7.1 route separately. Leave untested routes open.
- [X] Compare Aurora off and on with a real desktop GPU. Measure frame
      times and power, lost WebGL context, reduced motion and hidden tabs.
      Compare phone and TV battery or power before wider rollout. Run
      simultaneous Listening Room streams to Chromecast and UPnP. Check
      encode time, dropped frames and receiver buffering at the same video
      settings, including hardware encoding.
