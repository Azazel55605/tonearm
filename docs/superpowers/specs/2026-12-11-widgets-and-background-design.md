# Home-screen widget and desktop background playback

The desktop tray, mini player and Android home-screen widget are implemented.

## Goals

- **Android:** a home-screen widget with quick controls that looks like the player.
- **Desktop:** playback continues when the window is closed. A tray icon gives quick
  controls, and a small mini player can be opened without the main window.
  - Linux: a plain tray menu, plus a mini player pinned to a screen corner on
    Wayland compositors that support it (Hyprland, KDE Plasma, Sway, niri and other
    wlroots compositors).
  - Windows: a native menu on right-click, and the mini player as a flyout above the
    tray on left-click.

Not in scope: macOS, iOS, lock-screen widgets, a live progress bar on the widget,
desktop-environment plug-ins (a Plasma widget or a GNOME extension).

## Android widget

### One widget that adapts to its size

A single widget, "Tonearm", resizable in both directions. Tonearm picks the layout
from the minimum width and height the launcher reports, and again in
`onAppWidgetOptionsChanged` after a resize.

| Layout   | From (dp) | Contents                                                        |
| -------- | --------- | --------------------------------------------------------------- |
| `small`  | 110 × 40  | Play/pause and Next                                             |
| `wide`   | 250 × 40  | Cover, title, artist, Signal Path trace (from 56 dp tall), Previous, Play/pause, Next |
| `square` | 110 × 120 | Cover filling the widget, a frosted glass band with title, artist and trace, Play/pause |
| `large`  | 250 × 120 | Cover filling the height; beside it title, artist · album, trace, status in words (from 148 dp tall), Previous, Play/pause, Next |

With nothing loaded, every size keeps its layout and shows default text: the title
"Nothing playing", the subtitle "Tonearm", the app's generated cover for "Tonearm", no Signal Path,
and Play only (it opens the app; Previous and Next are hidden).

```
small   [▶] [⏭]

wide    ┌──┐ Title                [⏮][▶][⏭]
        └──┘ Artist
             ▬ ▬ ▬ ▬ ▬

square  ┌────────┐
        │ cover  │
        │░░░░░░░░│  Title, Artist, trace on frosted glass   [▶]
        └────────┘

large   ┌────────┐ Title
        │        │ Artist · Album
        │ cover  │ ▬ ▬ ▬ ▬ ▬
        │        │ Bit-perfect
        │        │ 96 kHz / 24-bit
        └────────┘  [⏮]  [ ▶ ]  [⏭]

The 4 × 2 cover is square and fills the height inside 8 dp of padding (Android 12+
sizes it with `setViewLayoutWidth/Height`; before that it stays 72 dp), capped so
transport keeps 136 dp. The status and format in words show from 148 dp tall (below
that the trace's content description carries them), and the subtitle takes a second
line from 164 dp.
```

### Look

- Colours, spacing, radii and type sizes come from `tokens.json`. `pnpm tokens`
  writes `res/values/tonearm_colors.xml` (light theme),
  `res/values-night/tonearm_colors.xml` (dark theme) and
  `res/values/tonearm_dimens.xml`, so the widget follows the system's dark mode.
  The layouts and drawables only reference `@color/ta_*` and `@dimen/ta_*`;
  `tokens:check` fails if those files are stale.
- Smoked glass lit by the record, as in the app. The launcher can't blur behind a
  widget, so `WidgetGlass.kt` draws the glass into a bitmap (`widget_backdrop`)
  the way the app layers it: the cover, blurred, saturated and capped at
  `ambient.opacity` over the album-tinted ground, fading into the plinth at the
  edges; a thick pane over it that attenuates the light (`glass.transmission`) under
  the art-tinted tint at the default transparency (65%); the sheen, inner light and
  specular line at the top; the 1 dp edge and rim, lit top-left by the album's
  vibrant colour; fine grain; and a soft shadow under the cover. `pnpm tokens`
  exports the glass tokens to the colour files for this.
- Text contrast is proven, not eyeballed: the compositing is the token build's
  contrast check, and a JVM test (`WidgetGlassTest`) paints white, black and
  saturated covers in both themes and checks primary, secondary and status text on
  every pixel where text can sit.
- Album colours come from the cover itself (`WidgetGlass.palette`, a port of
  `tonearm_core::palette`, tested against `fixtures/palette.example.json`), because
  not every source sends a palette with the track.
- Tracks without artwork, and the empty widget, show the app's generated cover
  (`generatedCover` in `Artwork.tsx`, ported with the same hash) and take their light
  from it.
- The square layout's titles sit on a frosted band: the cover behind it, blurred and
  attenuated like glass laid over a cover (`glass.overlayTransmission`), which the
  contrast check covers with white and black covers.
