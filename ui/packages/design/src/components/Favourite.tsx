import { useState } from "react";
import { Heart } from "lucide-react";
import { IconButton } from "./Button";
import { cx } from "../util";

export interface FavouriteState {
  on: boolean;
  onToggle: () => void;
  /** Offline server music can't be changed. */
  disabled?: boolean | undefined;
  /** Why it's disabled, shown as a tooltip. */
  hint?: string | undefined;
}

export function FavouriteButton({
  on,
  onToggle,
  disabled,
  hint,
  size = "md",
  className,
}: FavouriteState & { size?: "sm" | "md"; className?: string | undefined }) {
  // Only what the listener just added pops, not every heart a page opens with.
  const [popped, setPopped] = useState(false);
  return (
    <IconButton
      data-pop={(popped && on) || undefined}
      onAnimationEnd={() => setPopped(false)}
      className={cx("ta-favourite", className)}
      size={size}
      label={on ? "Remove from favourites" : "Add to favourites"}
      pressed={on}
      disabled={disabled}
      {...(disabled && hint ? { title: hint } : {})}
      icon={
        <Heart size={size === "sm" ? 16 : 20} fill={on ? "currentColor" : "none"} aria-hidden />
      }
      onClick={() => {
        setPopped(!on);
        onToggle();
      }}
    />
  );
}
