# Receivers: their own screen, status and a remote control page

## Problem

The app's Output device screen lists every local output first and the cast
receivers after them. On Linux the local list is long, so receivers are a long
scroll away. Receivers also only show whether a Tonearm session is active; there
is no sign of whether they are reachable or busy with another app.

Receivers are a different kind of thing from sound cards: the app controls a
session on them rather than sending sound to them. They get their own screen and
a page per receiver that becomes the remote control once connected.

AirPlay is out of scope here; the status model leaves room for it.

## Navigation

- Desktop sidebar, Playback group: "Output device" (this device's outputs only)
  and a new "Receivers" item below it.
- Mobile: the Output tab opens a chooser with two rows: "This device" (the
  current output's name) and "Receivers" (a count such as "2 available").
- Player bar output label: when a receiver is in use it opens that receiver's
  page; otherwise it opens the output dialog, which lists local outputs and ends
  with a "Receivers" row.

## Receivers list

One list, server receivers first, then receivers this app found.

Each row: cast icon, name, a line with protocol and source ("Chromecast · Via
server", "UPnP / DLNA · From this app") and the status badge on the right.

Order: the receiver in use, then Playing, Available, In use, Unknown, and
Offline last (dimmed). Within a group, by name.

Below the list: "Scan this network" and "Enter address" (as today).
Empty state: "Add a receiver in the server admin, or scan this network."

The list may later split into two sections if testing shows one list confuses.

## Receiver page

Header: name, status badge, protocol and source line.

One primary action by state:

| Status | Primary action | Notes |
|---|---|---|
| Available | Play here | Starts the current queue on the receiver |
| Playing (not connected) | Join | Joins the running Tonearm session |
| In use | Take over | Confirms first: "This stops what is playing on <name>." |
| Connected | Stop playback | Secondary: Disconnect (leave without stopping) |
| Offline | none | "Last seen <time>" and Check again |
| Unknown | Play here | Shown as "Checking…" until the first check |

While connected the page is the remote: the current track, a volume slider
(replaces the number field) and the receiver's queue (the existing queue view;
edits go to the receiver session as they already do).

Direct receivers (found by this app) say that playback stops when the app
closes; server receivers say that it continues and others can join.

## Status model

`playing | available | busy | offline | unknown`

- `playing`: a Tonearm session the host knows about is active on it (server:
  an active server session; app: this app's own direct session).
- Otherwise the receiver is checked:
  - UPnP: fetch the device description, then `GetTransportInfo`. PLAYING,
    PAUSED_PLAYBACK or TRANSITIONING means `busy`; anything else `available`.
  - Chromecast: connect and read `RECEIVER_STATUS`. No applications, or only
    the idle screen, means `available`; any other application means `busy`.
  - Any connection or protocol error means `offline`.
- `unknown` until the first check finishes.

`tonearm-cast` exposes `Device::check() -> Availability` used by both hosts.

Server: the saved-receiver list returns cached results immediately and starts a
background check for entries older than 15 seconds (one check per receiver at a
time). Each entry carries `status`, `checkedAt` and `lastSeen` (Unix ms, null
until known). `POST /cast/devices/{id}/check` checks now and returns the entry.

App: a `cast_check` command checks a receiver this app found; the list checks
them when shown and every 15 seconds while visible.

## Tokens

New `color.receiver` group: `playing`, `available`, `busy`, `offline`,
`unknown`, with light-theme values, added to the text and non-text contrast
checks on glass and the plinth.

Design guide: Signal Path colours describe audio quality; receiver colours
describe availability. Both always come with a text label. The accent stays for
focus, selection and the primary action.

## Testing

- `tonearm-cast`: UPnP checks against the loopback renderer (stopped, playing,
  unreachable); Chromecast status mapping from receiver-status replies.
- Server API: the list carries a status, and the check endpoint returns
  `available` for the test renderer and `playing` with an active session.
- UI: list order, primary action per status, take-over confirmation, the
  mobile chooser.
- Manual checklist: Chromecast busy with another app, UPnP renderers, offline
  receivers, joining from a second device.
