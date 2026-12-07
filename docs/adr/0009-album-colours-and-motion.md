# 0009. Album-derived colour, dynamic background and motion

- **Status:** Accepted
- **Date:** 2026-12-07
- **Extends:** [0008](0008-design-language.md)

## Context

The glass in ADR 0008 picked up album colour only through its blur. The
dedicated Now Playing views need a dynamic background based on the cover,
and the interface should feel alive without becoming busy or unreadable.

## Decision

**Palette extraction.** Each cover yields two colours, *dominant* and
*vibrant*, using an integer-only algorithm (512 colour buckets, most
common bucket; most colourful common bucket with mid lightness). It is
implemented in Rust (`tonearm_core::palette`, canonical: the server will
compute it at scan time and the apps for local files) and ported to
TypeScript for previews. Both are tested against
`fixtures/palette.example.json`.

**Art-tinted glass.** Glass mixes the dominant colour into its tint
(`glass.artMix`), after darkening it toward the plinth
(`glass.artDarken`); the rim takes a share of the vibrant colour. Accent and
status colours never change.

**Readability is still proven.** The token check now also composites every
glass level with worst-case art (white artwork) into the tint, over both
the plinth and the brightest ambient light, and in reduced-transparency
mode. To keep tertiary text at AA under that worst case, glass tints are
more opaque than in ADR 0008. Secondary and tertiary text must therefore
sit on glass or the plinth; content areas are thin glass panes. Only
primary text may sit directly on ambient or immersive light.

**Immersive background** (dedicated Now Playing): the cover, larger and
brighter than ambient light, plus two radial colour fields from the
palette that drift slowly while music plays, under a scrim. Its worst case
is contrast-checked for primary text.

**Motion.**

| Moment | Motion | Duration |
|---|---|---|
| Track change | New cover light fades over the old (two layers; works in every engine); album colours transition via registered custom properties | 700 ms |
| Open/close Now Playing | Cover morphs between player and Now Playing (View Transitions API); plain switch where unsupported | 420 ms |
| Immersive background | Colour fields drift | 38 s / 52 s cycles, only while playing |
| Queue reorder | Rows slide aside while dragging; keyboard reorder with arrow keys | 240 ms |
| Lyrics | Current line glides to centre, brightens and scales slightly; manual scrolling pauses follow for 4 s | 420 ms |
| Signal Path | A stage whose status changes pulses twice | 900 ms |

Reduced motion disables drift, morphs and pulses; reduced transparency
removes cover imagery from the immersive background.

## Consequences

- Palettes must be part of the server's artwork API (Phase 1).
- View transitions and registered custom properties need checking in each
  target webview during the app-shell spike; both degrade gracefully.
- Glass looks less transparent than typical glassmorphism; the effect comes
  from tint, rim light and blur.
