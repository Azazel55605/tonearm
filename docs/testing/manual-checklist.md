# Manual test checklist

Things automated tests and CI cannot prove. Tick them on real hardware before
calling a phase done, and note the device, OS and version you used.

## Phase 0

### Container on a NAS or Linux host

- [ ] `docker compose up -d` with `docker-compose.example.yml` (paths and ids adjusted).
- [ ] `docker ps` shows the container as `healthy` within a minute.
- [ ] `curl http://<host>:8350/healthz` returns `{"status":"ok",…}`.
- [ ] Files created in `./config` are owned by the configured `PUID:PGID`.
- [ ] `docker exec tonearm ps` shows `tonearm-server` running as that user, not root.
- [ ] `docker stop tonearm` finishes in under 2 seconds (clean SIGTERM handling).
- [ ] The `/music` mount is read-only: `docker exec tonearm touch /music/x` fails.
- [ ] On an arm64 NAS, the image pulls and starts without emulation warnings.

### Design language in target browsers and webviews

Open the gallery (`pnpm --filter @tonearm/design build`, then serve
`ui/packages/design/dist`) and check:

- [ ] Glass blur is visible (not plain dark boxes) in Chromium, Firefox and Safari.
- [ ] Scrolling the album grid stays smooth with glass panels on screen.
- [ ] With the OS "reduce transparency" setting on (macOS/iOS), glass turns opaque
      and the ambient light disappears.
- [ ] With "reduce motion" on, sheets and dialogs appear without sliding.
- [ ] Tab through the desktop frame: every control shows a focus ring, order is logical.
- [ ] Open the Signal Path sheet from the player bar: focus moves into it, Escape closes it,
      focus returns to the button.
- [ ] VoiceOver / TalkBack / Orca reads the trace as "Signal path, Bit-perfect…".

Webviews to check during the Phase 2 app-shell spike: WebKitGTK (Linux),
WebView2 (Windows), WKWebView (macOS, iOS), Android System WebView.