- Android 12+ gets the glass and the trace in both themes (`RemoteViews.setIcon` with
  light and dark icons), so they switch with the system without an update. Before
  Android 12 the current theme is drawn.
- Corners use `@android:dimen/system_app_widget_background_radius` on Android 12+
  and `radius.lg` (24 dp) before that. The cover's corners use the inner radius.
- The accent fills only the play button (`accent.default` with `accent.on` icon).
- The Signal Path trace is the app's `SignalTrace`: five pills, Source → Output, each
  in its stage's status colour with a soft glow, grey for a missing stage. Its
  content description says the status in words. The large layout also shows the
  status and format in words in the status colour.
- No progress bar: a widget can only show progress by being redrawn every second,
  which costs battery. The notification has a seek bar.

### Behaviour

- The widget shows what the media session shows. `PlaybackService` pushes an update
  whenever the track, the cover, play/pause or the Signal Path changes; position
  changes don't redraw the widget.
- Buttons use the same service actions as the notification (`play`, `pause`,
  `next`, `previous`). A widget tap counts as user interaction, so starting the
  foreground service from it is allowed on Android 12+.
- The cover or titles open the app (the same `PendingIntent` as the notification).
- The widget follows the player, not the playback service: a paused queue restored
  at app start shows its track before the service has started.
- When nothing is loaded (stopped, after the app was swiped away, or after a reboot),
  the widget shows the default text described above. Without a running app there's
  no queue to resume, so Play opens the app instead of a control that would do nothing.

## Desktop

### Closing the window

- New setting in Settings → Desktop: **"Keep playing when the window is closed"**,
  on by default, with the hint "Tonearm stays in the system tray. Quit from its menu."
- On: the close button hides the window. The engine and the main webview keep
  running, so playback, MPRIS, server reports and the mini player keep working.
- Off: closing quits, as now.
- Starting Tonearm again while it runs shows the existing window instead of a second
  copy (single instance). `tonearm --mini` toggles the mini player instead.
