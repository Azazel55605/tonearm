"""Pair using a key restricted to outputs chosen in Tonearm admin."""

import voluptuous as vol
from homeassistant import config_entries
from homeassistant.const import CONF_TOKEN, CONF_URL
from homeassistant.exceptions import ConfigEntryAuthFailed
from homeassistant.helpers import selector
from homeassistant.helpers.aiohttp_client import async_get_clientsession
from homeassistant.helpers.update_coordinator import UpdateFailed

from .coordinator import DOMAIN, endpoint, request


class TonearmFlow(config_entries.ConfigFlow, domain=DOMAIN):
    """One config entry per server. A new key may replace an expired grant."""

    VERSION = 1

    async def async_step_user(self, user_input=None):
        return await self._form("user", user_input)

    async def async_step_reconfigure(self, user_input=None):
        return await self._form(
            "reconfigure", user_input, self._get_reconfigure_entry()
        )

    async def async_step_reauth(self, entry_data):
        return await self.async_step_reauth_confirm()

    async def async_step_reauth_confirm(self, user_input=None):
        return await self._form("reauth_confirm", user_input, self._get_reauth_entry())

    async def _form(self, step, user_input, entry=None):
        errors = {}
        if user_input is not None:
            data = {key: value.strip() for key, value in user_input.items()}
            try:
                view = await request(
                    async_get_clientsession(self.hass),
                    endpoint(data[CONF_URL]),
                    data[CONF_TOKEN],
                )
            except ValueError:
                errors[CONF_URL] = "invalid_url"
            except ConfigEntryAuthFailed:
                errors["base"] = "invalid_auth"
            except UpdateFailed:
                errors["base"] = "cannot_connect"
            else:
                await self.async_set_unique_id(view["server"])
                if entry is not None:
                    self._abort_if_unique_id_mismatch()
                    return self.async_update_reload_and_abort(
                        entry, title=view["name"], data=data
                    )
                self._abort_if_unique_id_configured()
                return self.async_create_entry(title=view["name"], data=data)
        schema = vol.Schema(
            {
                vol.Required(
                    CONF_URL, default=entry.data[CONF_URL] if entry else ""
                ): str,
                vol.Required(CONF_TOKEN): selector.TextSelector(
                    selector.TextSelectorConfig(type=selector.TextSelectorType.PASSWORD)
                ),
            }
        )
        return self.async_show_form(step_id=step, data_schema=schema, errors=errors)
