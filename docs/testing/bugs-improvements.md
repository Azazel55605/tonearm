# Bugs and Improvements

---

## Bugs found

### Server

- Cant click through albums (can click through artists but not actually open albums)
- Missing tiles view inside Albums (inside Folders view)
- Running library scan (with new additions) can skip tracks in local playback

### Desktop

- Missing tiles view inside Albums (inside Folders view)
- switching audio devices in the app can completly stop playback. not resuming until app restart
- 

### Mobile

- deffered -> App not finished

---

## Improvements

### Server

- Now Streaming needs controls on the server side
- Albums view only showing 200 Albums max -> maybe tabbed
- Move folder Management -> Keep the library as the main library, create a new Menu to manage library folders -> maybe put that part into the scan menu
- Ability to retrieve more info from users as well as edit profiles
- Glass design does not dynamically update (the glass outline)
- Needs more and proper animations
- replace native components with custom ones that fit the theme
- Performance of the webinterface should be improved (although its already pretty decent)

### Desktop

- Combine search into the Library Tab
- Albums view only showing 200 Albums max -> maybe tabbed
- Switch audio device in the bottom bar
- Quality bar can glitch over track length label when window is small but not small enough to trigger mobile layout
- Maybe a nice hover effect on the album cover
- visualizer capability
- Glass design does not dynamically update (the glass outline)
- Needs more and proper animations for more elements (tab selector and so on)
- replace native components with custom ones that fit the theme
- Performance of the webinterface should be improved -> Certain transitions have extreme lag (switching to currently playing, opening an album) -> i dont know if hardware acceleration is already a thing we do but could definetly improve rendering.

### Mobile

- deffered -> App not finished
