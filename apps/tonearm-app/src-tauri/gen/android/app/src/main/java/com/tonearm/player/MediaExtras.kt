package com.tonearm.player

/** The current track's heart: whether it is a favourite and whether it can be changed. */
internal data class Heart(val on: Boolean, val enabled: Boolean) {
    companion object {
        fun read(value: ((String) -> Boolean)?): Heart? = value?.let { Heart(it("on"), it("enabled")) }
    }
}

/** A button next to the transport controls; [command] goes to `AudioBridge.control`. */
internal data class ExtraAction(val command: String, val label: String, val icon: Int)

/** Favourite, then shuffle. A heart that can't change is left out; receivers don't follow shuffle. */
internal fun extraActions(heart: Heart?, shuffle: Boolean, casting: Boolean): List<ExtraAction> = buildList {
    if (heart != null && heart.enabled) {
        add(if (heart.on) ExtraAction("favourite", "Remove from favourites", R.drawable.ic_media_favourite_on)
            else ExtraAction("favourite", "Add to favourites", R.drawable.ic_media_favourite))
    }
    if (!casting) {
        add(if (shuffle) ExtraAction("shuffle", "Turn shuffle off", R.drawable.ic_media_shuffle_on)
            else ExtraAction("shuffle", "Turn shuffle on", R.drawable.ic_media_shuffle_off))
    }
}


/** What the Quick Settings tile shows. With nothing loaded a tap opens the app. */
internal data class TileView(val active: Boolean, val subtitle: String?, val icon: Int, val description: String) {
    companion object {
        fun of(playback: WidgetPlayback?): TileView = when {
            playback == null -> TileView(false, null, R.drawable.ic_widget_play, "Open Tonearm")
            playback.playing -> TileView(true, playback.title, R.drawable.ic_widget_pause, "Pause")
            else -> TileView(false, playback.title, R.drawable.ic_widget_play, "Play")
        }
    }
}

/** One additional control for the car without moving the phone's two lock-screen actions. */
internal fun repeatAction(mode: String): ExtraAction = when (mode) {
    "all" -> ExtraAction("repeat", "Repeat one", R.drawable.ic_car_repeat_all)
    "one" -> ExtraAction("repeat", "Turn repeat off", R.drawable.ic_car_repeat_one)
    else -> ExtraAction("repeat", "Repeat all", R.drawable.ic_car_repeat)
}
