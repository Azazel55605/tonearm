"""Scoped HTTP client for the Tonearm server."""

import asyncio
import logging
from datetime import timedelta

import aiohttp
from homeassistant.config_entries import ConfigEntry
from homeassistant.const import CONF_TOKEN, CONF_URL
from homeassistant.core import HomeAssistant
from homeassistant.exceptions import ConfigEntryAuthFailed, HomeAssistantError
from homeassistant.helpers.aiohttp_client import async_get_clientsession
from homeassistant.helpers.update_coordinator import DataUpdateCoordinator, UpdateFailed
from homeassistant.util import dt as dt_util
from yarl import URL

DOMAIN = "tonearm"
_LOGGER = logging.getLogger(__name__)


def endpoint(value: str) -> URL:
    """Keep the supplied server's base path and avoid implicit redirects."""
    url = URL(value.strip())
    if (
        url.scheme not in {"http", "https"}
        or not url.host
        or url.user is not None
        or url.query_string
        or url.fragment
    ):
        raise ValueError("Invalid server URL")
    return url / "api/v1/home-assistant"


async def request(session, url, token, body=None):
    """Send only integration credentials. Never forward a token on redirects."""
    if not token.startswith("tah_") or len(token) != 47:
        raise ConfigEntryAuthFailed
    try:
        async with (
            asyncio.timeout(22 if body else 12),
            session.request(
                "POST" if body else "GET",
                url,
                headers={"Authorization": f"Bearer {token}"},
                json=body,
                allow_redirects=False,
            ) as response,
        ):
            if response.status in (401, 403) and body is None:
                raise ConfigEntryAuthFailed
            if body is not None and response.status == 204:
                return None
            if response.status != 200 or body is not None:
                raise UpdateFailed(f"Tonearm returned HTTP {response.status}")
            data = await response.json()
            if (
                not isinstance(data, dict)
                or not data.get("server")
                or not data.get("name")
                or not isinstance(data.get("outputs"), list)
                or not all(
                    isinstance(item, dict) and item.get("id")
                    for item in data["outputs"]
                )
            ):
                raise UpdateFailed("Invalid Tonearm response")
            return data
    except (TimeoutError, aiohttp.ClientError, ValueError) as err:
        raise UpdateFailed("Cannot reach Tonearm") from err


class Tonearm(DataUpdateCoordinator[dict]):
    """Serialize actions with an immediate refresh, without retrying commands."""

    def __init__(self, hass: HomeAssistant, entry: ConfigEntry):
        super().__init__(
            hass,
            _LOGGER,
            config_entry=entry,
            name=DOMAIN,
            update_interval=timedelta(seconds=5),
        )
        self._session = async_get_clientsession(hass)
        self._url = endpoint(entry.data[CONF_URL])
        self._token = entry.data[CONF_TOKEN]
        self.server = entry.unique_id
        self._commands = asyncio.Lock()
        self.updated = dt_util.utcnow()

    async def _async_update_data(self):
        data = await request(self._session, self._url, self._token)
        if data["server"] != self.server:
            raise ConfigEntryAuthFailed
        self.updated = dt_util.utcnow()
        return {output["id"]: output for output in data["outputs"]}

    async def command(self, output, action, **args):
        async with self._commands:
            item = self.data.get(output)
            if not self.last_update_success or not item or not item["available"]:
                raise HomeAssistantError("Tonearm player offline")
            body = {
                "output": output,
                "sessionId": item["sessionId"],
                "revision": item["revision"],
                "action": {"type": action, **args},
            }
            try:
                await request(self._session, self._url, self._token, body)
            except UpdateFailed as err:
                raise HomeAssistantError(
                    "Tonearm could not apply that action. Check the player."
                ) from err
            finally:
                await self.async_refresh()
