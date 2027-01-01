import { afterEach, expect, it, vi } from "vitest";
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { GetIt, ReleaseSnapshot } from "../sections/GetIt";
import { repo } from "../links";
import { render as renderPage } from "../entry-server";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

const link = (name: string) => screen.getByRole("link", { name }).getAttribute("href");

const snapshot = {
  tag: "v0.1.5",
  files: [
    "Tonearm-0.1.5-1.x86_64.rpm",
    "tonearm-0.1.5-x86_64-linux.tar.xz",
    "Tonearm_0.1.5_amd64.deb",
    "Tonearm_0.1.5_x64-setup.exe",
    "Tonearm_0.1.5_x64_en-US.msi",
  ],
};
const withSnapshot = (
  <ReleaseSnapshot value={snapshot}>
    <GetIt />
  </ReleaseSnapshot>
);

it("includes the published installers in the static page before the Worker responds", () => {
  const page = new DOMParser().parseFromString(renderPage("/", snapshot), "text/html");
  const links = Array.from(page.querySelectorAll<HTMLAnchorElement>("#get-it a"), (a) => a.href);
  expect(links).toContain(`${repo}/releases/tag/v0.1.5`);
  expect(links).toContain(`${repo}/blob/main/packaging/arch/tonearm/PKGBUILD`);
  expect(links).not.toContain(`${repo}/blob/v0.1.5/packaging/arch/tonearm/PKGBUILD`);
  for (const name of snapshot.files) {
    expect(links).toContain(`${repo}/releases/download/v0.1.5/${name}`);
  }
});

it.each([
  ["the Worker is unavailable", new Response(null, { status: 503 })],
  ["GitHub has no release yet", Response.json(null)],
  ["a tag is waiting for its installers", Response.json({ tag: "v0.1.6", files: [] })],
  ["the edge cache is older", Response.json({ tag: "v0.1.0", files: ["Tonearm_0.1.0_amd64.deb"] })],
] as const)("keeps all five installers when %s", async (_, response) => {
  vi.stubGlobal("fetch", vi.fn().mockResolvedValue(response));
  await act(async () => {
    render(withSnapshot);
  });
  expect(link("Release v0.1.5")).toBe(`${repo}/releases/tag/v0.1.5`);
  expect(screen.getAllByRole("link", { name: /^Download / })).toHaveLength(5);
});

it("links to the available packages and both Arch recipes for a new release", async () => {
  const packages = {
    "Windows EXE": "Tonearm_1.2.3_x64-setup.exe",
    "Windows MSI": "Tonearm_1.2.3_x64_en-US.msi",
    "Linux DEB": "Tonearm_1.2.3_amd64.deb",
    "Linux RPM": "Tonearm-1.2.3-1.x86_64.rpm",
    "Linux tar.xz": "tonearm-1.2.3-x86_64-linux.tar.xz",
  };
  const request = vi
    .fn()
    .mockResolvedValue(
      Response.json({ tag: "v1.2.3", files: Object.values(packages), arch: true }),
    );
  vi.stubGlobal("fetch", request);
  render(withSnapshot);
  await screen.findByText("Release v1.2.3");
  expect(request).toHaveBeenCalledWith("/api/releases/latest", expect.anything());
  expect(link("Release v1.2.3")).toBe(`${repo}/releases/tag/v1.2.3`);
  for (const [label, file] of Object.entries(packages)) {
    expect(link(`Download ${label}`)).toBe(`${repo}/releases/download/v1.2.3/${file}`);
  }
  expect(screen.queryByRole("link", { name: /Android/ })).toBeNull();
  expect(link("Release PKGBUILD")).toBe(`${repo}/releases/download/v1.2.3/PKGBUILD`);
  expect(link("Git PKGBUILD")).toBe(`${repo}/blob/main/packaging/arch/tonearm-git/PKGBUILD`);
});

it("does not invent links for missing packages", async () => {
  vi.stubGlobal(
    "fetch",
    vi.fn().mockResolvedValue(Response.json({ tag: "v1.1.0", files: ["Tonearm_1.1.0_amd64.deb"] })),
  );
  render(<GetIt />);
  await screen.findByText("Release v1.1.0");
  expect(screen.getAllByRole("link", { name: /^Download / })).toHaveLength(1);
  expect(screen.queryByText("Windows")).toBeNull();
  expect(screen.queryByRole("link", { name: "Release PKGBUILD" })).toBeNull();
});

it("keeps the source links and all three server setups usable without GitHub", async () => {
  vi.stubGlobal("fetch", vi.fn().mockResolvedValue(new Response(null, { status: 503 })));
  const { container } = render(<GetIt />);
  const compose = () => container.querySelector("pre code")?.textContent;
  expect(compose()).toContain("ghcr.io/azazel55605/tonearm:latest\n");
  fireEvent.click(screen.getByRole("radio", { name: "NVIDIA" }));
  expect(compose()).toContain("ghcr.io/azazel55605/tonearm:latest-nvidia\n");
  expect(compose()).toContain("NVIDIA_DRIVER_CAPABILITIES: compute,video,utility");
  expect(compose()).toContain("driver: nvidia");
  fireEvent.click(screen.getByRole("radio", { name: "Slim" }));
  expect(compose()).toContain("ghcr.io/azazel55605/tonearm:latest-slim\n");
  expect(compose()).not.toContain("driver: nvidia");
  await screen.findByText("Releases on GitHub");
  expect(link("Releases on GitHub")).toBe(`${repo}/releases`);
  expect(link("Git PKGBUILD")).toContain("tonearm-git/PKGBUILD");
  expect(screen.queryByRole("link", { name: "Release PKGBUILD" })).toBeNull();
});

it("names the chosen image tag and copies its Compose file", async () => {
  vi.stubGlobal("fetch", vi.fn().mockResolvedValue(new Response(null, { status: 503 })));
  const writeText = vi.fn().mockResolvedValue(undefined);
  vi.stubGlobal("navigator", { ...navigator, clipboard: { writeText } });
  const { container } = render(<GetIt />);
  fireEvent.click(screen.getByRole("radio", { name: "Slim" }));
  expect(screen.getByText("latest-slim")).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Copy" }));
  await screen.findByRole("button", { name: "Copied" });
  expect(writeText).toHaveBeenCalledWith(container.querySelector("pre code")?.textContent);
  expect(screen.getByRole("status").textContent).toBe("Compose file copied");
});
