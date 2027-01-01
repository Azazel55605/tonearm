import type { CastAudioOutput, UpnpInfo, UpnpOptions, UpnpDelivery } from "./ReceiverControls";
import { useState, type FormEvent } from "react";
import { Button } from "./Button";
import { SelectField, TextField } from "./Form";
import type { ReceiverStatus } from "./ReceiverStatus";

export type Protocol = "upnp" | "chromecast";
export interface Receiver {
  id: string;
  name: string;
  protocol: Protocol;
  address: string;
  audioOnly?: boolean;
}
export interface CastDisplay {
  upnp?: UpnpOptions;
  mode: "audioOnly" | "listeningRoom" | "visualizer";
  quality: "720p30" | "1080p30" | "1080p60" | "2160p60";
  chromecast4k?: "hls" | "dash";
  encoder: "auto" | "software";
  bitrate?: "low" | "standard" | "high" | "ultra" | "maximum";
  glow?: "off" | "subtle" | "lively";
  /** What the visualizer draws; bars when left out. */
  visualizer?:
    "bars" | "curve" | "segments" | "spectrogram" | "meterBars" | "needles" | "waveform" | "stereo";
  /** Ambient sound as its cover or across the whole screen; the cover when left out. */
  ambient?: "cover" | "screen";
}
export interface CastVideoOutput {
  delivery?: UpnpDelivery;
  dash?: boolean;
  hlsFmp4?: boolean;
  width: number;
  height: number;
  fps: number;
  encoder: "nvenc" | "vaapi" | "software";
}

export function castVideoLabel(output: CastVideoOutput) {
  const encoder = { nvenc: "NVIDIA NVENC", vaapi: "VA-API", software: "Software" }[output.encoder];
  const delivery = output.hlsFmp4
    ? "HEVC / HLS"
    : output.dash
      ? "HEVC / DASH"
      : output.delivery
        ? {
            ts: "H.264 / MPEG-TS",
            mp2t: "H.264 / MPEG-TS",
            mp4: "H.264 / MP4",
            hevcTs: "HEVC / MPEG-TS",
            hevcMp4: "HEVC / MP4",
          }[output.delivery]
        : null;
  return [`${output.width} × ${output.height} · ${output.fps} fps`, delivery, encoder]
    .filter(Boolean)
    .join(" · ");
}

export interface SavedReceiver {
  info?: UpnpInfo;
  activeAudio?: CastAudioOutput;
  activeVideo?: CastVideoOutput;
  playbackNote?: string;
  display?: CastDisplay;
  id: number;
  device: Receiver;
  active: boolean;
  status: ReceiverStatus;
  /** When the server last checked it (Unix ms); null until the first check finishes. */
  checkedAt: number | null;
  /** When it last answered a check (Unix ms). */
  lastSeen: number | null;
}
export const protocolName = (p: Protocol) => (p === "upnp" ? "UPnP / DLNA" : "Chromecast");

export function ReceiverAddress({
  disabled,
  onSubmit,
  label,
  withName = false,
}: {
  disabled: boolean;
  onSubmit: (protocol: Protocol, address: string, name?: string) => Promise<void>;
  label: string;
  withName?: boolean;
}) {
  const [protocol, setProtocol] = useState<Protocol>("upnp");
  const [address, setAddress] = useState("");
  const [name, setName] = useState("");
  async function submit(e: FormEvent) {
    e.preventDefault();
    if (address.trim()) await onSubmit(protocol, address.trim(), name.trim());
  }
  return (
    <form className="ta-receiver-address" onSubmit={(e) => void submit(e)}>
      <SelectField
        label="Receiver type"
        value={protocol}
        disabled={disabled}
        onChange={(s) => setProtocol(s.target.value as Protocol)}
        options={[
          { value: "upnp", label: protocolName("upnp") },
          { value: "chromecast", label: protocolName("chromecast") },
        ]}
      />
      <TextField
        label={protocol === "upnp" ? "Device description URL" : "Hostname or IP address"}
        placeholder={protocol === "upnp" ? "http://speaker.local/device.xml" : "speaker.local:8009"}
        value={address}
        disabled={disabled}
        onChange={(e) => setAddress(e.target.value)}
        required
      />
      {withName && (
        <TextField
          label="Display name (optional)"
          value={name}
          maxLength={128}
          disabled={disabled}
          onChange={(e) => setName(e.target.value)}
        />
      )}
      <Button type="submit" disabled={disabled || !address.trim()}>
        {label}
      </Button>
    </form>
  );
}
