# UI audit

Findings from a pass over the desktop app, phone app, TV app, admin and browser player on
1 January 2027, and what has been done about them. Functional bugs are tracked in
[bugs-improvements.md](bugs-improvements.md).

The audit ran in desktop Chromium with a generated library of 72 albums. The app used a stand-in
for its native layer, and the TV app used its demo data. **Real phones, TVs, receivers and the
installed Linux and Windows apps were not tested.** A ticked box means the fix passed a local check
in that setup. Device checks belong in the [manual checklist](manual-checklist.md).

## High: broken, misleading, or able to take the app down

- [x] **UI-01 · Play covers the mixer options.** _Phone._ In Ambient sound → Mixer at 390 px, the Play button hides the top of the “Options · 60 min · Auto” line.
  **Fix:** Give the options line its own row in the play bar. (`Ambient.tsx:727, app.css:3046`)
  **Done:** The panel around the mixer scrolled as well as the page, so Play never stuck in place, and its see-through bar showed the text behind it. Only the page scrolls now, and the bar is solid.
- [x] **UI-02 · The offline library gives the wrong advice.** _Desktop, Phone._ With nothing downloaded it says “Add a music folder in the server’s admin page”, though the server can’t be reached.
  **Fix:** Say “Nothing downloaded yet” and offer Go online or This device. Check Artists and Folders too. (`screens.tsx:1016`)
- [x] **UI-03 · One failing component blanks the whole window.** _All surfaces._ There is no error boundary anywhere. Bad data in one settings section removed everything, including the player controls.
  **Fix:** Put a boundary around each page and keep the player outside it. Show “This page couldn’t open” with Try again. (`TonearmApp.tsx, admin App.tsx`)
  **Done:** Checked with unit tests, not by breaking a page in the browser.
- [x] **UI-04 · Album actions disappear behind the player.** _TV._ On an album, Play next is tight and Add to queue is cut in half by the player strip.
  **Fix:** End the column above the strip, or put the secondary actions in one row. (`TvCollection.tsx, tv.css`)
  **Done:** The column did scroll, but nothing showed it. The cover is smaller on short screens, Add to queue fits, and anything below fades out.

## Medium: gets in people's way

- [x] **UI-05 · Four pages have no Back button.** _Phone._ Ambient sound, Output device, Receivers and Tonearm Connect rely on the system gesture. Favourites, History and Discover show a button.
  **Fix:** Use the same Back wrapper for all of them. (`TonearmApp.tsx:1815, 2102`)
- [x] **UI-06 · Raw technical errors reach people.** _Desktop, Phone, Admin._ Unexpected failures are shown as they are, for example “No such file or directory (os error 2)” in Backups.
  **Fix:** Show a plain sentence with the next step, and keep the original under Details. (`bridge.ts errorText(), Backups.tsx`)
  **Done:** Unexpected errors show “Something went wrong. Try again.” and the original goes to the console. There is no Details view. Backups drops the error number.
- [x] **UI-07 · Many touch targets are under 44 px.** _Phone._ More, heart, remove and map zoom are 32 px. View tabs and Signal Path are 36, Add tag is 30, and credit links are 23.
  **Fix:** Keep the drawn size and enlarge the touch area on coarse pointers. (`components.css:198`)
  **Done:** Small buttons, tabs and credit links now measure at least 44 px on touch screens; Add tag’s touch area reaches beyond its outline.
- [x] **UI-08 · Admin pages have no address.** _Admin._ Refreshing or pressing browser Back loses your place, and a page can’t be bookmarked.
  **Fix:** Keep the page in the URL. (`admin App.tsx`)
- [x] **UI-09 · Favourites and History have no covers.** _Desktop, Phone._ Discover, playlists and the queue show covers. Favourites also leaves an empty number column.
  **Fix:** Pass artwork to these rows and remove the empty column. (`You.tsx:503, 629`)
