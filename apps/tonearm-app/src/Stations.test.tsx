import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { StationDialog, StationsSection } from "./Stations";
import type { SavedStation } from "./radio";

afterEach(cleanup);

const night: SavedStation = {
  id: "s1",
  name: "Night radio",
  station: { library: "server", seed: { kind: "album", id: 7 }, discovery: 30 },
  available: true,
  createdAt: 0,
  updatedAt: 0,
};
const gone: SavedStation = {
  ...night,
  id: "s2",
  name: "Old folder",
  station: { library: "server", seed: { kind: "folder", rootId: 1, path: "Old" }, discovery: 50 },
  available: false,
};

type Api = NonNullable<Parameters<typeof StationsSection>[0]["api"]>;

function api(list: SavedStation[]) {
  const mocks = {
    list: vi.fn(() => Promise.resolve(list)),
    get: vi.fn((id: string) => Promise.resolve(list.find((s) => s.id === id) ?? night)),
    create: vi.fn((name: string, station: SavedStation["station"]) =>
      Promise.resolve({ ...night, id: "new", name, station }),
    ),
    update: vi.fn((id: string, name: string, station: SavedStation["station"]) =>
      Promise.resolve({ ...night, id, name, station }),
    ),
    remove: vi.fn(() => Promise.resolve()),
  };
  return mocks as typeof mocks & Api;
}

describe("Your stations", () => {
  it("plays the latest definition of a station", async () => {
    const stations = api([night, gone]);
    const play = vi.fn();
    render(<StationsSection api={stations} ready onPlay={play} />);
    fireEvent.click(await screen.findByRole("button", { name: "Play Night radio" }));
    await waitFor(() => expect(play).toHaveBeenCalledWith(night.station));
    expect(stations.get).toHaveBeenCalledWith("s1");
    expect(screen.getByText("From an album · Mostly familiar")).toBeTruthy();
    // A station whose source is gone can still be edited or deleted.
    expect(screen.getByText("Source unavailable")).toBeTruthy();
    expect(screen.getByRole("button", { name: "Play Old folder" })).toHaveProperty(
      "disabled",
      true,
    );
    expect(screen.getByRole("button", { name: "Delete Old folder" })).toHaveProperty(
      "disabled",
      false,
    );
  });

  it("waits for the player and asks before deleting", async () => {
    const stations = api([night]);
    render(<StationsSection api={stations} ready={false} onPlay={vi.fn()} />);
    expect(await screen.findByRole("button", { name: "Play Night radio" })).toHaveProperty(
      "disabled",
      true,
    );
    fireEvent.click(screen.getByRole("button", { name: "Delete Night radio" }));
    const dialog = screen.getByRole("dialog", { hidden: true });
    fireEvent.click(within(dialog).getByRole("button", { name: "Delete station", hidden: true }));
    await waitFor(() => expect(stations.remove).toHaveBeenCalledWith("s1"));
    await waitFor(() => expect(stations.list).toHaveBeenCalledTimes(2));
  });

  it("can't manage server stations without a connection", () => {
    render(<StationsSection api={null} ready onPlay={vi.fn()} />);
    expect(screen.getByText(/Connect to the server/)).toBeTruthy();
  });

  it("saves a station with a name and balance", async () => {
    const stations = api([]);
    const saved = vi.fn();
    render(
      <StationDialog
        api={stations}
        editing={{
          kind: "save",
          source: { library: "device", seed: { kind: "artist", id: 2 } },
          name: "Kito radio",
          discovery: 70,
        }}
        onClose={vi.fn()}
        onSaved={saved}
      />,
    );
    const name = screen.getByLabelText("Name");
    fireEvent.change(name, { target: { value: "  " } });
    expect(screen.getByRole("button", { name: "Save station", hidden: true })).toHaveProperty(
      "disabled",
      true,
    );
    fireEvent.change(name, { target: { value: " Evening " } });
    fireEvent.click(screen.getByRole("button", { name: "Save station", hidden: true }));
    await waitFor(() => expect(saved).toHaveBeenCalled());
    expect(stations.create).toHaveBeenCalledWith("Evening", {
      library: "device",
      seed: { kind: "artist", id: 2 },
      discovery: 70,
    });
  });
});
