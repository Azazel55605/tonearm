import type { OutputSound } from "@tonearm/design";

export type SpeakerLayout = NonNullable<OutputSound["channels"]>;

export const speakerOptions = [
  { value: "auto", label: "Auto" },
  { value: "stereo", label: "Stereo" },
  { value: "surround51", label: "5.1 surround" },
  { value: "surround71", label: "7.1 surround" },
] satisfies { value: SpeakerLayout; label: string }[];

export const speakerHint =
  "Auto uses the most channels the music and output both support. Choose a lower limit for your speaker setup.";
