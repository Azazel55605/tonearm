import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { ApiError, api } from "../api";
import { SendspinSection } from "./Sendspin";

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

const directory = {
  serverId: "s",
  pending: [{ clientId: "key-1", name: "Speaker" }],
  players: [
    {
      id: "p1",
      name: "Desk",
      kind: "browser" as const,
      groupId: "spin-1",
      groupName: "Desk",
      online: true,
      fallback: false,
      volume: 80,
      muted: false,
      delayMs: 0,
    },
  ],
};
const session = { sessionId: "one", revision: 1, volume: 100, muted: false };

describe("Sendspin and browsers", () => {
  it("sends the group volume for the current session, and reads it again after a conflict", async () => {
    vi.spyOn(api.sendspin, "list").mockResolvedValue(directory);
    const group = vi.spyOn(api.sendspin, "group").mockResolvedValue(session);
    const control = vi
      .spyOn(api.sendspin, "control")
      .mockRejectedValueOnce(new ApiError(409, "conflict", "Changed"))
      .mockResolvedValue({ volume: 40, muted: false });
    render(<SendspinSection />);
    const slider = await screen.findByRole("slider", { name: "Group volume of Desk" });
    expect(screen.getByText("Waiting for approval")).toBeTruthy();
    group.mockResolvedValue({ ...session, sessionId: "two", volume: 70 });
    fireEvent.change(slider, { target: { value: "50" } });
    await waitFor(() =>
      expect(control).toHaveBeenCalledWith("spin-1", "one", { type: "volume", level: 50 }),
    );
    await waitFor(() => expect((slider as HTMLInputElement).value).toBe("70"));
    expect(screen.queryByRole("alert")).toBeNull();
    fireEvent.change(slider, { target: { value: "40" } });
    await waitFor(() =>
      expect(control).toHaveBeenLastCalledWith("spin-1", "two", { type: "volume", level: 40 }),
    );
    expect(control).toHaveBeenCalledTimes(2);
  });

  it("asks for an update when the server has no players API", async () => {
    vi.spyOn(api.sendspin, "list").mockRejectedValue(new ApiError(404, "not_found", "No route"));
    render(<SendspinSection />);
    expect(await screen.findByText(/Update the server/)).toBeTruthy();
    expect(screen.getByRole("button", { name: "Pair browser" })).toHaveProperty("disabled", true);
  });
});