- [x] **UI-10 · Favourites has too many rows of controls.** _Desktop, Phone._ Tabs, Keep offline and Play/Shuffle each take a row, and the less important action comes first.
  **Fix:** Use one toolbar with Play first and Keep offline last. (`You.tsx:429`)
- [x] **UI-11 · Long playlist names break the sidebar.** _Desktop._ Names wrap to three lines and are cut through the middle at the scroll edge.
  **Fix:** Use one line with an ellipsis and a tooltip, and fade the scroll edge. (`components.css:1468`)
- [x] **UI-12 · The album header feels cramped.** _Phone._ The cover is small and the buttons wrap into two uneven rows.
  **Fix:** Use a large centred cover, one full-width Play button and a row of icons. (`screens.tsx, app.css:1236`)
  **Done:** The cover sits beside the title, with one row of buttons below.
- [x] **UI-13 · Format badges squeeze out artist names.** _Phone, Browser player._ On three-column grids the artist shrinks to “Ansel…” or “The No…” beside “16/44.1”.
  **Fix:** Hide the badge on narrow cards, or show it only for high-resolution albums. (`components.css album card`)
- [x] **UI-14 · Search puts four rows of controls above results.** _Phone._ Albums, Artists and Folders also stay visible, though they don’t affect the results.
  **Fix:** Collapse filters into one button while searching. (`screens.tsx`)
  **Done:** The Albums, Artists and Folders tabs and their filters hide while results show. The source and “Everything / Tracks and lyrics” choices stay.
- [x] **UI-15 · Two scrollbars side by side in the mixer.** _Desktop, Phone._ The sound list scrolls inside a page that also scrolls.
  **Fix:** Let only one of them scroll at each width. (`app.css, mixer pane`)
  **Done:** The page has the only scrollbar. On desktop the sound list still scrolls on its own, with a fade instead of a bar.
- [x] **UI-16 · Settings opens part-way down.** _TV._ Focus starts on Output, so the first heading is scrolled out of view.
  **Fix:** Scroll to the top when the first item gets focus. (`TvSettings.tsx`)
  **Done:** Focus starts on the first setting, so the page opens at the top.
- [x] **UI-17 · Rows are cut by the player strip.** _TV._ Artist names under the first row are sliced on Home.
  **Fix:** Fade the bottom edge or snap rows above the strip. (`tv.css`)
  **Done:** The edge already faded. Smaller cards above leave room for the names under the first row at 960 × 540.
- [x] **UI-18 · Loading is plain text in most places.** _Desktop, Phone._ Playlists, albums and streaming show “Loading…”, then the layout jumps. The TV already has placeholder tiles.
  **Fix:** Share one skeleton for grids and one for rows. (`screens.tsx, Streaming.tsx, PlaylistsUi.tsx`)

## Low: polish

- [x] **UI-19 · Empty pages come in three styles.** _Desktop, Phone._ Some are plain left-aligned text, some centred text, some centred with an icon.
  **Fix:** Use the shared EmptyState everywhere, with one action. (`You.tsx, Receivers.tsx, Ambient.tsx`)
- [x] **UI-20 · Library sorting wastes a row.** _Desktop._ The “Sort by” label sits above its menu and pushes the grid down.
  **Fix:** Put the label inside the control and share the row with the count. (`screens.tsx:1024`)
- [x] **UI-21 · Settings titles repeat.** _Desktop._ “Playback” can appear as category, heading and card title. Library, Privacy and Music cards are nearly empty.
  **Fix:** Drop repeated card titles and merge the smallest categories. (`Settings.tsx`)
  **Done:** Settings no longer repeats the category above its first card. The smallest categories have not been merged: that is a choice about where people look for things.
- [x] **UI-22 · The queue never shows the current track.** _Desktop._ It starts at the next song under “Continuing from your queue”.
  **Fix:** Pin the playing track at the top and call the rest “Up next”. (`Now Playing queue`)
- [x] **UI-23 · Now Playing shows leftovers when idle.** _Desktop, Phone._ It says “No lyrics for this track”, and phone Details shows “0 B”.
  **Fix:** Show one “Nothing playing” state for all tabs. (`Lyrics.tsx:51, Details.tsx`)
