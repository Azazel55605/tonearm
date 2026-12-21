import { useEffect, useRef, useState } from "react";
import { Button } from "./Button";
import { Slider } from "./Slider";
import { SelectField } from "./Form";
import { appliedGain } from "./NormalizationSetting";

export interface Room {
  id: string;
  name: string;
  coordinator: string;
  members: string[];
  groupVolume: number | null;
  groupMuted: boolean | null;
}
export interface UpnpInfo {
  model: string | null;
  audio: string[];
  wavChannels?: number;
  video: string[];
  hevc: boolean;
  nextUri: boolean;
  volume: number | null;
  muted: boolean | null;
  sonos: Room | null;
}
export type RoomAction =
  | { type: "volume" | "groupVolume"; level: number }
  | { type: "mute" | "groupMute"; muted: boolean }
  | { type: "join"; coordinator: string }
  | { type: "leave" };
export type UpnpDelivery = "ts" | "mp2t" | "mp4" | "hevcTs" | "hevcMp4";
export interface UpnpOptions {
  audio: {
    format: "auto" | "original" | "flac" | "wav" | "mp3";
    maxRate: number | null;
    maxDepth: number | null;
    maxChannels?: number | null;
  };
  delivery: UpnpDelivery | null;
  preload: boolean;
}
export interface CastAudioOutput {
  normalization?: {
    mode: "track" | "album";
    source: "measured" | "replayGain";
    gainMilliDb: number;
    peakLimited: boolean;
  };
  codec: string;
  sampleRate: number | null;
  bitDepth: number | null;
  channels: number | null;
  converted: boolean;
}
export function castAudioLabel(output: CastAudioOutput) {
  return [
    output.converted ? "Converted" : "Original",
    output.codec,
    output.sampleRate && `${output.sampleRate / 1000} kHz`,
    output.bitDepth && `${output.bitDepth}-bit`,
    output.channels && `${output.channels} ch`,
    output.normalization && `Level ${appliedGain(output.normalization)}`,
  ]
    .filter(Boolean)
    .join(" · ");
}

interface Props {
  info: UpnpInfo;
  rooms: Room[];
  disabled: boolean;
  canJoin: boolean;
  onAction: (action: RoomAction) => void;
}

function Level({
  level,
  muted,
  name,
  disabled,
  onAction,
}: Pick<Props, "onAction" | "disabled"> & {
  level: number | null;
  muted: boolean | null;
  name: "Group" | "Room" | "Receiver";
}) {
  const [draft, setDraft] = useState<number | null>(null);
  const timer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  useEffect(() => () => clearTimeout(timer.current), []);
  if (level == null && muted == null) return null;
  const group = name === "Group";
  return (
    <div className="ta-room-row">
      {level != null && (
        <>
          <span className="ta-secondary">{name} volume</span>
          <Slider
            label={`${name} volume`}
            max={100}
            disabled={disabled}
            value={draft ?? level}
            valueText={`${draft ?? level}%`}
            onChange={(v) => {
              setDraft(v);
              clearTimeout(timer.current);
              timer.current = setTimeout(() => {
                onAction({ type: group ? "groupVolume" : "volume", level: v });
                setDraft(null);
              }, 250);
            }}
          />
          <span className="ta-data">{draft ?? level}%</span>
        </>
      )}
      {muted != null && (
        <Button
          disabled={disabled}
          onClick={() => onAction({ type: group ? "groupMute" : "mute", muted: !muted })}
        >
          {muted ? "Unmute" : "Mute"} {name.toLowerCase()}
        </Button>
      )}
    </div>
  );
}

export function ReceiverControls({ info, rooms, disabled, canJoin, onAction }: Props) {
  const [join, setJoin] = useState("");
  const room = info.sonos;
  const groups = rooms.filter((r) => r.id !== room?.id && r.coordinator === r.id);
  const chosen = groups.find((g) => g.id === join) ?? groups[0];
  return (
    <div className="ta-room-controls">
      {room && (
        <p>
          <strong>Sonos · {room.name}</strong>
          {room.members.length > 1 && (
            <span className="ta-secondary"> · Group of {room.members.length}</span>
          )}
        </p>
      )}
      <Level
        name={room ? "Room" : "Receiver"}
        level={info.volume}
        muted={info.muted}
        disabled={disabled}
        onAction={onAction}
      />
      {room && room.id === room.coordinator && room.members.length > 1 && (
        <Level
          name="Group"
          level={room.groupVolume}
          muted={room.groupMuted}
          disabled={disabled}
          onAction={onAction}
        />
      )}
      {room && room.id !== room.coordinator && (
        <div className="ta-room-row">
          <p className="ta-secondary">
            Playing with{" "}
            {rooms.find((r) => r.id === room.coordinator)?.name ?? "another Sonos room"}
          </p>
          <Button disabled={disabled} onClick={() => onAction({ type: "leave" })}>
            Leave group
          </Button>
        </div>
      )}
      {room && room.members.length === 1 && canJoin && chosen && (
        <div className="ta-room-row">
          <SelectField
            label="Group with"
            options={groups.map((g) => ({ value: g.id, label: g.members.join(" + ") }))}
            disabled={disabled}
            value={chosen.id}
            onChange={(e) => setJoin(e.target.value)}
          />
          <Button
            disabled={disabled}
            onClick={() => onAction({ type: "join", coordinator: chosen.id })}
          >
            Join group
          </Button>
        </div>
      )}
    </div>
  );
}
