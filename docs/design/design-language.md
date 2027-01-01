# Tonearm design language

One visual language for the server admin UI, the desktop app and the mobile
app. The decision record is [ADR 0008](../adr/0008-design-language.md); this
page is the working guide.

Run the live gallery with `pnpm --filter @tonearm/design dev`.

![Desktop app: glass sidebar, album grid and player bar](images/desktop.png)

## The idea: smoked acrylic, lit by the record

- **Plinth.** The base is a warm near-black, `#141312`, never pure black.
- **Glass.** Every raised surface (sidebar, player bar, cards, sheets,
  dialogs) is *smoked acrylic*: a warm tint over a blurred backdrop, a
  bright rim along the top-left edge and a soft inner light at the top.
  Interactive glass gets a highlight that follows the pointer.
- **Ambient light.** The only light comes from the album that is playing.
  Its artwork, heavily blurred and capped in brightness, sits behind all
  glass. With nothing playing, the server and apps use a generated cover.
- **Glass follows the album.** Two colours are taken from each cover
  (*dominant* and *vibrant*, see [ADR 0009](../adr/0009-album-colours-and-motion.md)).
  The dominant colour tints the glass; the vibrant one warms the rim. On a
  track change both ease to the new album over 700 ms.
- **Signal colour.** Green, grey, orange and red belong to the Signal Path
  and mean *Bit-perfect*, *Unknown*, *Modified* and *Problem*. They are
  never used for decoration, branding or generic success/error states.
- **Receiver colour.** Receivers (Chromecast, UPnP / DLNA) have their own
  set: blue *Playing*, green *Available*, amber *In use*, red *Offline* and
  grey *Unknown*. They describe availability, not audio quality, so they
  come from the `receiver` tokens and never from the Signal Path ones. Like
  Signal colour, they always sit next to a text label.
- **Accent.** A cool anodised-aluminium blue for focus, selection and the
  single primary action on a screen. It is chosen to be clearly different
  from every status colour.

## Glass levels

| Level | Use | Notes |
|---|---|---|
| `thin` | Chips and small controls floating over artwork | Least blur |
| `regular` | Panels and cards | Default |
| `thick` | Sidebar, player bar, tab bar, sheets, dialogs | Most blur |

Desktop and mobile have these under **Settings → Appearance → Advanced**, the
server admin under **Settings → Theme and surfaces → Advanced**.
Glass starts at 65% transparency. At 0% the tint is opaque. At 100% the tint
is clear and the blurred backdrop and rim remain visible. Each overlapping pane
filters the light behind it, including any glass beneath it.
Fine grain adds a static, non-repeating texture to glass and the background.
Grain strength ranges from 0% to 100% and starts at 35%. Turning fine grain
off keeps the selected strength for the next time it is enabled.
Each client saves these choices locally and honours system reduced transparency.

Nest glass sparingly. Glass inside glass uses `flat` (no outer shadow).

```tsx
<Glass level="regular">…</Glass>
<Glass level="thin" interactive>…</Glass>
```

## Contrast and accessibility

- Text contrast is **checked by the token build**, not by eye. Each glass
  tint is composited over both the plinth and the brightest possible ambient
  backdrop, and every text colour must reach WCAG AA (4.5:1) on all of them.
  `pnpm tokens:check` fails otherwise, and CI runs it.
- The check also covers art-tinted glass with the worst possible covers
  (pure white and pure black), so text stays readable whatever is playing.
- Only primary text may sit directly on ambient or immersive light (big
  titles). Secondary and tertiary text, and status colours, always sit on
  glass or the plinth. Content areas are therefore thin glass panes.
- Status is never conveyed by colour alone: `StatusBadge` always includes a
  text label, and `SignalTrace` has a spoken description.
- Every interactive element has a visible `:focus-visible` ring in the accent
  colour. Icon-only buttons require a `label`.
- Touch targets are at least 44 × 44 px.
- `prefers-reduced-motion` shortens all motion to near zero.
- `prefers-reduced-transparency` (or `data-transparency="reduced"` on
  `<html>`) replaces glass with opaque smoked surfaces and switches the
  ambient light off. Turning off **Glass surfaces** has the same effect.

## Themes

The base tokens are the dark theme. `themes` in `tokens.json` holds partial
overrides; the build writes each as a `:root[data-theme="…"]` block and runs
the whole contrast check for it. The cream **light** theme washes what shows
through glass toward white instead of darkening it, and uses dark grain.
People choose Dark, Light or Match system under **Theme and surfaces**.
Components never pick colours per theme: anything theme-dependent is a token
(`color.shadow.*`, `color.scrim`, `color.base.well`, `color.text.max`).

## Type

| Role | Face | Class | Use |
|---|---|---|---|
| Display | Bricolage Grotesque | `ta-display`, `ta-headline`, `ta-title` | Page titles, the playing track. Sparingly. |
| Body | Hanken Grotesk | (default) | Everything people read |
| Data | Martian Mono | `ta-data` | Formats, rates, bit depths, durations, configured/reported values |
| Label | Martian Mono, uppercase | `ta-label` | Small headings above groups |

All three are SIL Open Font License fonts, bundled with the app. Nothing is
loaded from external font services.

## Signal Path

![Mobile library with mini player, and the Signal Path panel](images/mobile-and-signal-path.png)

- **Trace** (`SignalTrace`): five short segments, Source → Output, each in
  its stage's status colour. Missing stages stay as quiet grey gaps, so
  positions never shift. Shown in the player bar and mini player.
- **Panel** (`SignalPathPanel`): a vertical line through every stage, with
  configured and reported values side by side. A value the device doesn't
  report says *not reported*. Mismatches take the stage's status colour.