- [x] **UI-24 · The sleep button doesn’t match its neighbours.** _Desktop._ The other round buttons have a background; the moon doesn’t.
  **Fix:** Use the same button variant. (`NowPlayingControls.tsx`)
- [x] **UI-25 · Album tracks stop short of the page width.** _Desktop, Browser player._ The list ends around 880 px while credits use the full width.
  **Fix:** Use one content width for both. (`app.css album`)
  **Done:** Hidden buttons at the end of each row held the space. They now take the place of the length while the row is pointed at, and More stays visible.
- [x] **UI-26 · Build a mix has unfinished details.** _Desktop._ “Why this track?” uses the browser’s triangle and an underline. “No fade” repeats on every row.
  **Fix:** Use the shared chevron and show fades only when there is one. (`MixBuilder.tsx:332`)
- [x] **UI-27 · Some sliders look like progress bars.** _Desktop, Phone._ Balance has no handle until you hover or focus it, so it doesn’t look adjustable.
  **Fix:** Always show the handle on settings sliders and on touch screens. (`components.css:464`)
- [x] **UI-28 · The You page has loose ends.** _Phone._ “363 new” wraps in its tile, five tiles leave a hole, and the Playlists title is squeezed.
  **Fix:** Shorten it to a number and use a layout that fits five. (`You.tsx`)
- [x] **UI-29 · Hidden tabs give little hint.** _Phone, Admin._ “Tags” in Discover and “Health” in admin sit off screen with a scrollbar under the tabs.
  **Fix:** Fade the edge, hide the scrollbar and scroll the active tab into view. (`tabs styles`)
- [x] **UI-30 · Map buttons cover the map.** _Desktop, Phone._ Explore’s zoom controls sit on top of map dots.
  **Fix:** Move them to a corner with a backing surface. (`Explore.tsx`)
- [x] **UI-31 · Dates use different formats.** _Desktop, Phone, TV, Admin._ History is fixed to British style, while admin and TV follow the device (“Jan 1, 2027, 2:47 PM”).
  **Fix:** Share one formatter that follows the device. (`listening.ts:306`)
- [x] **UI-32 · Pages shift sideways slightly.** _Admin._ Content moves about 6 px between pages with and without a scrollbar.
  **Fix:** Add scrollbar-gutter: stable. (`admin styles`)
- [x] **UI-33 · Important things look ordinary.** _Admin._ Needs attention has no icon or emphasis, providers mostly share one icon, and “Server” is repeated above every title.
  **Fix:** Give attention items an icon and tone, providers their own glyph, and remove the label. (`Overview.tsx, Providers.tsx`)
- [x] **UI-34 · Long folder paths break mid-word.** _Admin._ Monospace paths wrap anywhere inside narrow cards.
  **Fix:** Shorten the middle and show the full path on hover or tap. (`Overview.tsx`)
  **Done:** Paths break after slashes only.
- [x] **UI-35 · Pages lack titles and the menu lacks names.** _TV._ Home, Library and Discover have no title. Menu icons show names only once the menu has focus.
  **Fix:** Add titles. Consider a label beside the current icon. (`TvLibrary.tsx, tv.css:54`)
  **Done:** Library and Discover have titles. Home keeps a hidden one, because a visible title pushed the album names off a 960 × 540 screen. Menu names still appear on focus.
- [x] **UI-36 · The full-screen button wraps alone.** _TV._ In Now Playing it drops to a second row under four other buttons.
  **Fix:** Make Scenes or full screen icon-only so all five fit. (`TvNowPlaying.tsx:215`)
  **Done:** Full screen moved to the end of the playback row.
- [x] **UI-37 · Some styling bypasses the tokens.** _All surfaces._ Animation times, blurs and shadow colours are written by hand, and the phone layout starts at 760 px in the app but 720 in admin.
  **Fix:** Move them into tokens and agree on a small set of breakpoints. (`components.css:136, 712, 1698, 2354`)
  **Done:** Repeating animations and cover glows use tokens, and the phone layout starts at 760 px everywhere. A few fixed highlights on buttons and the kiosk turntable’s own shadows stay as they are.

