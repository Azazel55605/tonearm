"""Tonearm media players. A missing capability never implies a software fallback."""

from homeassistant.components.media_player import (
    MediaPlayerEntity,
    MediaPlayerState,
    MediaType,
    RepeatMode,
)
from homeassistant.components.media_player import MediaPlayerEntityFeature as Feature
from homeassistant.core import callback

from .entity import OutputEntity

CONTROLS = {
    "pause": Feature.PAUSE,
    "play": Feature.PLAY,
    "stop": Feature.STOP,
    "previous": Feature.PREVIOUS_TRACK,
    "next": Feature.NEXT_TRACK,
    "volume": Feature.VOLUME_SET,
    "mute": Feature.VOLUME_MUTE,
    "seek": Feature.SEEK,
    "repeat": Feature.REPEAT_SET,
    "shuffle": Feature.SHUFFLE_SET,
}


async def async_setup_entry(hass, entry, async_add_entities):
    coordinator = entry.runtime_data
    added = set()

    @callback
    def update():
        new = [
            key
            for key, view in coordinator.data.items()
            if key not in added and view["available"]
        ]
        if new:
            added.update(new)
            async_add_entities([Player(coordinator, key) for key in new])

    entry.async_on_unload(coordinator.async_add_listener(update))
    update()


class Player(OutputEntity, MediaPlayerEntity):
    _attr_media_content_type = MediaType.MUSIC

    @property
    def state(self):
        return {
            "paused": MediaPlayerState.PAUSED,
            "playing": MediaPlayerState.PLAYING,
            "stopped": MediaPlayerState.IDLE,
        }.get(self.view.get("state"))

    @property
    def supported_features(self):
        flags = Feature(0)
        for action in self.view.get("controls", []):
            flags |= CONTROLS.get(action, Feature(0))
        return flags

    @property
    def track(self):
        return self.view.get("track") or {}

    @property
    def media_title(self):
        return self.track.get("title")

    @property
    def media_artist(self):
        return self.track.get("artist")

    @property
    def media_album_name(self):
        return self.track.get("album")

    @property
    def media_duration(self):
        return round(self.track["durationMs"] / 1000) if self.track else None

    @property
    def media_position(self):
        return int(self.view["positionMs"] / 1000) if self.track else None

    @property
    def media_position_updated_at(self):
        return self.coordinator.updated if self.track else None

    @property
    def volume_level(self):
        value = self.view.get("volume")
        return value / 100 if value is not None else None

    @property
    def is_volume_muted(self):
        return self.view.get("muted")

    @property
    def repeat(self):
        return RepeatMode(self.view["repeat"]) if "repeat" in self.view else None

    @property
    def shuffle(self):
        return self.view.get("shuffle")

    async def async_media_play(self):
        await self.command("play")

    async def async_media_pause(self):
        await self.command("pause")

    async def async_media_stop(self):
        await self.command("stop")

    async def async_media_next_track(self):
        await self.command("next")

    async def async_media_previous_track(self):
        await self.command("previous")

    async def async_media_seek(self, position):
        await self.command("seek", positionMs=round(position * 1000))

    async def async_set_volume_level(self, volume):
        await self.command("volume", level=round(volume * 100))

    async def async_mute_volume(self, mute):
        await self.command("mute", muted=mute)

    async def async_set_repeat(self, repeat):
        await self.command("repeat", mode=repeat.value)

    async def async_set_shuffle(self, shuffle):
        await self.command("shuffle", enabled=shuffle)
