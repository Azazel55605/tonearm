import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import { ApiError, api } from "../api";
import type { HomePairing, PairableOutput } from "../integrations";
import { HomeAssistant, grantText } from "./HomeAssistant";

beforeAll(() => {
  HTMLDialogElement.prototype.showModal = function () {
    this.open = true;
  };
  HTMLDialogElement.prototype.close = function () {
    this.open = false;
  };
});
const outputs: PairableOutput[] = [
  {
    name: "Living room",
    output: { type: "cast", device: 1 },
    kind: "cast",
    available: true,
    volume: true,
    scenes: [{ id: "s1", name: "Dinner" }],
  },
  {
    name: "Desk",
    output: { type: "connect", player: "p1" },
    kind: "connect",
    available: true,
    volume: false,
    scenes: [],
  },
  {
    name: "Attic",
    output: { type: "cast", device: 2 },
    kind: "cast",
    available: false,
    volume: true,
    scenes: [],
  },
];
const cards = [
  { id: "c1", revision: 3, label: "Night Drive", selection: { type: "album" as const } },
  { id: "c2", revision: 1, label: "Dinner card", selection: { type: "scene" as const } },
];
const paired: HomePairing = {
  id: "h1",
  createdAt: Date.UTC(2026, 5, 15),
  policy: {
    type: "homeAssistant",
    name: "House",
    outputs: [{ output: { type: "cast", device: 1 } }],
  },
};

beforeEach(() => {
  vi.spyOn(api.integrations, "outputs").mockResolvedValue(outputs);
  vi.spyOn(api.integrations, "cards").mockResolvedValue(cards);
  vi.spyOn(api.integrations, "pairings").mockResolvedValue([]);
});
afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});
const open = async () => {
  render(<HomeAssistant />);
  fireEvent.click(await screen.findByRole("button", { name: "Pair Home Assistant" }));
  fireEvent.click(await screen.findByRole("checkbox", { name: "Living room" }));
  return screen.getByRole("group", { name: "Allowed on Living room" });
};

describe("Home Assistant", () => {
  it("starts read-only and sends only what was allowed", async () => {
    const pair = vi
      .spyOn(api.integrations, "pair")
      .mockResolvedValue({ ...paired, token: "tah_example" });
    const options = await open();
    for (const box of within(options).getAllByRole("checkbox"))
      expect(box).toHaveProperty("checked", false);
    // Scene cards are left out, and an offline player can't be chosen.
    expect(within(options).queryByText("Dinner card")).toBeNull();
    expect(screen.getByRole("checkbox", { name: /Attic/ })).toHaveProperty("disabled", true);
    fireEvent.click(within(options).getByRole("checkbox", { name: /Control playback/ }));
    fireEvent.click(within(options).getByRole("checkbox", { name: "Night Drive" }));
    fireEvent.click(screen.getByRole("checkbox", { name: "Desk" }));
    expect(
      within(screen.getByRole("group", { name: "Allowed on Desk" })).queryByText("Change volume"),
    ).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Pair" }));
    expect(await screen.findByText("tah_example")).toBeTruthy();
    expect(pair).toHaveBeenCalledWith({
      type: "homeAssistant",
      name: "Home Assistant",
      outputs: [
        {
          output: { type: "cast", device: 1 },
          transport: true,
          cards: [{ id: "c1", revision: 3 }],
        },
        { output: { type: "connect", player: "p1" } },
      ],
    });
    fireEvent.click(screen.getByRole("button", { name: "Done" }));
    expect(screen.queryByText("tah_example")).toBeNull();
  });

  it("withdraws a card that changed instead of approving its new version", async () => {
    vi.spyOn(api.integrations, "pair").mockRejectedValue(
      new ApiError(409, "conflict", "The card changed. Preview it again."),
    );
    const options = await open();
    fireEvent.click(within(options).getByRole("checkbox", { name: "Night Drive" }));
    vi.mocked(api.integrations.cards).mockResolvedValue([
      { id: "c1", revision: 4, label: "Night Drive", selection: { type: "album" } },
    ]);
    fireEvent.click(screen.getByRole("button", { name: "Pair" }));
    expect(await screen.findByText(/The card changed/)).toBeTruthy();
    expect(screen.getByRole("checkbox", { name: "Night Drive" })).toHaveProperty("checked", false);
    expect(screen.getByRole("checkbox", { name: "Living room" })).toHaveProperty("checked", true);
  });

  it("revokes only after confirmation", async () => {
    vi.mocked(api.integrations.pairings).mockResolvedValue([paired]);
    const unpair = vi.spyOn(api.integrations, "unpair").mockResolvedValue(null);
    render(<HomeAssistant />);
    fireEvent.click(await screen.findByRole("button", { name: "Revoke House" }));
    expect(screen.getByText(/Paired .*2026/)).toBeTruthy();
    expect(unpair).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole("button", { name: "Revoke pairing" }));
    await waitFor(() => expect(unpair).toHaveBeenCalledWith("h1"));
  });

  it("describes a pairing's permissions", () => {
    const output = { type: "cast" as const, device: 1 };
    expect(grantText({ output })).toBe("Can only see whether it's playing");
    expect(grantText({ output, transport: true, scenes: ["a"] })).toBe(
      "Can control playback, run 1 scene",
    );
  });
});
