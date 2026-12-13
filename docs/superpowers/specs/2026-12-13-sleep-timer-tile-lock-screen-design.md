# Sleep timer, Quick Settings tile and lock-screen controls

Three small additions for listening without the app in front of you.

## Goals

- A sleep timer that stops playback after a number of minutes, at the end of the track or at the
  end of the album, on this device and on receivers.
- An Android Quick Settings tile for play and pause.
- The Signal Path verdict and two extra buttons (favourite, shuffle) in the Android media
  notification and lock-screen controls.

Out of scope: remembering a timer across app restarts, a custom number of minutes, Android Auto,
tiles or buttons on platforms other than Android.

## 1. Sleep timer

### Choices

| Choice | What happens |
| --- | --- |
| 15, 30, 45 or 60 minutes | When the time is up, playback fades out over 10 s and pauses. |
| End of track | Playback stops when the current track ends. |
| End of album | Playback stops when the last queued track of the current album ends. |
| Cancel timer | Shown only while a timer is set. |

Setting a new choice replaces the running one. A timer ends after it has stopped playback once.
It also ends when the queue ends; pausing or stopping by hand keeps it running.

### Interface

- A moon icon button labelled "Sleep timer" opens a menu with the choices above.
  - Phone Now playing: in the action row with Lyrics, Visualizer, Queue and Details.
  - Desktop Now playing: in the top bar, at the end.
- While a timer is set the button is pressed and shows what's left next to the icon: "23 min",
  "End of track" or "End of album". Minutes round up and update once a minute.
- The design system gets a `SleepTimer` component (button and menu) that takes the state and
  callbacks, shown in the gallery.

### Where the timer runs

The timer lives in the app's native code (`sleep.rs`), not in the web view, because Android slows
web view timers down when the screen is off.

- Commands: `sleep_get` → `{mode, endsAt}`, and `sleep_set({mode, minutes?})` with mode `off`,
  `minutes`, `track` or `album`. `endsAt` is a Unix time in milliseconds, or null.
- Event `sleep` with the same `{mode, endsAt}` whenever it changes, including when it fires.
- Minutes: a timer thread waits until `endsAt`. Then:
  - Playing on this device: sends the engine `Command::SleepFade`.
  - Playing on a receiver the app controls: pauses the receiver (no fade).
- End of track or album on this device: sends the engine `Command::StopAfter(..)`.
- End of track or album on a receiver: the native receiver loop watches for the receiver's next
  track. When the track (or the album) changes it pauses the receiver and seeks to 0, so the next
  track waits at its start.
- Switching between this device and a receiver keeps the timer: minutes keep counting, and
  track or album ends move to the new player.

### Engine

`tonearm-engine` gets two commands and an event:

- `Command::StopAfter(Option<StopPoint>)`, `StopPoint::{Track, Album}`. At a track boundary
  where the stop point applies (`Track` always; `Album` when the next queued track's album
  differs), the engine moves to the next track, opens it, pauses before writing any of it, clears
  the stop point and emits `Event::Stopped(StopReason::StopPoint)`. Play continues from the start
  of that track. With no next track the queue ends as usual. While a stop point is set, the
  crossfade into the next track is skipped. Manual Next, Previous, Jump or Load keep the stop
  point; it applies to whichever track is then current.
- `Command::SleepFade`: a 10 s gain ramp (equal-power, cos) applied after the sound chain and
  before the output's final quantization. At the end the engine pauses, sets the gain back to
  1 and emits `Event::Stopped(StopReason::SleepFade)`. Pause, Stop, Seek, Next, Previous, Jump or
  Load during the fade cancel it and restore full volume. DSD that can't be scaled (native DSD or
  DoP) pauses at once without a fade.
- During the fade the Processing stage reads "Sleep fade" and is *Modified*. Before and after the
  fade the path is unchanged, so bit-perfect playback stays bit-perfect.

The app turns `Event::Stopped` into ending the timer and a `sleep` event.

## 2. Quick Settings tile (Android)

A `TileService` named "Tonearm".

- Tap: play or pause through the same intents the widget uses. If nothing is loaded (the player
  isn't running or the queue is empty) a tap opens the app instead.
- Long-press opens the app (`android.service.quicksettings.ACTION_QS_TILE_PREFERENCES` points at
  `MainActivity`).
- State: active while playing, otherwise inactive. The subtitle is the
  track title (Android 10+), and the icon is play or pause.
- `PlaybackService` asks the tile to refresh when the track or play state changes
  (`TileService.requestListeningState`).
- Android 13+: Settings → Playback shows **Add to Quick Settings**, which calls
  `StatusBarManager.requestAddTileService`. The row is hidden elsewhere and once the tile has
  been added.

## 3. Notification and lock screen (Android)

### Signal Path line

The notification's sub-text shows the widget's Signal Path text, e.g.
"Bit-perfect · 96 kHz / 24-bit", and follows it as the path changes. Android 13+ lock-screen
media controls draw from the media session and may not show sub-text; that is checked on a
device, not assumed.

### Extra buttons

Two `PlaybackState.CustomAction`s, also added as notification actions for Android 12 and
earlier:

- **Favourite**: heart outline or filled, labelled "Add to favourites" or "Remove from
  favourites". Hidden while nothing is playing or when the track can't be changed.
- **Shuffle**: labelled "Turn shuffle on" or "Turn shuffle off", following the engine's shuffle
  mode; dimmed while off. Hidden
  while playing on a receiver, because receivers don't follow the local shuffle setting.

Favourites from native code:

- The web view reports the favourite track IDs of both libraries to native code
  (`media_favourites`) whenever `FavouriteStore` changes, and whether server favourites can be
  changed (false without a server account). Native code keeps the last report, so the heart
  works while the web view sleeps.
- A heart tap sends `PUT` or `DELETE favourites/track/{id}` through the same paths as
  `api_send` / `local_send`, updates the icon at once, reverts it if the request fails, and emits
  a `favourites` event so the web view's `FavouriteStore` refreshes.
- Without a server account the heart for server tracks is hidden. Offline, a tap fails and the
  heart goes back.

## Errors

- A timer ends as soon as it fires. A failed receiver pause is tried once more 5 s later; if that
  fails too, a notice in the app says so.
- Unknown `sleep_set` modes or minutes other than 15, 30, 45 or 60 are refused with an error
  message.

## Testing

- Engine: stopping at a track end, at an album end, with no next track, with crossfade on; the
  fade lowers the level to silence then pauses; manual transport cancels it; the path reads
  "Sleep fade" only during the fade; PCM is unchanged before and after.
- App native: the timer's state changes and expiry (with a short test clock), receiver pause on
  expiry, receiver stop at a track change.
- UI: `SleepTimer` component tests and the remaining-time text; the app wires the event and the
  commands.
- Kotlin unit tests for the tile state and the custom actions' labels.
- Manual checklist: the tile, Add to Quick Settings, the lock-screen line and buttons on a phone,
  and the timer with the screen off.
