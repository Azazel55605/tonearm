import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";

const invoke = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({
  invoke: (cmd: string, args?: unknown) => invoke(cmd, args) as Promise<unknown>,
  convertFileSrc: (p: string, scheme: string) => `${scheme}://localhost/${p}`,
}));

const { Connect, DevicesScreen, LibraryScreen, orderTracks } = await import("./screens");

afterEach(() => {
  cleanup();
  invoke.mockReset();
});

function fill(label: string, value: string) {
  fireEvent.change(screen.getByLabelText(label), { target: { value } });
}

describe("Connect", () => {
  it("signs in with what was typed", async () => {
    const info = { url: "http://nas.local:8350", username: "lena", role: "user" };
    invoke.mockResolvedValue(info);
    const onConnected = vi.fn();
    render(<Connect onConnected={onConnected} />);
    fill("Server address", "nas.local:8350");
    fill("Username", "lena");
    fill("Password", "listen closely");
    fireEvent.click(screen.getByRole("button", { name: "Connect" }));
    await vi.waitFor(() => expect(onConnected).toHaveBeenCalledWith(info));
    expect(invoke).toHaveBeenCalledWith("server_connect", {
      url: "nas.local:8350",
      username: "lena",
      password: "listen closely",
      checkCertificate: true,
    });
  });

  it("can accept a self-signed certificate", async () => {
    invoke.mockResolvedValue({ url: "https://nas", username: "lena", role: "user" });
    render(<Connect onConnected={() => {}} />);
    fill("Server address", "https://nas");
    fill("Username", "lena");
    fill("Password", "pw");
    fireEvent.click(screen.getByLabelText(/Accept a self-signed certificate/));
    fireEvent.click(screen.getByRole("button", { name: "Connect" }));
    await vi.waitFor(() =>
      expect(invoke).toHaveBeenCalledWith(
        "server_connect",
        expect.objectContaining({ checkCertificate: false }),
      ),
    );
  });

  it("shows the server's reason when sign-in fails", async () => {
    invoke.mockRejectedValue("That username and password don't match.");
    render(<Connect onConnected={() => {}} />);
    fill("Server address", "nas.local");
    fill("Username", "lena");
    fill("Password", "wrong");
    fireEvent.click(screen.getByRole("button", { name: "Connect" }));
    expect((await screen.findByRole("alert")).textContent).toBe(
      "That username and password don't match.",
    );
  });
});

describe("Output device", () => {
  it("marks the device in use and switches on click", async () => {
    invoke.mockImplementation((cmd: string) =>
      Promise.resolve(
        cmd === "output_devices"
          ? {
              devices: [
                { id: "hw:CARD=DAC,DEV=0", name: "USB DAC", direct: true },
                { id: "default", name: "Default ALSA Output", direct: false },
              ],
              selected: "default",
            }
          : undefined,
      ),
    );
    render(<DevicesScreen />);
    const dac = await screen.findByRole("button", { name: /USB DAC/ });
    expect(dac.getAttribute("aria-pressed")).toBe("false");
    fireEvent.click(dac);
    await vi.waitFor(() => expect(dac.getAttribute("aria-pressed")).toBe("true"));
    expect(invoke).toHaveBeenCalledWith("output_select", { id: "hw:CARD=DAC,DEV=0" });
  });
});

const track = (id: number, title: string, fileName: string, trackNumber: number) => ({
  id,
  title,
  fileName,
  trackNumber,
  artist: { id: 1, name: "Lena Osk" },
  album: { id: 1, name: "Quiet Machinery" },
  albumArtist: { id: 1, name: "Lena Osk" },
  discNumber: null,
  year: null,
  genre: null,
  durationMs: 1000,
  startMs: 0,
  endMs: null,
  format: {
    codec: "flac",
    sampleRate: 44100,
    bitDepth: 16,
    channels: 2,
    bitrateKbps: null,
    lossless: true,
  },
  fileSize: 1,
  artworkId: null,
});

describe("Library", () => {
  it("orders folder tracks by number, title or file name", () => {
    const tracks = [track(1, "Zebra", "10 b.flac", 1), track(2, "apple", "9 a.flac", 2)];
    expect(orderTracks(tracks, "number").map((t) => t.id)).toEqual([1, 2]);
    expect(orderTracks(tracks, "title").map((t) => t.id)).toEqual([2, 1]);
    // Numbers in file names sort naturally: 9 before 10.
    expect(orderTracks(tracks, "file").map((t) => t.id)).toEqual([2, 1]);
  });

  it("shows folders as tiles with covers, or as a list", async () => {
    invoke.mockResolvedValue({
      folder: { rootId: 1, path: "", name: "music", trackCount: 3, artworkId: 5 },
      parents: [],
      folders: [
        { rootId: 1, path: "Lena Osk", name: "Lena Osk", trackCount: 2, artworkId: 5 },
        { rootId: 1, path: "Podcasts", name: "Podcasts", trackCount: 1, artworkId: null },
      ],
      tracks: [],
    });
    const onFolders = vi.fn();
    const props = {
      view: "folders" as const,
      onView: () => {},
      onFolders,
      onOpenAlbum: () => {},
      onOpenArtist: () => {},
      currentId: null,
      onPlay: () => {},
    };
    const { rerender, container } = render(
      <LibraryScreen {...props} folders={{ at: null, layout: "tiles", order: "number" }} />,
    );
    await screen.findByText("Lena Osk");
    expect(container.querySelector('img[src="art://localhost/5/384"]')).not.toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "List" }));
    expect(onFolders).toHaveBeenCalledWith({ at: null, layout: "list", order: "number" });

    rerender(<LibraryScreen {...props} folders={{ at: null, layout: "list", order: "number" }} />);
    await screen.findByText("Podcasts");
    expect(container.querySelector('img[src="art://localhost/5/96"]')).not.toBeNull();
    fireEvent.click(screen.getByRole("button", { name: /Podcasts/ }));
    expect(onFolders).toHaveBeenLastCalledWith({
      at: { rootId: 1, path: "Podcasts", name: "Podcasts" },
      layout: "list",
      order: "number",
    });
  });
});
