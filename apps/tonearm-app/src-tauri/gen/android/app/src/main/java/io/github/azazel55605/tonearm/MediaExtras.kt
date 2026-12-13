package io.github.azazel55605.tonearm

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
