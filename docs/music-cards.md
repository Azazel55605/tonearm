# Music cards and Home Assistant

How music cards, room readers and Home Assistant pairings work. The
[app bridge](../apps/tonearm-app/src/musicCards.ts) exports the types and
functions below.
All HTTP paths below are relative to `/api/v1`. Management and phone playback
require a signed-in session with read and stream access. A card points to
the current selection on that server. Resolving or playing it requires a
connection, even if the music is downloaded.

## Where the screens are

| Surface | Entry and purpose |
| --- | --- |
| Album, owned playlist, saved radio station and synced scene menus | **Make music card…** opens the same editor with the selection filled in. |
| Desktop and phone **You → Music cards** | List my cards, scan or paste a code, preview, play, reassign, print several or revoke. Confirm reassignment and revocation separately. |
| Card details | Cover, name, actual selection, sharing, **Print or export**, and **Write NFC sticker** on supported phones. |
| Phone app root | Listen for QR results and incoming NFC or card links, including cold starts. Use the active output for physical scans. Keep incoming links on preview. |
| Android **Library** | Tap **Scan a music card** beside Downloads. Pick a destination when idle. Phones and tablets need no pairing. |
| **Settings → Music cards → Readers** | Pair a dedicated reader, change its current output and history settings or disconnect it. |
| Server admin **Music cards** | Find cards by owner, name, type or code. Rename, change what plays, share, make private, reprint or revoke. |
| Server admin **Integrations → Home Assistant** | Select outputs, controls, metadata and buttons. Issue or revoke a key. |

[`MusicCardsHost`](../apps/tonearm-app/src/CardsUi.tsx) holds the shared
editor and the confirmation sheet. The item menu, `Stations` and
`SceneSettings` open them through `useCardHost`. Offer cards for server content only. Skip device folders, provider streams,
playlists owned by other accounts, unsynced scenes and live radio broadcasts.
A saved station here means a **library radio station**.

## Create and manage

```ts
import { musicCards } from "./musicCards";

const card = await musicCards.create({
  selection: { type: "album", id: album.id },
  label: "Sunday morning",
  shared: false,
});
```

Use a numeric album ID or a string ID for `playlist`, `station` or `scene`.
Omit the label to use the current title. A custom label is a single line of
1–100 characters. Show **Only me and my paired readers** by default. Offer
**Also let other signed-in users on this server play this card**. Sharing
allows playback by someone with a copy of the code. It does not list the card
in other users' libraries or give them editing rights.

| Call | Route | Return |
| --- | --- | --- |
| `musicCards.list()` | GET `jukebox/cards` | Owner's summaries, newest update first, including unresolved cards. |
| `musicCards.create(draft)` | POST `jukebox/cards` | 201 with a preview. Create once when the user confirms. |
| `musicCards.preview(uriOrId)` | GET `jukebox/cards/{id}` | Read-only preview. |
| `musicCards.reassign(card, draft)` | PUT `jukebox/cards/{id}` | Sends the displayed revision and a complete replacement draft. Returns a new preview with the same URI. |
| `musicCards.revoke(id)` | DELETE `jukebox/cards/{id}` | 204. All printed copies and stickers stop resolving. |

Summaries have `id, uri, label, revision, mine, shared, updatedAt` (Unix ms)
and the owner gets `selection`. A preview adds
`info: {kind, title, subtitle, artworkId: number | null}`. Use `title`
alongside the printed label so the user can see what a reassigned card will do.
A 404 can mean private, revoked, deleted or wrong server. Keep owners' list
actions available to repair a missing target. For a 409, refresh and ask for
confirmation again. Never silently play a new revision.

## Print and export

Use a small three-step flow. Keep card creation separate from rendering so
changing the print options doesn't create more records.

1. **Cards** — Select cards, reorder them and set copy counts. Repeat IDs in
   print order. Up to 24 copies per job. Use one card size and style per job.
2. **Design** — Show size, artwork, style, paper and crop marks alongside a live
   sheet preview. Use a single-card preview for the style picker. For phones,
   keep the preview above the current set of controls.
3. **Export** — Show physical dimensions, sheet count and copies. Export the
   exact preview after the last request finishes. Disable export while stale.