- The headline states the outcome in plain words: *Bit-perfect from source
  to output*, or the stage that changed the audio and how.

## Now Playing

Desktop and mobile both have a dedicated current-track view with an
**immersive background**: the cover, larger and brighter than the ambient
light, with two colour fields from the album drifting slowly while music
plays.

- **Desktop:** opened from the track in the player bar. Cover and title on
  the left; a glass panel on the right with tabs for **Lyrics**, **Queue**,
  **Details** and **Signal path**. The player bar stays.
- **Mobile:** full screen, opened from the mini player; swipe down on the
  top edge to close. Lyrics replace the cover in place; Queue, Details and
  Signal path open as sheets.
- The cover morphs between the player and Now Playing.

![Desktop Now Playing with synced lyrics](images/desktop-now-playing.png)

### Queue

*Played* (collapsed), *Playing next* (tracks added by hand) and
*Continuing from …* (the album or playlist that was started). Rows are
reordered by dragging the handle or, with the handle focused, the arrow
keys; moves are announced to screen readers. Rows can be removed; the
queue can be cleared or saved as a playlist.

### Lyrics

Synced lyrics (from `.lrc` files or embedded synced tags) highlight the
current line and keep it centred; selecting a line seeks to it. Scrolling
by hand pauses the follow for a few seconds. Unsynced lyrics are plain
text. Without lyrics, the view says how to add them.

### Details

Signal Path summary, track and album facts, credits, the file itself
(format, audio, bitrate, size, path), ReplayGain values (stating whether
they are applied) and MusicBrainz identifiers.

## Server: Now streaming

One card per active stream: who, which app and device, home network or
remote (IP address for admins), the track with progress, exactly what the
server sends (*Original · FLAC 24-bit / 96 kHz · 2.9 Mbps* or *Transcoded ·
… · reason*), the Transport status, and where it plays, including cast
sessions the server hosts. Admins can stop a stream or open its Signal
Path. A summary line totals streams, transcodes and bandwidth.

![Server Now streaming](images/server-now-streaming.png)

## Layout

- **Desktop app and server admin:** `AppShell` with a floating thick-glass
  sidebar and, in the apps, a full-width player bar along the bottom. Glass
  floats 12 px inside the window edge.
- **Mobile:** content scrolls under a dock containing the mini player and
  a tab bar of at most five destinations. Now Playing opens full-screen.
- Components that appear in both contexts (Now Playing, track lists) adapt
  to their **container** width, not the viewport.

| Mobile Now Playing | Mobile lyrics |
|---|---|
| ![Mobile Now Playing](images/mobile-now-playing.png) | ![Mobile lyrics in place of the cover](images/mobile-lyrics.png) |

## Motion

- `standard` easing for most transitions, `liquid` (slight overshoot) for
  things that physically move: sheets, pressed buttons, slider thumbs,
  album hover, queue rows, the current lyric line.
- Durations: 140 ms (hover, colour), 240 ms (press, small moves), 420 ms
  (sheets, dialogs, view changes), 700 ms (album colour and light on track
  change).
- Track change: the new cover's light fades in over the old one, and glass
  tint and rim ease to the new colours.
- Opening Now Playing morphs the cover from the player into place.
- Focus shift: on phones, leaving Now Playing or going up a folder brings the
  screen behind from blurred and dim into focus, while the one in front fades.
  It follows the finger, then eases on (420 ms). The blur keeps one radius and
  fades out; only opacity and transform change while a finger moves.
- Keep long lists out of transitions. Never set a CSS variable on an element
  above a list while something moves: every row inherits it and is restyled
  each frame, and Android's WebView then leaves blocks of the screen undrawn.
  Set opacity or transform on the moving layers instead. A view that covers a
  list moves it away with `translate`: WebKitGTK restyles every row when an
  ancestor's opacity, visibility, display or `inert` changes, or when `:has()`
  depends on it.
- Leaving: dialogs, sheets and notices that close fade out instead of vanishing
  (`Leaving` in the design package). Leaving is quicker than arriving: 140 ms,
  240 ms for sheets. Going back on a phone slides the page away to the right.
- Slow movement and colour changes run in `steps()`: a drift of 38 s looks the
  same at a few updates per second, and a phone then draws a fraction of the
  frames. A colour that many elements inherit restyles all of them at each step.
- The immersive background drifts on 38 s and 52 s cycles, only while
  music plays.
- A Signal Path stage that changes status pulses twice, so a change (for
  example resampling starting) is noticed.
- One moving thing at a time. Nothing loops unless music is playing. Reduced
  motion turns off drift, morphs and pulses.

## Copy

- Plain, precise, sentence case. Name what people control: *Library
  folders*, not *Scan roots*.
- Actions say what happens: *Add folder*, *Rescan library*. The resulting
  message uses the same verb: *Folder added*.
- Errors say what happened and what to do: *Can't reach the server. Check
  that it is running.* No apologies, no vague failures.
- Empty states invite the next step: *No library folders yet. Add a folder
  inside /music to start scanning.*
- Audio facts are stated, not sold: *Resampled to 48 kHz*, not *Optimised
  for your device*.

## Using the package

```ts
import "@tonearm/design/styles.css";
import { AppShell, Glass, PlayerBar, SignalPathPanel } from "@tonearm/design";
```

Native Rust surfaces (tray icons, notifications) use the generated constants
in `tonearm_core::tokens`.

To change a token, edit `ui/packages/design/tokens.json` and run
`pnpm tokens`. Commit the regenerated files with it.
