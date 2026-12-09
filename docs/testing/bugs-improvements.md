# Bugs and Improvements

---

## Bugs / Issues

### Server

- Running library scan (with new additions) can skip tracks in local playback (fixed -> needs testing)

### Desktop

- shadow, glow and other effects sometimes get cut off on container edges when they should continue in the UI (fixed: the Library tab panels no longer clip -> needs testing)

### Mobile

- 

---

## Improvements

### Server

- Ability to retrieve more info from users as well as edit profiles (done: display names, rename, last active, sign-ins, sign out everywhere -> needs testing)
- Glass design does not dynamically update (the glass outline)
- Needs more and proper animations (started: page and tab entrances, sliding tab indicator)
- replace native components with custom ones that fit the theme (done: select, checkbox)
- Performance of the webinterface should be improved (although its already pretty decent)

### Desktop

- Maybe a nice hover effect on the album cover (done -> needs testing)
- visualizer capability
- Glass design does not dynamically update (the glass outline)
- Needs more and proper animations for more elements (tab selector and so on) (started: tab indicator slides, screens and tabs fade in)
- replace native components with custom ones that fit the theme (done: select, checkbox)
- Performance of the webinterface should be improved -> Certain transitions have extreme lag (switching to currently playing, opening an album) -> i dont know if hardware acceleration is already a thing we do but could definetly improve rendering. (changed: no more whole-page view transitions, GPU compositing forced in WebKitGTK -> needs testing)
- More player controls (shuffle, repeat + variations (shuffle full library, repeat song/category/...)) (done: shuffle, repeat all/one, Shuffle library -> needs testing)
- folders view -> better bread crumb path design (done -> needs testing)

### Mobile

- swiping on the album covers in the now playing view should have a bit of space between them (done -> needs testing on a phone)
