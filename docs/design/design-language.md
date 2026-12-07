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
- **Signal colour.** Green, grey, orange and red belong to the Signal Path
  and mean *Bit-perfect*, *Unknown*, *Modified* and *Problem*. They are
  never used for decoration, branding or generic success/error states.
- **Accent.** A cool anodised-aluminium blue for focus, selection and the
  single primary action on a screen. It is chosen to be clearly different
  from every status colour.

## Glass levels

| Level | Use | Notes |
|---|---|---|
| `thin` | Chips and small controls floating over artwork | Least blur |
| `regular` | Panels and cards | Default |
| `thick` | Sidebar, player bar, tab bar, sheets, dialogs | Most opaque, most blur |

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
- Status colours may appear on glass or the plinth only, never directly on
  ambient light.
- Status is never conveyed by colour alone: `StatusBadge` always includes a
  text label, and `SignalTrace` has a spoken description.
- Every interactive element has a visible `:focus-visible` ring in the accent
  colour. Icon-only buttons require a `label`.
- Touch targets are at least 44 × 44 px.
- `prefers-reduced-motion` shortens all motion to near zero.
- `prefers-reduced-transparency` (or `data-transparency="reduced"` on
  `<html>`) replaces glass with opaque smoked surfaces and switches the
  ambient light off. Apps should offer this as a setting too; it is also the
  fallback for devices where blur is slow.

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

## Layout

- **Desktop app and server admin:** `AppShell` with a floating thick-glass
  sidebar and, in the apps, a full-width player bar along the bottom. Glass
  floats 12 px inside the window edge.
- **Mobile:** content scrolls under a dock containing the mini player and
  a tab bar of at most five destinations. Now Playing opens full-screen.
- Components that appear in both contexts (Now Playing, track lists) adapt
  to their **container** width, not the viewport.

| Mobile Now Playing | Server admin |
|---|---|
| ![Mobile Now Playing](images/mobile-now-playing.png) | ![Server admin overview](images/server-admin.png) |

## Motion

- `standard` easing for most transitions, `liquid` (slight overshoot) for
  things that physically move: sheets, pressed buttons, slider thumbs,
  album hover.
- Durations: 140 ms (hover, colour), 240 ms (press, small moves), 420 ms
  (sheets, dialogs, artwork changes).
- One moving thing at a time. No ambient animation besides the level meter
  on the playing track.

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
