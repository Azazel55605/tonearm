# 0008. Design language: smoked-acrylic glass

- **Status:** Accepted
- **Date:** 2026-12-07

## Context

The server admin UI, desktop app and mobile app must look and behave like one
product. The direction is dark, calm, technical, with a modern
glassmorphism / "liquid glass" look. Glass interfaces often fail contrast
requirements because text sits on an unpredictable backdrop, and
`backdrop-filter` is expensive on low-end devices.

## Decision

**Concept.** Surfaces are *smoked acrylic*, like a turntable dust cover:
warm-tinted translucent panels with a rim of light at the top-left edge,
over a warm near-black *plinth* (`#141312`). The only light in the
interface comes from the playing album: its artwork, blurred and dimmed,
sits behind all glass (*ambient light*). Status colours are reserved for
the Signal Path.

**Single source of truth.** `ui/packages/design/tokens.json` generates CSS
custom properties, a TypeScript module and Rust constants. CI fails if the
outputs are stale.

**Contrast is proven, not hoped for.** The ambient layer's brightness is
capped by a token. The generator composites each glass tint over both the
plinth and the brightest possible ambient backdrop (pure white artwork at
the capped opacity) and checks every listed text/surface pair against WCAG
AA. Status colours may only appear on glass or the plinth, never directly
on ambient light.

**Reduced transparency.** `prefers-reduced-transparency: reduce` or
`data-transparency="reduced"` on the root swaps every tint for its opaque
composite and sets blur to zero. Apps should also expose this as a setting
and may enable it automatically on low-power devices.

**Typography.** Bricolage Grotesque (display, used sparingly), Hanken
Grotesk (body), Martian Mono (audio data: formats, rates, configured vs
reported values). All are SIL OFL fonts, bundled locally so nothing loads
from third-party servers.

**Components** use plain CSS with `ta-` prefixed classes in cascade layers,
so they work in any webview and app styles always win without specificity
fights. Layout responds to container size (container queries) where a
component appears in both phone and desktop contexts.

See `docs/design/design-language.md` for usage rules.

## Consequences

- One component library serves all three products (subject to ADR 0002).
- Glass tints are more opaque than typical glassmorphism to meet AA over
  bright artwork; the effect relies on rim light and blur rather than
  transparency alone.
- `backdrop-filter` support and performance must be verified in each target
  webview; the reduced-transparency mode is the fallback.
