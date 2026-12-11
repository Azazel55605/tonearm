import { PictureInPicture2 } from "lucide-react";
import { Button, Checkbox, Glass, SelectField } from "@tonearm/design";
import { updateDesktopPrefs, useDesktopPrefs, type Corner } from "./desktop";

const cornerOptions: { value: Corner; label: string }[] = [
  { value: "top-right", label: "Top right" },
  { value: "top-left", label: "Top left" },
  { value: "bottom-right", label: "Bottom right" },
  { value: "bottom-left", label: "Bottom left" },
];

/** Settings → Desktop: background playback and the mini player. Not shown on phones. */
export function DesktopSettingsSection({
  os,
  onOpenMini,
}: {
  /** "linux" or "windows"; only Linux places the mini player in a corner. */
  os: string;
  onOpenMini: () => void;
}) {
  const prefs = useDesktopPrefs();
  return (
    <Glass as="section" className="app-desktop-settings" aria-labelledby="desktop-title">
      <h2 id="desktop-title" className="ta-title">
        Desktop
      </h2>
      <Checkbox
        label="Keep playing when the window is closed"
        hint="Tonearm stays in the system tray. Quit from its menu."
        checked={prefs.keepRunning}
        onChange={(e) => updateDesktopPrefs({ keepRunning: e.currentTarget.checked })}
      />
      {os === "linux" && (
        <SelectField
          label="Mini player corner"
          hint="Used on Wayland desktops that let apps pin a panel to the screen, such as Hyprland, KDE Plasma and Sway."
          options={cornerOptions}
          value={prefs.miniCorner}
          onChange={(e) => updateDesktopPrefs({ miniCorner: e.target.value as Corner })}
        />
      )}
      <Button icon={<PictureInPicture2 size={16} />} onClick={onOpenMini}>
        Open mini player
      </Button>
    </Glass>
  );
}