## Performance

Main-thread work while a track plays, in ms per second, from single four-second runs of the
production build at 1440 × 900 during the audit:

| Screen | ms per second |
| --- | --- |
| Album page | 65.5 |
| Album page, level meter frozen | 11.5 |
| Library | 14.7 |
| History | 12.7 |
| Settings | 18.3 |
| Now Playing | 15.3 |
| Visualizer (draws continuously) | 85.4 |

After the fixes, both versions were built and measured the same way, twice each:

| Measurement | Before | After |
| --- | --- | --- |
| Album page while playing, ms per second | 65.2, 59.3 | 22.1, 24.9 |
| Opening Settings, ms | 63, 60 | 54, 50 |
| Opening Library, ms | 97, 102 | 97, 99 |
| Opening History, which now has covers, ms | 116, 104 | 111, 116 |

- [x] **UI-P1 · The playing row's level meter repaints every frame.** It animates `background-size`. Animate `transform` instead.
- [x] **UI-P2 · Startup sends requests twice.** Albums, playlists, favourites and personal data: 11 requests where 7 would do.
  **Done:** In the production build each request is sent once. Favourites is asked once for each library.
- [x] **UI-P3 · Polling continues in hidden windows.** Admin Now streaming asks every 3 seconds, and Receivers keeps its timers.
- [x] **UI-P4 · Settings builds every category on opening.** About 100 ms here, against about 50 ms for Library.
  **Done:** A category is built when first opened; searching builds them all.

## Visual ideas

Additions, not repairs, all built since the audit. Each respects reduced motion and the design guide: one moving thing at
a time, and nothing loops unless music plays.

- [x] **Turn Stats into something worth opening.** Covers for top albums and round pictures for artists. Listening by day as bars, and by hour as a heat map. Totals count up once when the page opens.
  **Done:** A year and longer shows months. Hours come from the server, so an older server shows no charts.
- [x] **Give albums and artists a real header.** A soft wash of the cover’s own light behind the title. A mosaic of covers for artists without a picture. The header shrinks to a slim bar as you scroll.
  **Done:** The light is capped so text stays readable on any cover. Tonearm keeps no artist pictures, so the mosaic is always used.
- [x] **Light up the TV.** Carry Now Playing’s album light onto every page. Let the focused cover slowly tint the background. A larger cover on the album page.
  **Done:** The light follows the focused cover, then the page’s own, then what plays.
- [x] **A record at rest.** When nothing plays, show a still record with the tonearm parked. Pressing Play lowers the arm once. Reuse the record already drawn for the kiosk.
  **Done:** Shown in Now playing, the player bar and the phone’s mini player, and shared with the kiosk.
- [x] **Skeletons and gentle arrivals.** Placeholders that match the final layout. The first visible row of covers fades up in sequence. Only on first load, never while scrolling.
  **Done:** Albums and Artists in the Library arrive this way once per start of the app.
- [x] **Small rewards for actions.** The heart pops once when added. The download ring closes into a tick. Added songs fly to the queue button. Play appears on a cover on hover.
  **Done:** There is no queue button outside Now playing, so songs fly to the player’s cover.
- [x] **A waveform seek bar.** Show the track’s shape where analysis already exists. Mark chapters and loops on it. Keep the plain line as the fallback.
  **Done:** The waveform and A–B marks were already there; chapters of tracks over ten minutes are new.
- [x] **A Signal Path that tells its story.** On a new track, light travels once from file to output. Stages that change the sound pause in their status colour.
  **Done:** In the compact trace.
- [x] **Softer edges.** Fade lists and tab strips where they scroll. A thin highlight on glass when content passes underneath.
  **Done:** The highlight is on the phone’s floating player and on the slim page header.
