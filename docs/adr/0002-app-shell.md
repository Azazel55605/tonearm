# 0002. App shell for desktop and mobile

- **Status:** Accepted (Tauri 2), 2026-12-08
- **Date:** 2026-12-07

## Context

The desktop (Linux, Windows, macOS) and mobile (Android, iOS) apps should share
as much code and design as possible with each other and with the server's web
admin UI. Tauri 2 offers a Rust core with a web UI on all five platforms, which
would let all three products share `@tonearm/design`.

The hard requirements are not UI requirements but audio ones:

1. playback continues in the background with lock-screen / media-session
   controls on Android and iOS;
2. bit-perfect output to USB DACs on Android (the platform API for this,
   `AudioMixerAttributes` with bit-perfect mixer behaviour, requires Android 14);
3. exclusive / rate-switching output on desktop platforms.

## Decision

Tauri 2 is the provisional choice. Before any app code is written, a
time-boxed spike must demonstrate on real devices:

- an Android foreground service with MediaSession, implemented as a Tauri
  plugin in Kotlin, driving the in-process Rust engine while the UI is
  backgrounded and the screen is off;
- Android 14+ bit-perfect USB output through the Rust engine (or a thin native
  shim) with the reported format read back for the Signal Path;
- an iOS background audio session (AVAudioSession playback category) keeping
  the Rust engine running, with remote-command-center controls.

Independently of the shell, **audio never passes through the webview** (see
ADR 0003), and `tonearm-engine` has no dependency on any UI framework.

If the spike fails, the fallback is evaluated in a follow-up ADR: a native-UI
Rust framework (e.g. Dioxus native or Slint) with Kotlin/Swift shims for
platform audio, at the cost of not sharing the React component library with
the admin UI (tokens would still be shared via the generated Rust constants).

## Consequences

- Phases 0 and 1 are unaffected; `apps/` stays empty until the spike.
- The design system must work inside WebKitGTK (Linux), WebView2 (Windows),
  WKWebView (macOS, iOS) and Android System WebView. Glass effects rely on
  `backdrop-filter`; support and performance on each must be checked during
  the spike (see ADR 0008 for the fallback).

## Outcome

Accepted on 2026-12-08. The desktop app was built on Tauri 2 with the Rust
engine in-process: streaming, gapless playback, device choice and the Signal
Path work on Linux. The mobile parts of the spike (foreground service,
Android 14 bit-perfect USB) move to the start of Phase 3 and are verified on
devices there; macOS and iOS are deferred until test hardware is available.
