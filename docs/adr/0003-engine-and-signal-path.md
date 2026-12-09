# 0003. Audio engine and Signal Path

- **Status:** Accepted
- **Date:** 2026-12-07

## Context

Bit-perfect playback is a first-class feature, and the Signal Path report
(what happens to the audio at each stage) is the signature feature. Both must
be designed into the engine API from the start rather than added later.

## Decision

**Engine placement.** The engine runs in native Rust on a dedicated thread.
UIs send commands and receive state and Signal Path events; they never touch
samples. A webview cannot deliver bit-perfect output.

**Signal Path model** (`tonearm_core::signal_path`):

- Fixed stage order: Source → Transport → Decoder → Processing → Output.
  A stage may be absent; the order never changes.
- Each stage has a status: `BitPerfect`, `Unknown`, `Modified`, `Problem`,
  ordered best to worst. The overall status is the worst stage.
- Each stage lists properties with both a **configured** value (what the user
  or app asked for) and a **reported** value (what the OS/device reports).
  A missing reported value is shown as "not reported", never guessed.
- A stage may not claim `BitPerfect` if its own data contradicts it:
  `effective_status()` downgrades to `Modified` when the output format differs
  from the input, and to `Problem` when a reported value contradicts the
  configured one.
- The JSON shape is part of the public API; `fixtures/signal-path.example.json`
  is round-tripped by Rust tests and validated by TypeScript tests.

**Output abstraction** (`tonearm_engine::output`):

- `AudioOutput::open(request)` returns a session with the *accepted* format.
  Outputs never convert silently; if the device cannot take the format, the
  engine decides whether to resample and reports it in the Processing stage.
- Each session builds its own Output stage from configured and reported
  values.
- Platform outputs (ALSA `hw:`, PipeWire, WASAPI exclusive, CoreAudio,
  AAudio) implement this trait. `MemoryOutput` records samples for tests.

**Decoding** (`tonearm_engine::decode`) uses symphonia (MPL-2.0, pure Rust):
FLAC, ALAC, WAV, AIFF, CAF, MP3, AAC, Vorbis, Matroska/MP4/Ogg containers.
Integer sources come out as stored: symphonia widens samples to 32 bits by
shifting left and the engine shifts back, which is lossless. The bit depth is
taken from the decoder, not the container (MP4 often claims 16-bit for 24-bit
ALAC). Lossy codecs decode to float and their Source stage is `Modified`.
Decoders remove encoder delay and padding themselves; the engine only maps
packet timestamps to frames. Opus is not supported yet (no symphonia decoder
in the default set).

**Player** (`tonearm_engine::player`): a queue on a dedicated thread, driven by
commands and reporting events (state, track, position, Signal Path, errors).
Consecutive tracks in the same format are written to the same output session,
so albums and CUE splits play without gaps; a format change drains the session
and opens a new one. A track can be limited to a frame range (CUE sheets);
seeks are sample-exact (seek, then decode and drop up to the target). The
next track is opened while the current one plays, and server streams read
ahead in a background thread.

**Processing** (`tonearm_engine::process`) runs only when the device refuses
the source format. The engine asks the output what it supports
(`AudioOutput::capabilities`) and picks the closest format: a same-family rate
first (44.1 kHz material to 88.2 kHz before 48 kHz), the source bit depth or
the next higher one, integers for float sources on integer-only devices. The
conversion (rubato's fixed-ratio FFT resampler, TPDF dither when precision is
lost) is reported as a `Modified` Processing stage with the reason. One
converter serves consecutive tracks in the same format, so resampled albums
stay gapless.

**ALSA** (`tonearm_engine::alsa`, Linux): `hw:` devices get the samples in a
container that holds them unchanged (16-bit in S16_LE; 24-bit in S32_LE,
S24_3LE or S24_LE; 32-bit in S32_LE), with plugin resampling disabled. The
rate the driver reports must equal the requested one or opening fails. Only
`hw:` devices may report `BitPerfect`; other ALSA devices report `Unknown`.

**PipeWire** (`tonearm_engine::pipewire`, Linux, feature `pipewire`): a
native stream that shares the device. It asks the graph for the source rate
(`node.rate`), which PipeWire follows when the rate is in
`default.clock.allowed-rates`, and reads back the rate the graph runs at.
PipeWire mixes in float, so the Output stage is `Unknown` at best and
`Modified` when the graph runs at another rate. Bit-perfect output stays with
ALSA `hw:`.

**WASAPI** (`tonearm_engine::wasapi`, Windows): exclusive mode opens each
endpoint with the source format (24-bit packed first, then in a 32-bit
container) and reports `BitPerfect`; formats the device refuses fall back
through the engine's rate/depth fallback. Shared mode goes through the Windows
mixer and is `Unknown`.

**Testing.** Golden-file tests decode generated signals through the full
chain into `MemoryOutput` and assert samples out == samples in when no
processing is enabled. Signals cover the full range of each bit depth
(including the extremes). WAV and verbatim FLAC are written by the tests;
LPC FLAC, ALAC, AIFF and MP3 are produced by `flac` and `ffmpeg`, which CI
installs.

## Consequences

- Every new processing feature (ReplayGain, EQ, volume) must report itself in
  the Processing stage and is bypassed entirely when disabled.
- Real device behaviour cannot be verified in CI; each output ships with a
  manual test checklist.