- On Linux, MPRIS "Raise" (the desktop's media controls) shows the window too. This
  matters on GNOME, which hides tray icons unless the AppIndicator extension is on.

### Tray

The same native menu on Linux and Windows (on Windows on right-click):

```
Song title — Artist     (greyed out; "Nothing playing" when empty)
──────────────
Pause / Play
Previous
Next
──────────────
Mini player
Show Tonearm
──────────────
Quit Tonearm
```

Play/Pause swaps its label with the state. Linux trays never report clicks to
Tauri, so on Linux the menu is the only way in.

### Mini player

One page (`mini.html`) shown in a second window. It's built from the design system
like the rest of the app (`PlayerFlyout`):

```
┌──────────────────────────────────┐
│ ┌──────┐ Title             [📌][✕]│
│ │ art  │ Artist · Album          │
│ └──────┘ ● Bit-perfect · 96/24   │
│ 1:42 ━━━━━━━●──────────────  4:05 │
│    [⤮]  [⏮]  [ ▶ ]  [⏭]  [↻]    │
│ Next: Song — Artist               │
│ USB DAC            Open Tonearm   │
└──────────────────────────────────┘
```

- Width 360 px; the height follows the content.
- The pin button ("Keep open") decides what losing focus does. Unpinned, the mini
  player hides as soon as it loses focus, like a flyout. Pinned, it stays until
  closed with ✕ or Escape.
- The Signal Path line opens the Signal Path in the main window; the output name
  opens the Output screen there; "Open Tonearm" shows the main window.
- Nothing queued: "Nothing playing" and "Open Tonearm".

How it opens and where it sits:

| Platform                            | Opens from                                          | Placement                                   |
| ----------------------------------- | --------------------------------------------------- | ------------------------------------------- |
| Windows                             | Left-click on the tray icon; "Mini player"; the player bar | Above the tray icon, using the click rectangle |
| Linux, layer shell (Hyprland, KDE, Sway, niri …) | "Mini player"; `tonearm --mini`; the player bar | Pinned to a screen corner chosen in Settings |
| Linux without layer shell (GNOME, X11) | The same                                          | An ordinary small window; the desktop places it |

The corner is a setting (Linux only): **"Mini player corner"**, with Top right
(default), Top left, Bottom right and Bottom left. A Hyprland user can bind a key:
`bind = SUPER, M, exec, tonearm --mini`.

Surfaces: the window is transparent and the page draws its own rounded panel.

- Windows 11 applies Mica to the window (Acrylic on Windows 10 1903+). The panel
  keeps its glass tint over it.
- Hyprland can blur layer surfaces:
  `layerrule = blur, tonearm-mini` and `layerrule = ignorezero, tonearm-mini`.
  With a Lua configuration, use
  `hl.layer_rule({ match = { namespace = "tonearm-mini" }, blur = true })`.
  Tonearm checks that compositor blur is enabled and looks for an explicit
  namespace rule when opening the panel. It uses the opaque surface when it
  cannot confirm the rule.
- Without any blur from the desktop, the panel is drawn opaque, as with reduced
  transparency. The page sets `data-backdrop="none"` on `<html>` unless the native
  side opens it with `?backdrop=blur`.
- The native side also says how it placed the window: `?placement=tray`
  (Windows flyout), `layer` (Wayland corner) or `window` (an ordinary window, the
  default). Only `window` makes the header a drag handle.

## Data flow

```
Engine ──"player" events──▶ main webview (usePlayer + cast player; owns queue and track details)
                                │
                                └─"mini-state" (MiniState) ──▶ mini webview
mini webview ──"mini-action" (MiniAction)──▶ main webview
mini webview ──"mini-ready"──▶ main webview (answers with the current state)
mini webview ──invoke(mini_hide | mini_pin | mini_resize | main_show)──▶ Rust (windows)
Tray menu ──"mini-action" (playPause | next | previous)──▶ main webview
Tray menu ──Rust──▶ windows (Show Tonearm, Mini player, Quit)
```

Transport goes through the main webview, never straight to the engine, because
while casting to a receiver the main webview's cast player is the one in charge.
The native receiver monitor signals `cast-updated` to the desktop main webview
when its cached snapshot changes. This keeps the hidden player's controls and
track details in sync with changes from another remote.

```ts
type MiniAction =
  | { type: "playPause" | "next" | "previous" | "shuffle" | "repeat" }
  | { type: "seek"; sec: number }
  | { type: "openOutput" | "openSignalPath" }; // the main webview also calls main_show
```

`MiniState` is the public contract between the two pages (in
`apps/tonearm-app/src/miniBridge.ts`):

```ts
interface MiniState {
  track: { title; artist; album; artUrl?; durationSec } | null;
  playing: boolean;
  positionMs: number;
  signalPath: SignalPath;
  outputName: string;
  next: { title; artist } | null;
  shuffle: boolean;
  repeat: "off" | "all" | "one";
}
```

The main webview sends it whenever something in it changes; position is sent at
most once a second. Artwork URLs work in both windows because both use the same
`art:` protocol.

## Native implementation

### Rust (desktop, `apps/tonearm-app/src-tauri`)

1. The desktop enables Tauri's `tray-icon` feature and registers
   `tauri-plugin-single-instance` before the other plugins.
2. The tray is built in `setup`. Its labels follow `media_metadata` and the
   active player's `mini-state`. Play/Pause, Previous and Next emit `mini-action`
   (`{ type: "playPause" }` and so on) for the main webview to carry out, so they
   also work while casting. Show Tonearm, Mini player and Quit are handled in Rust.
3. Main window `CloseRequested`: when `keepRunning` is on, `prevent_close()` and
   `hide()`. "Quit Tonearm" calls `app.exit(0)`.
4. Commands:
   - `desktop_prefs({ prefs: { keepRunning: bool, miniCorner: "top-right" | "top-left" |
     "bottom-right" | "bottom-left" } })`. The UI sends it at startup and on every
     change; Rust keeps it in memory.
   - `mini_show()`, `mini_hide()`, `mini_toggle()`, `mini_pin(pinned: bool)`,
     `mini_resize(height: u32)` (the page reports its content height, in CSS px).
   - `main_show()`, which shows, unminimises and focuses the main window.
5. Mini window `mini`, created hidden at startup so it opens instantly:
   `mini.html?placement=…&backdrop=…`, 360 px wide, `decorations(false)`, `transparent(true)`,
   `skip_taskbar(true)`, `always_on_top(true)`, `resizable(false)`,
   `shadow(false)` (the page draws its own).
   - `WindowEvent::Focused(false)` hides it unless pinned.
   - Windows uses the tray click rectangle and the monitor's work area. The
     window requests Mica, falls back to Acrylic, and sets `backdrop=blur`
     when Windows accepts a material.
6. The Linux adapter in `crates/tonearm-layer-shell` documents the GTK calls
   that require `unsafe`. It loads `libgtk-layer-shell.so.0`
   at runtime with `libloading`, so the app still starts where the library isn't
   installed. The `gtk-layer-shell` Rust crate is marked unmaintained and tied to an
   older `gtk`, so don't use it. Functions needed: `gtk_layer_is_supported`,
   `gtk_layer_init_for_window`, `gtk_layer_set_namespace` ("tonearm-mini"),
   `gtk_layer_set_layer` (TOP), `gtk_layer_set_anchor` (the two edges of the corner),
   `gtk_layer_set_margin` (12 px on those edges) and `gtk_layer_set_keyboard_mode`
   (ON_DEMAND, so Escape works and focus loss is reported).
   - The surface must be made a layer surface before GTK maps it: build the window
     with `visible(false)`, take `gtk_window()`, unrealise it if it is realised,
     initialise the layer, then show it.
   - Changing the corner re-anchors the existing surface; no new window is needed.
   - Not supported, or library missing: an ordinary undecorated window, dragged by
     its header (`data-tauri-drag-region`), always on top while pinned.
   - The initial URL uses `backdrop=none`. A confirmed Hyprland blur rule updates
     the page in place.
7. MPRIS `Raise` → `main_show()`. Second launch → `main_show()`, or `mini_toggle()`
   with `--mini`.
8. Capabilities: allow the `mini` window the event and window permissions it uses
   (`mini-state`, `mini-action`, `mini-ready`; `start_dragging`).

### Kotlin (Android, `gen/android`)

1. `TonearmWidget : AppWidgetProvider`, registered in the manifest with
   `res/xml/tonearm_widget_info.xml` (already added: target 4 × 1, resizable,
   preview layout `widget_wide`, `updatePeriodMillis` 0).
2. `TonearmWidget.update(context, state)` builds the layouts in `res/layout/widget_*.xml`
   (already added): one layout per widget id, picked from `OPTION_APPWIDGET_MIN_WIDTH`
   and `OPTION_APPWIDGET_MIN_HEIGHT` on every Android version, and redrawn from
   `onAppWidgetOptionsChanged` on resize. Android 12's size map (`RemoteViews(Map<SizeF,
   RemoteViews>)`) is not used: it leaves the pick to the launcher, and MIUI kept a stale
   size after a resize and fell back to the smallest layout on a 2 × 2 widget.
   - Every layout uses the same ids: `widget_art`, `widget_titles`, `widget_title`,
     `widget_subtitle`, `widget_signal` (large only), `widget_trace`, `widget_backdrop`,
     `widget_previous`, `widget_play`, `widget_next`.
   - Drawing runs on one background thread (`goAsync` for launcher broadcasts); the
     glass is cached per size, theme and cover, so play/pause doesn't redraw it.
   - Every update sets every view (text, image, click, visibility): a launcher may
     reapply an update onto the views of the previous one.
   - Play/pause: swap `ic_widget_play` / `ic_widget_pause` and the content description
     (`widget_play` / `widget_pause` strings).
   - Signal: the trace bitmap from the stage statuses, and on the large layout the text
     in `ta_status_<status>`.
   - Cover: Android 12+ clips it with the outline (`clipToOutline`); before that, round
     the bitmap's corners (16 dp, `ta_radius_md`) before setting it.
   - `widget_art` and `widget_titles` open the app; so does Play with nothing loaded.
3. `PlaybackService.update()` (the media events from Rust) calls it on every track,
   state, signal and cover change, whether or not the service is running, with
   title, artist, album, the cover (scaled to at most 512 px: RemoteViews bitmaps
   count against a memory limit), playing, and the Signal Path line.
4. The Signal Path line comes from Rust with the media event (`media.rs` already has
   the path): `signal: { status: "bitPerfect" | "modified" | "problem" | "unknown",
   text: "Bit-perfect · 96 kHz / 24-bit", stages: [status | null; 5] }` (stage kinds
   in order, Source to Output). Kotlin picks the colours `ta_status_<status>` and
   shows `text` unchanged.
5. `onUpdate` (launcher restart, reboot) draws the current player state, or the
   default text when the app process has nothing loaded.

## Testing

- Design system: `PlayerFlyout` renders the track, the empty state, the pin state, and
  wires its buttons (`components.test.tsx`).
- App: `miniBridge` throttles position updates and builds `MiniState` from the player;
  the desktop settings section saves and sends its values (`desktopUi.test.tsx`).
- Tokens: `pnpm tokens:check` covers the generated Android colour and dimension files.
- Widget glass (`WidgetGlassTest`, JVM): text contrast on every glass pixel, the
  palette against the shared fixture, the generated cover against the app's formula,
  and the trace's glow.
- Android resources: the widget layouts and drawables compile and link with `aapt2`
  against the Android 37 platform.
- Android instrumentation exercises all four layouts at their minimum sizes, with a
  track and with nothing loaded, switching between the two in place,
  and follows playback and service teardown through a registered system widget host.
- Device and desktop checks are listed under "Widget and background playback" in
  `docs/testing/manual-checklist.md`.
