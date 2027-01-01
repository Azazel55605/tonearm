import type { ReactNode } from "react";
import { cx } from "../util";

export type DeviceKind =
  "speaker" | "speakers" | "headphones" | "tv" | "computer" | "phone" | "dac" | "network";

const RULES: [DeviceKind, RegExp][] = [
  ["headphones", /head(phone|set)|ear(bud|phone)|airpods|buds\b/i],
  ["tv", /\btv\b|television|hdmi|displayport|bravia|webos|shield|projector/i],
  ["phone", /phone|pixel|galaxy|tablet|ipad/i],
  ["dac", /\bdac\b|\busb\b|usb-|amp\b|amplifier|interface|receiver|\bavr?\b|s\/?pdif|optical/i],
  ["speakers", /group|stereo pair|speakers|everywhere/i],
  ["computer", /laptop|desktop|computer|built-?in|\bpc\b|macbook|browser/i],
  ["speaker", /speaker|sonos|homepod|nest|echo|soundbar|boombox/i],
];

/** What a device most likely is, going by its name. Only chooses a picture. */
export function deviceKind(name: string, fallback: DeviceKind = "speaker"): DeviceKind {
  return RULES.find(([, words]) => words.test(name))?.[0] ?? fallback;
}

const DRAWINGS: Record<DeviceKind, ReactNode> = {
  speaker: (
    <>
      <rect x="13" y="5" width="22" height="38" rx="3.5" />
      <circle cx="24" cy="14" r="3.5" />
      <circle cx="24" cy="29" r="7.5" />
      <circle cx="24" cy="29" r="2.5" />
    </>
  ),
  speakers: (
    <>
      <rect x="4" y="9" width="17" height="31" rx="3" />
      <circle cx="12.5" cy="16.5" r="2.5" />
      <circle cx="12.5" cy="29" r="5.5" />
      <rect x="27" y="9" width="17" height="31" rx="3" />
      <circle cx="35.5" cy="16.5" r="2.5" />
      <circle cx="35.5" cy="29" r="5.5" />
    </>
  ),
  headphones: (
    <>
      <path d="M8 30v-5a16 16 0 0 1 32 0v5" />
      <rect x="6" y="28" width="8" height="13" rx="3.5" />
      <rect x="34" y="28" width="8" height="13" rx="3.5" />
    </>
  ),
  tv: (
    <>
      <rect x="4" y="9" width="40" height="25" rx="2.5" />
      <path d="M15 40h18M19 34l-2 6M29 34l2 6" />
    </>
  ),
  computer: (
    <>
      <rect x="9" y="9" width="30" height="21" rx="2.5" />
      <path d="M4 37h40l-4-7H8zM20 34h8" />
    </>
  ),
  phone: (
    <>
      <rect x="14" y="4" width="20" height="40" rx="4" />
      <path d="M21 39h6" />
    </>
  ),
  dac: (
    <>
      <rect x="5" y="14" width="38" height="20" rx="3" />
      <circle cx="33" cy="24" r="5.5" />
      <path d="M33 18.5V22M11 21h11M11 27h6M11 34v3M37 34v3" />
    </>
  ),
  network: (
    <>
      <rect x="15" y="17" width="18" height="26" rx="3.5" />
      <circle cx="24" cy="32" r="5.5" />
      <path d="M15.5 10.5a12 12 0 0 1 17 0M10.5 5.5a19 19 0 0 1 27 0" />
    </>
  ),
};

/** A line drawing of an output or receiver. The one in use glows while music plays. */
export function DeviceDrawing({
  kind,
  active = false,
  className,
}: {
  kind: DeviceKind;
  active?: boolean | undefined;
  className?: string | undefined;
}) {
  return (
    <span
      className={cx("ta-device", className)}
      data-active={active || undefined}
      data-kind={kind}
      aria-hidden="true"
    >
      <svg viewBox="0 0 48 48">{DRAWINGS[kind]}</svg>
    </span>
  );
}
