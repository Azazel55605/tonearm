import { StrictMode } from "react";
import { renderToString } from "react-dom/server";
import { Site } from "./Site";

export function render(): string {
  return renderToString(
    <StrictMode>
      <Site />
    </StrictMode>,
  );
}
