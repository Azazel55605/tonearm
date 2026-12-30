"""Exercise Home Assistant's actual config flow, entities and services on loopback."""

import shutil
from pathlib import Path

import pytest
from aiohttp import ThreadedResolver, web
from aiohttp.test_utils import TestServer
from homeassistant import auth, bootstrap, config_entries, loader
from homeassistant.core import HomeAssistant
from homeassistant.data_entry_flow import FlowResultType


@pytest.mark.asyncio
async def test_pair_controls_disconnect_reconnect_and_unload(tmp_path, monkeypatch):
    """Changes update existing entities. A rejected request is never replayed."""
    # No host discovery in this isolated HA instance.
    monkeypatch.setattr(
        "homeassistant.helpers.aiohttp_client._async_get_or_create_resolver",
        lambda _: ThreadedResolver(),
    )
    key = "tah_" + "a" * 43
    view = {
        "id": "connect-speaker",
        "name": "Study",
        "available": True,
        "state": "playing",
        "track": {
            "title": "Field",
            "artist": "Sam",
            "album": "Morning",
            "durationMs": 61000,
        },
        "volume": 52,
        "muted": False,
        "repeat": "off",
        "shuffle": False,
        "positionMs": 2300,
        "controls": ["pause", "volume", "repeat", "mute"],
        "sessionId": "one",
        "revision": 1,
        "scenes": [{"id": "dusk", "name": "Dusk"}],
    }
    actions = []

    async def api(request):
        if request.headers.get("Authorization") != "Bearer " + key:
            raise web.HTTPUnauthorized
        if request.method == "GET":
            return web.json_response(
                {"server": "local", "name": "Home", "outputs": [view]}
            )
        data = await request.json()
        assert data["revision"] == view["revision"]
        assert data["output"] == view["id"]
        assert data["sessionId"] == view["sessionId"]
        actions.append(data["action"])
        view["revision"] += 1
        view["state"] = "paused"
        return web.Response(status=204)

    app = web.Application()
    app.router.add_route("*", "/api/v1/home-assistant", api)
    source = Path(__file__).parents[1] / "custom_components"
    shutil.copytree(source, tmp_path / "custom_components")
    async with TestServer(app) as server:
        hass = HomeAssistant(str(tmp_path))
        hass.config.skip_pip = True
        loader.async_setup(hass)
        hass.config_entries = config_entries.ConfigEntries(hass, {})
        try:
            await loader.async_get_custom_components(hass)
            assert await bootstrap.async_load_base_functionality(hass)
            hass.auth = await auth.auth_manager_from_config(hass, [], [])
            flow = hass.config_entries.flow
            form = await flow.async_init("tonearm", context={"source": "user"})
            url = str(server.make_url("/"))
            result = await flow.async_configure(
                form["flow_id"], {"url": url, "token": "tah_" + "b" * 43}
            )
            assert result["errors"] == {"base": "invalid_auth"}
            result = await flow.async_configure(
                form["flow_id"], {"url": url, "token": key}
            )
            assert result["type"] is FlowResultType.CREATE_ENTRY
            await hass.async_block_till_done()
            entry = result["result"]
            assert entry.state is config_entries.ConfigEntryState.LOADED
            (entity,) = hass.states.async_entity_ids("media_player")
            (button,) = hass.states.async_entity_ids("button")
            assert hass.states.get(entity).attributes["media_title"] == "Field"
            await hass.services.async_call(
                "media_player", "media_pause", {"entity_id": entity}, blocking=True
            )
            assert hass.states.get(entity).state == "paused"
            await hass.services.async_call(
                "media_player",
                "volume_set",
                {"entity_id": entity, "volume_level": 0.33},
                blocking=True,
            )
            await hass.services.async_call(
                "button", "press", {"entity_id": button}, blocking=True
            )
            view["cards"] = [{"name": "Album", "id": "card1"}]
            await entry.runtime_data.async_refresh()
            await hass.async_block_till_done()
            (card,) = set(hass.states.async_entity_ids("button")) - {button}
            await hass.services.async_call(
                "button", "press", {"entity_id": card}, blocking=True
            )
            await hass.services.async_call(
                "media_player",
                "repeat_set",
                {"entity_id": entity, "repeat": "all"},
                blocking=True,
            )
            assert actions == [
                {"type": "pause"},
                {"type": "volume", "level": 33},
                {"type": "scene", "id": "dusk"},
                {"type": "card", "id": "card1"},
                {"type": "repeat", "mode": "all"},
            ]
            view["available"] = False
            await entry.runtime_data.async_refresh()
            assert hass.states.get(entity).state == "unavailable"
            assert hass.states.get(button).state == "unavailable"
            view["available"] = True
            await entry.runtime_data.async_refresh()
            assert hass.states.get(entity).state == "paused"
            assert len(hass.states.async_entity_ids("media_player")) == 1
            assert await hass.config_entries.async_unload(entry.entry_id)
            assert entry.state is config_entries.ConfigEntryState.NOT_LOADED
        finally:
            await hass.async_stop(force=True)
