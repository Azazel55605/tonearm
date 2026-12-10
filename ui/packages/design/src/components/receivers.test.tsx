import { afterEach, describe, expect, it } from "vitest";
import { cleanup, render, screen } from "@testing-library/react";
import { ReceiverStatusBadge, receiverRank, receiverStatusLabel } from "./ReceiverStatus";

afterEach(cleanup);

describe("receiver status", () => {
  it("labels every status in plain words", () => {
    expect(receiverStatusLabel("playing")).toBe("Playing");
    expect(receiverStatusLabel("available")).toBe("Available");
    expect(receiverStatusLabel("busy")).toBe("In use");
    expect(receiverStatusLabel("offline")).toBe("Offline");
    expect(receiverStatusLabel("unknown")).toBe("Unknown");
    expect(receiverStatusLabel("unknown", false)).toBe("Checking…");
  });

  it("orders playing first and offline last", () => {
    const order = (["offline", "busy", "unknown", "available", "playing"] as const)
      .slice()
      .sort((a, b) => receiverRank(a) - receiverRank(b));
    expect(order).toEqual(["playing", "available", "busy", "unknown", "offline"]);
  });

  it("shows a text label next to the colour", () => {
    const { container } = render(<ReceiverStatusBadge status="busy" />);
    expect(screen.getByText("In use")).toBeTruthy();
    expect(container.querySelector("[data-receiver-status='busy'] .ta-status__dot")).toBeTruthy();
  });
});
