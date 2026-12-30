"""An output has a stable identity across disconnects and renames."""

from homeassistant.helpers.device_registry import DeviceInfo
from homeassistant.helpers.update_coordinator import CoordinatorEntity

from .coordinator import DOMAIN, Tonearm


class OutputEntity(CoordinatorEntity[Tonearm]):
    _attr_has_entity_name = True
    _attr_name = None

    def __init__(self, coordinator, output):
        super().__init__(coordinator)
        self.output = output
        self._attr_unique_id = f"{coordinator.server}-{output}"
        self._attr_device_info = DeviceInfo(
            identifiers={(DOMAIN, self._attr_unique_id)},
            manufacturer="Tonearm",
            name=self.view["name"],
            model="Player",
        )

    @property
    def view(self):
        return self.coordinator.data.get(self.output, {})

    @property
    def available(self):
        return super().available and self.view.get("available", False)

    async def command(self, action, **args):
        await self.coordinator.command(self.output, action, **args)