- [x] **Bring the admin to life.** Now streaming with covers, progress and a small meter. Recent covers as a faint backdrop on Overview. A distinct glyph for each provider.
- [x] **Draw the devices.** Simple line drawings for speakers, TVs and headphones in Output and Receivers. The active one gets a quiet glow while music plays.
  **Done:** The drawing is guessed from the device’s name.

## Second pass

The parts the first pass left out: the equaliser and card editor dialogs, the separate visualizer window,
the Listening Room, a paired kiosk, a joined guest room, the mini player while playing, and the light theme
on phone and admin. Checked in Chromium, and the two desktop windows also in WebKitGTK. The kiosk and the
guest room ran on sample replies instead of real playback. Nothing here was tested on a phone, TV or tablet.

- [x] **S1 · Long names pushed the mini player’s buttons out of its window.** Pin, Close and Open Tonearm
  were cut off or gone. **Done:** titles and the output’s name shorten instead.
- [x] **S2 · The same in the visualizer window.** Pause and Fullscreen went missing.
  **Done:** fixed the same way.
- [x] **S3 · Visualizer bars could vanish.** A white cover gave near-white bars on the light theme; a black
  one does the same on the dark theme. **Done:** the cover’s colour moves towards the text colour until it
  has a contrast of 3 with the page.
- [x] **S4 · The visualizer window was blank with nothing playing.** **Done:** it says so, and what to do.
- [x] **S5 · Long titles pushed the kiosk’s view buttons off the screen.** **Done:** titles shorten to three
  lines, fewer on small screens. The status also has more room on a phone.
- [x] **S6 · The parametric EQ table was cramped.** Every type read “P…” and the Gain and Q boxes touched.
  **Done:** columns share the width by need.
- [x] **S7 · The graphic EQ’s values ran together on a phone.** **Done:** whole numbers drop the “.0”.
- [x] **S8 · Make music card opened on an empty list.** **Done:** it starts with the newest albums.
- [x] **S9 · The Listening Room scrolled on a short window.** Only the cover’s glow was spilling over.
  **Done:** it scrolls only where the controls may not fit.

No problems found in the guest room, or in the light theme on phone and admin.

## Third pass: smoothness

Performance in the engines the apps really use, and how screens, dialogs and notices come and go. Measured on
an Android phone with a 120 Hz screen, in Chrome with the production build of the phone interface, and in
WebKitGTK for the Linux app. The installed Android app, a TV and a Chromecast were not measured.

Frames drawn on the phone in 1.5 seconds with music playing, and style work after starting a track:

| Measurement | Before | After |
| --- | --- | --- |
| Album page, frames drawn | 182 | 13 |
| Now Playing, frames drawn | 182 | 81 |
| Style work after starting a track, ms | 529 | 215 |

The background drift was slowed once more after this run, and the transitions and the ambient screen below
came later; none of these have been measured on the phone. Scrolling the library held about 121 frames per
second before any change. WebKitGTK used 7 to 15 % of one processor core before and after, and about 19 %
with an ambient picture across the whole window.

- [x] **M1 · Small movements kept the phone drawing at full speed.** The playing row’s level meter and the
  drifting background drew every frame. **Done:** both move in steps.
- [x] **M2 · A track change restyled the whole page for every frame.** Up to 1,152 elements inherit the
  cover’s colours. **Done:** the colours change in six steps.
- [x] **M3 · Closing was abrupt.** Dialogs, sheets, notices and the Listening Room vanished in one frame.
  **Done:** they fade out, and the page behind a dialog dims gradually when it opens.
- [x] **M4 · Back removed the page at once on a phone.** **Done:** it slides away, as with a swipe.
- [x] **M5 · Tabs always arrived from the same side.** **Done:** they come from the side they’re on, and
  Library arrives like the others.
- [x] **M6 · Menus lost their opening animation.** A newer animation had the same name. **Done:** renamed.
- [x] **M7 · Play, pause and folded details switched in one frame.** **Done:** the icon grows in, and details
  unfold where the engine supports it.
