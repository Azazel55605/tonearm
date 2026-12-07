import type { ButtonHTMLAttributes, ReactNode } from "react";
import { cx } from "../util";

export interface ButtonProps extends ButtonHTMLAttributes<HTMLButtonElement> {
  /** primary: the one main action on a screen. glass: secondary actions. ghost: tertiary. */
  variant?: "primary" | "glass" | "ghost";
  size?: "sm" | "md";
  icon?: ReactNode;
}

export function Button({
  variant = "glass",
  size = "md",
  icon,
  className,
  children,
  type = "button",
  ...rest
}: ButtonProps) {
  return (
    <button
      type={type}
      className={cx("ta-button", className)}
      data-variant={variant}
      data-size={size}
      {...rest}
    >
      {icon && (
        <span className="ta-button__icon" aria-hidden="true">
          {icon}
        </span>
      )}
      {children}
    </button>
  );
}

export interface IconButtonProps extends ButtonHTMLAttributes<HTMLButtonElement> {
  /** Accessible name. Required: icon-only buttons have no visible text. */
  label: string;
  icon: ReactNode;
  variant?: "glass" | "ghost" | "primary";
  size?: "sm" | "md" | "lg";
  pressed?: boolean;
}

export function IconButton({
  label,
  icon,
  variant = "ghost",
  size = "md",
  pressed,
  className,
  type = "button",
  ...rest
}: IconButtonProps) {
  return (
    <button
      type={type}
      aria-label={label}
      title={label}
      aria-pressed={pressed}
      className={cx("ta-icon-button", className)}
      data-variant={variant}
      data-size={size}
      {...rest}
    >
      <span aria-hidden="true">{icon}</span>
    </button>
  );
}
