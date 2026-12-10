# Item menu for tracks, albums, artists and folders

One menu, opened by right-click or long-press, holds what can be done with a
library item. It replaces hunting for buttons on detail pages and gives phones
room in track rows.

## Actions

Actions that don't apply to the kind of item are left out, not disabled.

| Action | Track | Album | Artist | Folder |
|---|---|---|---|---|
| Play | from this track on, in the list it was opened from | ✓ | all albums | everything inside, subfolders included |
| Shuffle | – | ✓ | ✓ | ✓ |
| Play next | ✓ | ✓ | ✓ | ✓ |
| Add to queue | ✓ | ✓ | ✓ | ✓ |
| Go to album | ✓ | – | – | – |
| Go to artist | ✓ (album artist) | ✓ | – | – |
| Show in folder | ✓ | ✓ (folder of its first track) | – | – |
| Download | disabled, "Coming later" until Downloads exist | ✓ | ✓ | ✓ |
| Info | track details (the Now playing details) | artist, year, tracks, length, format | albums, tracks | location, tracks |

Groups, separated by a hairline: play actions, navigation, Download and Info.

## Opening it

- Desktop: right-click opens a compact menu at the pointer, opaque like select
  menus. A "⋯" button appears on hover and focus of rows and cards, and the
  Menu key or Shift+F10 opens the menu for the focused item. Track rows keep
  their Play next and Add to queue buttons.
- Phone (narrow layout) and touch: long-press (450 ms, short vibration) opens a
  bottom sheet with the item's cover, title and subtitle, then the actions as
  large rows. Swipe down closes it. Track rows show one "⋯" button instead of
  the two queue buttons.
- Moving more than 10 px cancels a long-press, so scrolling never opens it; the
  tap that ends a long-press doesn't also open or play the item.
- Detail pages (album, artist, folder header) get a "⋯" button next to their
  primary action.

## Server additions

- `GET /artists/{id}/tracks`: the artist's tracks in album order.
- `GET /library/folders/tracks?root=&path=`: every track under a folder,
  subfolders included, in folder then album order; at most 5000.
- `GET /tracks/{id}/folder`: the library folder a track is in, as
  `{ rootId, path, name }` (path relative to the library folder, never the
  server's disk path).

## Pieces

- Design system: `ItemMenu` (compact menu or sheet, keyboard navigation with
  arrows, Home, End and Escape) and `useMenuTrigger` (right-click, long-press,
  Menu key). `AlbumCard` and `TrackRow` take an optional `onMenu`.
- App: `ItemMenu.tsx` builds the actions for an item, loads its tracks when
  needed, and shows the Info dialog. One menu host lives in `TonearmApp`;
  screens open it through a context.
- Errors from loading tracks show in the menu's place as a short message
  dialog.

## Later

The Downloads section gets its own design; until then Download is shown
disabled so the menu doesn't change shape when it arrives.