| `format` | Finished size | A4 | US Letter | Single |
| --- | --- | ---: | ---: | ---: |
| `wallet` | 85.6 × 54 mm | 8 | 8 | 1 |
| `square` | 88 × 88 mm | 6 | 4 | 1 |
| `postcard` | 148 × 100 mm | 2 | 2 | 1 |

`style` can be `paper` (warm light), `ink` (dark) or `sleeve` (edge-to-edge
art). `paper` selects `a4`, `letter` or `single`. Single uses the actual card
size without crop marks. The first value in each set is the default.

Every card shows a record slipping out of its sleeve beside a tonearm, in
colours taken from the cover. The QR code is the record's label. Its modules
join into vertical level-meter bars, the three finder marks look like
turntables and a small spindle sits in the middle. Disabling artwork or
printing without a cover draws a ringed cover with an icon for the kind of card.

The code uses error correction level M, so the spindle and small scratches can
be recovered. Keep the plain label around it clear. After changing the drawing
in [face.rs](../crates/tonearm-server/src/api/jukebox/face.rs), run the
`styled_codes_scan` test. It decodes every size and style. To look at sheets,
set `CARD_PROOFS` to a folder as described in `print.rs`. Then scan a real print.

```ts
const sheet = await musicCards.print({
  cards: [card.id, card.id],
  format: "square",
  style: "sleeve",
  paper: "a4",
  cropMarks: true,
  artwork: true,
});
// After the user reviews and confirms this sheet
const savedPath = await musicCards.export(sheet);
```

`POST jukebox/print` accepts owned card IDs. It returns
`{html, widthMm, heightMm, pageWidthMm, pageHeightMm, pages, perPage}`.
The server embeds cover art and QR codes. If the card content exceeds 16 MB,
offer fewer copies or disable artwork. Discard out-of-order replies. Render
only inside `<iframe title="Print preview" sandbox="" srcDoc={sheet.html} />`.
Size the frame at `pageWidthMm * 96 / 25.4` CSS pixels and scale the wrapper
to fit. Keep the original HTML intact for export. Clear previews on logout.

- **Desktop** — `music_card_export` saves a unique self-contained HTML file to
  Downloads and returns its full path. Show the path and tell users to open
  it in a browser and choose **Print → Save as PDF** or a printer. Use
  actual size (100%), matching paper, no margins or browser headers and
  footers, and background graphics enabled.
- **Android** — The same command requests the system print dialog with the
  document's paper size. A null result acknowledges the request only. Let
  the user choose a printer or Save as PDF. Check custom paper support before
  printing. A4 or Letter with marks works for cutting out individual cards.

## Scan, confirm and play

A card carries `tonearm://card/<32 lowercase hex digits>`. It contains no
server URL, login, room or stream link. Pass pasted input through
`musicCardId(value)` to accept only that URI or a plain ID. Never navigate to
an arbitrary scan, switch accounts or start audio from an external link.

On Android, register `await androidMusicCards.subscribe(receive, failed)` once
at the app root and call the returned unsubscribe function on cleanup. It drains
the pending launch and processes later `music-card-changed` events. Hold a
pending preview ID until sign-in finishes. Gate buttons on
`await androidMusicCards.status()` and refresh on foreground.

