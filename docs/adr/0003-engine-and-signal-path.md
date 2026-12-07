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

**Testing.** Golden-file tests decode generated signals through the full
chain into `MemoryOutput` and assert samples out == samples in when no
processing is enabled.

## Consequences

- Every new processing feature (ReplayGain, EQ, volume) must report itself in
  the Processing stage and is bypassed entirely when disabled.
- Real device behaviour cannot be verified in CI; each output ships with a
  manual test checklist.
