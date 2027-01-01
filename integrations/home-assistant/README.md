# Tonearm for Home Assistant

Control selected Tonearm players, browser kiosks, Sendspin groups and saved
receivers from Home Assistant. Tonearm handles playback. The integration uses
one local connection per server and polls every five seconds. Commands trigger
a refresh immediately.

## Install for testing

Use Home Assistant 2026.12 or later and a Tonearm server with music cards and
Home Assistant support. This integration is available for manual installation.
Marketplace publication is still pending.

1. Copy the `custom_components/tonearm` folder into your Home Assistant
   configuration directory, or extract the test ZIP there. Check for
   `<config>/custom_components/tonearm/manifest.json`. Restart Home Assistant.
2. In the Tonearm server admin open **Integrations → Pair Home Assistant**.
   Select only the outputs and permissions you want. Copy the server address
   and the key. The key appears once.
3. In Home Assistant go to **Settings → Devices & services → Add integration**
   and select **Tonearm**. Enter the server base URL reachable from Home
   Assistant and the `tah_` key. For example, use `http://tonearm.local:8350`
   on a trusted LAN. Prefer HTTPS. Supply the final URL without `/api/v1`.
   Redirects are rejected.
4. Start playback from Tonearm. Check the media player in Home Assistant,
   pause it, and try one of the approved scene or music card buttons.

## What appears

Each selected output gets a media player when first available. The integration
keeps its identity if the output disconnects. Actions depend on the pairing,
current queue and output capabilities. Available controls include play, pause,
stop, skip, seek, shuffle, repeat, volume and mute. Track details and position
require metadata permission.

Approved scenes and music cards appear as buttons for the selected output.
A scene can include volume or transport changes. A card starts its current
selection. Reassigning the card invalidates its approval. To run one in an
automation, choose **Button → Press** and select that output's button.

## Change or remove access

Create a replacement pairing in Tonearm to change permissions. Use
**Reconfigure** on the existing integration entry and enter the new key for
the same server. Revoke the old pairing in Tonearm. If a pairing was revoked
or the server restored from backup, pair again and follow the reauthentication
prompt. Remove both the pairing and the Home Assistant entry when retiring it.
Treat the key as a password. It belongs only in Home Assistant's configuration.

## Development

From this directory, in a Python 3.14 virtual environment, run

```sh
python -m pip install -r requirements-test.txt
python -m pytest -q -o asyncio_default_fixture_loop_scope=function tests
```

The tests exercise the setup flow, polling, media player and button services
against a local HTTP fixture. Before release, test real players and upgrades.

This directory is laid out as the root of a standalone integration repository.
Its validation workflow runs there. Follow the
[Home Assistant packaging guide](https://contributors.home-assistant.io/marketplace/guides/integrations/),
verify installation from a repository link and upgrades, run Hassfest and
Marketplace validation, then publish a stable release and request
[catalog review](https://contributors.home-assistant.io/marketplace/guides/catalog/).