| Interaction | Call or event |
| --- | --- |
| **Scan QR** | If `scanner`, call `androidMusicCards.scan()`. Camera access is requested on tap. The scanner uses [CameraX](https://developer.android.com/media/camera/camerax/analyze) and a local QR decoder. It keeps looking when it sees a code that isn't a Tonearm card. Offer paste when unavailable. |
| In-app QR scan or NFC sticker | `{type:"scan",id}` uses the active output if one is controlled or playing. Otherwise show the picker. |
| Deep link or pasted code | Open the preview and require a Play or Run action. External intents emit `{type:"preview",id}`. |
| **Write NFC sticker** | If `nfc && enabled`, call `androidMusicCards.write(card.id)`. Prompt to hold a blank writable sticker near the phone on `waiting`. |
| Existing Tonearm sticker | After a separate replacement confirmation call `write(card.id, true)` and tap again. Other NDEF data is refused. |
| Write finished | Handle `written` with the ID, `cancelled` or `error` with a message. Cancel with `androidMusicCards.cancel()` on dismissal. The write window lasts 30 seconds. |

Launch the app once before testing a sticker. The manifest uses a protected
NFC alias on [Android 17 and later](https://developer.android.com/develop/connectivity/nfc/nfc)
and a separate alias on earlier versions. QR links and normal app launches
go directly to the main activity.

While signed in and online, `MusicCardsHost` intercepts a physical scan when
the app controls a Connect player, group, shared receiver or direct cast, even
if the remote player is paused. With no remote, the local player must be
playing. Fetch the current card revision and the history preference, then
start on that output. Discard stale lookups on a second scan or output change.
If playback fails, offer a preview. An idle, offline or signed-out scan waits
for confirmation, even after connecting again.

For the picker, load `musicCards.preview(id)` and `musicCards.outputs()` (GET
`jukebox/outputs`). Offer **This device** explicitly with `null`, collapse
the duplicate `here` entry, and disable unavailable destinations. Keep the
returned `output` intact. It is `{type:"cast",device:number}` or
`{type:"connect",player:string}`, including browser players and Sendspin
groups. Preselect the current Connect player or shared receiver when opening
the sheet. Never fall back to another output when a selected room disappears.

On confirmation call `musicCards.play(preview, output, pauseHistory)`. It
posts `{revision,output,pauseHistory}` to `jukebox/cards/{id}/play`. Disable
repeat taps. Treat the response as a discriminated union.

| Result | Handling |
| --- | --- |
| `started` with `output` | The server already sent the command. Attach the normal remote controls without loading the queue again. |
| `tracks` with `ids` | For this device, use `cast.tracks` from `castBridge.ts` in ordered batches of at most 200, concatenate in order and call the local `playTracks` action. Skip unavailable tracks and handle an empty result. |
| `radio` with `station` | Start local library radio with `startRadio`. Shared card listeners and Sendspin groups receive a fresh, finite batch instead of the private seed. |
| `scene` with `id,definition` | Owner only. Check the current synced scene matches, preview with `scenes.preview` and use the existing guarded `scenes.run(view,id)` flow. Prompt to sync if it changed. |

An explicit **This device** leaves any previous cast. An active direct cast
uses the same track and radio results through the current cast player. A scene
that would switch to a different target requires confirmation.
Album and playlist cards use the current available tracks in order, up to 10,000.

Remote scenes on an owned Connect app require a matching synced current/local
scene, a compatible app and local playback. Saved receivers and Sendspin groups
accept only compatible transport and volume scenes. A transport scene needs a
queue. Scenes with DSP, timers, lighting, ceilings or ambient layers need the
native scene runner. Shared scene cards can only run on compatible server
outputs. Private scene definitions stay with the owner. For owned scenes,
the output's `scenes` array lists allowed choices.

## Server admin

The **Music cards** page requires a signed-in administrator. The playback
API and Home Assistant keep their usual access checks. An administrator
can manage someone else's private card without gaining playback access to it.
Reassignment changes what the existing code plays and preserves its owner.

| Call relative to `/api/v1/jukebox/admin` | Purpose |
| --- | --- |
| GET `cards?q=&offset=0` | Up to 24 results with username, assignment and sharing. A missing assignment has null `info`. Use `next` for the next offset. |
| GET `cards/{id}/choices?kind=playlist&q=&offset=0` | Albums or the owner's playlists, stations and synced scenes. Returns names and IDs without private scene definitions or radio seeds. |
| PUT `cards/{id}` | Send `{revision,label,shared}`. Include `selection` only for an explicit reassignment. Renaming or disabling sharing works even after an item disappears. |
| DELETE `cards/{id}?revision=…` | Revoke all copies after confirmation. A stale revision on edit or revoke returns 409. |
| POST `print` | Uses the same job and self-contained print document as the app. Reprinting leaves the code, sharing and revision unchanged. |

## Pairings and room readers

Use `musicCards.pairings()` (GET `jukebox/pairings`) for this account.
Filter the list by `policy.type`. Call `musicCards.pair(policy)` (POST the
policy directly to that path) and display the returned key **once**. The
201 response contains `{id, createdAt, policy, token}`. Subsequent reads omit
the token. Never log the token, store it in app preferences or print it on
a card. `musicCards.unpair(id)` deletes `jukebox/pairings/{id}` and returns
204. Replace a Home Assistant pairing to change its permissions. Restoring
a server backup requires pairing again.

Only dedicated readers need a key. The signed-in owner can change a reader's
output, name or history preference with `musicCards.updateReader(id, policy)`
(PUT `jukebox/pairings/{id}`). The key stays valid. The sequence advances
and a held tag must be removed before the next start. A reader key can only
submit scans for the current output.

```ts
const reader = await musicCards.pair({
  type: "reader",
  name: "Kitchen reader",
  output: selected.output,
  pauseHistory: false,
});
```

On the reader computer, run the [reader](../integrations/reader/reader.py)
from the repo. Use the server's reachable base URL, preferably HTTPS. It
prompts for the `tar_` key, or reads `TONEARM_READER_KEY` from its environment.

```sh
# Manual test. One card URI per line, then a blank line for removal.
python3 integrations/reader/reader.py http://tonearm.local:8350

# USB QR scanner that types a complete line per scan
python3 integrations/reader/reader.py http://tonearm.local:8350 --scanner

# USB NFC reader compatible with nfcpy
python3 -m venv .venv-reader
.venv-reader/bin/python -m pip install -r integrations/reader/requirements.txt
.venv-reader/bin/python integrations/reader/reader.py http://tonearm.local:8350 --nfc usb
```

The scanner ignores identical scans less than two seconds apart. NFC requires
physical removal before another play. A reader acts for the pairing owner
and has no general library or control API.

For other reader implementations use `Authorization: Bearer <reader key>`
on GET and POST `jukebox/reader`. GET returns
`{serverMs,sequence,present,action}`. POST a presentation or removal with
`{sequence,observedAt,card}`, using the prior sequence plus one, Unix ms
within ten seconds of server time, and the URI or null. Use the original
event time. A held card does not restart. A failed presentation can consume
the sequence too. Read state again after an error and require removal and
a new scan. Do not retry playback or replay events after a disconnect.

## Server admin

[HomeAssistant.tsx](../ui/packages/admin/src/pages/HomeAssistant.tsx) is the
screen and [integrations.ts](../ui/packages/admin/src/integrations.ts) has its
typed methods. They use the same HTTP contracts as the apps through the browser's signed-in session. Only an administrator
may create a Home Assistant pairing.

1. Fetch GET `/jukebox/pairings`, GET `/jukebox/outputs` and GET
   `/jukebox/cards`. Display the administrator's Home Assistant pairings and
   offer **Pair Home Assistant**. Require a name and 1–32 different
   available outputs.
2. For each output show state access, independent opt-ins for transport,
   metadata and volume (when `volume` is true), and two optional button
   lists. Start with read-only state. Use the output's own `scenes` array
   (up to 64) and the admin's non-scene cards (up to 32, by ID and revision).
   Show the effect of each button. A scene may adjust playback or volume even
   when standalone control is disabled. A card can replace the queue.
3. POST the policy to `/jukebox/pairings`. For example, a kiosk with
   transport and volume but no track details could use the following body.
   Replace the example player with the exact returned target.

```json
{
  "type": "homeAssistant",
  "name": "Home Assistant",
  "outputs": [
    {
      "output": { "type": "connect", "player": "player-id-from-directory" },
      "transport": true,
      "volume": true,
      "metadata": false,
      "scenes": [],
      "cards": []
    }
  ]
}
```

4. Show the server base URL and one-time `tah_` key with separate copy
   buttons. The URL must be reachable from Home Assistant. Include the
   [installation steps](../integrations/home-assistant/README.md).
5. List granted permissions by output and offer **Revoke** via DELETE
   `/jukebox/pairings/{id}`. An edited card needs fresh permission.
   Scene grants refer to the current compatible scene by ID. Removing
   administrator rights disables Home Assistant keys.

The Home Assistant integration handles GET and POST `/home-assistant` with
its own key. It polls one snapshot every five seconds and refreshes after
actions. Commands check the selected output, session and revision. The
admin UI should never send commands with that key.

See the [physical checks](testing/manual-checklist.md#home-assistant-and-music-cards)
before releasing the feature.
