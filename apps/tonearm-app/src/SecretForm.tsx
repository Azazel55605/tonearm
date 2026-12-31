import { useState, type ReactNode } from "react";
import { Button, TextField } from "@tonearm/design";

/**
 * A masked field for a token or a private link. It's emptied as soon as it's sent, so the
 * value stays nowhere in the app.
 */
export function SecretForm({
  label,
  hint,
  submit,
  busy,
  primary = false,
  onSubmit,
}: {
  label: string;
  hint?: ReactNode;
  submit: string;
  busy: boolean;
  primary?: boolean;
  onSubmit: (value: string) => void;
}) {
  const [value, setValue] = useState("");
  return (
    <form
      className="app-secret-form"
      autoComplete="off"
      onSubmit={(e) => {
        e.preventDefault();
        const secret = value.trim();
        if (!secret || busy) return;
        setValue("");
        onSubmit(secret);
      }}
    >
      <TextField
        label={label}
        hint={hint}
        type="password"
        autoComplete="off"
        spellCheck={false}
        value={value}
        disabled={busy}
        onChange={(e) => setValue(e.target.value)}
      />
      <Button
        type="submit"
        {...(primary ? { variant: "primary" as const } : {})}
        disabled={busy || !value.trim()}
      >
        {submit}
      </Button>
    </form>
  );
}
