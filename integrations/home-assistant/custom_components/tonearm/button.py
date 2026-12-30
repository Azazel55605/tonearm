"""Expose the approved scenes and music cards as buttons for dashboards and automations."""

from homeassistant.components.button import ButtonEntity
from homeassistant.core import callback

from .entity import OutputEntity


async def async_setup_entry(hass, entry, async_add_entities):
    coordinator = entry.runtime_data
    added = set()

    @callback
    def update():
        new = []
        for output, player in coordinator.data.items():
            for kind in ("scene", "card"):
                for item in player.get(kind + "s", []):
                    key = (output, kind, item["id"])
                    if key not in added:
                        added.add(key)
                        new.append(ActionButton(coordinator, output, kind, item))
        if new:
            async_add_entities(new)

    entry.async_on_unload(coordinator.async_add_listener(update))
    update()


class ActionButton(OutputEntity, ButtonEntity):
    def __init__(self, coordinator, output, kind, item):
        super().__init__(coordinator, output)
        self.kind = kind
        self.key = item["id"]
        self._attr_icon = (
            "mdi:music-box" if kind == "scene" else "mdi:card-account-details"
        )
        self._attr_name = item["name"]
        self._attr_unique_id += f"-{self.kind}-{self.key}"

    @property
    def available(self):
        return super().available and any(
            s["id"] == self.key for s in self.view.get(self.kind + "s", [])
        )

    async def async_press(self):
        await self.command(self.kind, id=self.key)
