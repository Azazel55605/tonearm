# 0005. Transcoding and ffmpeg licensing

- **Status:** Accepted
- **Date:** 2026-12-07

## Context

Some targets need transcoding: Chromecast does not accept every format or
sample rate, and some third-party clients request lossy streams. ffmpeg is the
most complete option, but its builds are LGPL or GPL depending on enabled
components, and linking it would impose obligations on Tonearm's binary.

## Decision

- Original files are always served untouched by default.
- Transcoding runs `ffmpeg` as a **separate process** (stdin/stdout pipes).
  Tonearm does not link against ffmpeg libraries.
- Two images are published: the default image includes Alpine's `ffmpeg`
  package; the `-slim` image omits it and disables transcoding profiles.
- The engine (apps) uses pure-Rust decoders and does not depend on ffmpeg.

## Consequences

- Running ffmpeg as an independent program means Tonearm's own license is
  not constrained by ffmpeg's. The image that bundles ffmpeg must still
  comply with ffmpeg's license for the ffmpeg binary it distributes (provide
  license texts and point to the corresponding source, which Alpine
  publishes).
- The full image is substantially larger (about 150 MB vs about 11 MB for
  `-slim`, measured on amd64).
- Process spawn overhead is negligible compared to stream duration.
