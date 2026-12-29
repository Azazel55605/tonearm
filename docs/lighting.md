# Govee lighting

Tonearm can change the colour of a light to match the cover and vary its
brightness with the music. Lights start unassigned. Tonearm uses the
[Govee LAN API](https://app-h5.govee.com/user-manual/wlan-guide) directly.
It needs no Govee account or cloud key.

## Choose where to set it up

| Where you play music | Where to open **Govee lighting** | What the light follows |
| --- | --- | --- |
| Desktop or phone | Settings → Playback | Any local output or a particular output |
| Android TV | Settings | Music playing on that TV, including when another app controls it |
| Direct cast from desktop or phone | Settings → Playback in the app sending audio | Any direct cast or the connected receiver |
| Shared Chromecast, UPnP or Sonos receiver | Cast receivers in the server admin | A saved receiver or room, even after the controller disconnects |

Choose one controller per light. Each app installation and the server keep
their own assignments. Two controllers using the same IP can undo each
other's changes. To choose a particular direct cast, connect to it before
opening settings. For shared playback, save the receiver first. A grouped
Sonos room follows its registered coordinator.

1. In Govee Home, open the light's settings and enable **LAN Control**.
   Availability depends on the model and firmware. Check the
   [LAN compatibility list](https://www.home-assistant.io/integrations/govee_light_local/).
2. Open **Manage lights → Scan for lights**, then choose **Add** beside the
   model and IP address. If multicast cannot reach the light, enter its
   private IPv4 address and choose **Add by IP**. Reserve that address in
   your router so it continues to identify the same light.
3. Give the light a name, choose the output, set a mode and select **Save
   light**. Start playback. The list shows whether Tonearm has received
   the light's state and started following playback. You can assign several
   lights to the same output, up to 32 lights per controller.
4. Choose **Edit → Off → Save light** to keep the assignment without
   controlling the light. **Remove light** forgets it on this controller.

## Tune the effect

**Ambient** holds a colour from the artwork, with warm amber as the fallback.
**Reactive** also follows loudness, bass and bass attacks. Where available,
it follows confident [beat and downbeat timing](smart-fades.md) in the intro
and outro. It follows live beats in the middle and on tracks without reliable
measurements. The lights work independently of the crossfade switch. Brightness
sets the maximum from 1 to 100%. Higher smoothing softens brightness changes.
Start with 50% brightness, 65% smoothing and zero delay. The controller sends
at most eight commands per second to each light and skips unchanged values.

If the lights lead the speakers, increase **Light delay** in 25 ms steps,
up to 3 seconds. Set it separately for each light. If the lights feel late,
reduce delay and smoothing. The first update can take longer while Tonearm
checks the bulb or waits for the receiver to confirm playback.

Local playback uses the same read-only PCM tap as the cover glow. A reactive
cast measures a separate seekable audio source against the receiver's reported
playhead. This can use extra CPU and network bandwidth, especially on a phone.
Lights on one playback session share the analyser. The server can reuse a
staged provider file. Live casts and sources without accessible PCM use
ambient colour. Receiver position reports and network latency limit precision.

## Restoration and network checks

Tonearm reads power, brightness, RGB and white temperature before making any
changes. A light that does not return a usable status stays untouched. Pause,
stop, disabling or removing the assignment, and normal shutdown trigger a
best-effort restore. A disconnected light, lost UDP packets or forced shutdown
can prevent restoration. The standard LAN commands can set a whole light's
colour. They cannot recover a proprietary animation, a scene or individual
segment colours.

- The controller must be on a network that can reach the lights. On Android,
  allow local network access. Guest Wi-Fi and client isolation can block it.
- On TrueNAS, use host networking for the server when possible. Discovery
  sends multicast to `239.255.255.250:4001`, commands go to the lamp on UDP
  4003 and replies arrive at the controller on UDP 4002. These are LAN ports.
  Keep them off the public internet. If another controller occupies UDP
  4002 on the same host, stop that controller before scanning or playing.
- A manual address skips discovery. The light still needs LAN Control and
  must answer the status request. A failed check retries after 15 seconds.
- Preferences are in `lighting.json` in the controller's configuration
  directory. The server's `GET` and `PUT /api/v1/lighting` and
  `POST /api/v1/lighting/discover` require admin access. Native apps use
  `lighting_get`, `lighting_save` and `lighting_discover`.
