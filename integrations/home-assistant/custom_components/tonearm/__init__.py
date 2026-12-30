"""Local playback control for authorized Tonearm outputs."""

from homeassistant.config_entries import ConfigEntry
from homeassistant.const import Platform
from homeassistant.core import HomeAssistant
from homeassistant.helpers import config_validation as cv

from .coordinator import DOMAIN, Tonearm

CONFIG_SCHEMA = cv.config_entry_only_config_schema(DOMAIN)
PLATFORMS = [Platform.MEDIA_PLAYER, Platform.BUTTON]


async def async_setup_entry(hass: HomeAssistant, entry: ConfigEntry[Tonearm]) -> bool:
    """One shared snapshot per server, independent of the number of entities."""
    entry.runtime_data = coordinator = Tonearm(hass, entry)
    await coordinator.async_config_entry_first_refresh()
    await hass.config_entries.async_forward_entry_setups(entry, PLATFORMS)
    return True


async def async_unload_entry(hass: HomeAssistant, entry: ConfigEntry[Tonearm]) -> bool:
    """Remove entities and polling listeners."""
    return await hass.config_entries.async_unload_platforms(entry, PLATFORMS)
