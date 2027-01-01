import { afterEach, describe, expect, it } from "vitest";
import { cleanup, render, screen } from "@testing-library/react";
import { MemoryRouter } from "react-router";
import { useDemoPlayer } from "@tonearm/design/demo";
import { Opening } from "../sections/Opening";
import { BitPerfect } from "../sections/BitPerfect";
import { Apps } from "../sections/Apps";
import { Receivers } from "../sections/Receivers";
import { More } from "../sections/More";
import { HowItFits } from "../sections/HowItFits";
import { GetIt } from "../sections/GetIt";
import { Footer } from "../sections/Footer";
import type { DemoPlayer } from "../pages/Home";

afterEach(cleanup);

function WithPlayer({
  section: Section,
}: {
  section: (props: { player: DemoPlayer }) => React.ReactNode;
}) {
  return <Section player={useDemoPlayer()} />;
}

describe("Opening", () => {
  it("says what Tonearm is and offers one primary action", () => {
    const { container } = render(<WithPlayer section={Opening} />);
    expect(screen.getByRole("heading", { level: 1, name: "Tonearm" })).toBeTruthy();
    expect(screen.getByText(/bit-perfect music player for your own library/i)).toBeTruthy();
    expect(screen.getByRole("link", { name: "Get Tonearm" }).getAttribute("href")).toBe("#get-it");
    expect(container.querySelectorAll('a[data-variant="primary"]')).toHaveLength(1);
    expect(screen.getAllByRole("button", { name: /pause|play/i }).length).toBeGreaterThan(0);
    expect(screen.getByRole("group", { name: "A track playing in Tonearm" })).toBeTruthy();
  });
});

describe("BitPerfect", () => {
  it("shows an untouched path beside one that changes the audio", () => {
    const { container } = render(<BitPerfect />);
    expect(
      screen.getByRole("heading", { level: 2, name: "Bit-perfect, and it shows" }),
    ).toBeTruthy();
    expect(container.querySelectorAll(".ta-signal-panel")).toHaveLength(2);
    expect(screen.getByText("Untouched")).toBeTruthy();
    expect(screen.getByText("Changed on the way")).toBeTruthy();
  });
});

describe("Apps", () => {
  it("shows the desktop and phone apps with the same library", () => {
    render(<WithPlayer section={Apps} />);
    expect(
      screen.getByRole("heading", { level: 2, name: "Your library, everywhere" }),
    ).toBeTruthy();
    expect(screen.getByRole("figure", { name: "The desktop app" })).toBeTruthy();
    expect(screen.getByRole("figure", { name: "The phone app" })).toBeTruthy();
    expect(screen.getAllByText("Quiet Machinery").length).toBeGreaterThanOrEqual(2);
  });
});

describe("More", () => {
  it("names what else is included", () => {
    render(<More />);
    expect(screen.getByRole("heading", { level: 2, name: "More than a play button" })).toBeTruthy();
    expect(screen.getAllByRole("listitem")).toHaveLength(7);
    expect(screen.getByRole("heading", { level: 3, name: "Ambient sound" })).toBeTruthy();
  });
});

describe("Receivers", () => {
  it("lists each kind of receiver with a text status", () => {
    const { container } = render(<Receivers />);
    expect(screen.getByRole("heading", { level: 2, name: "Play to anything" })).toBeTruthy();
    for (const kind of ["UPnP/DLNA", "Chromecast", "Tonearm Connect"])
      expect(screen.getAllByText(kind).length).toBeGreaterThan(0);
    const badges = container.querySelectorAll("[data-receiver-status]");
    expect(badges.length).toBe(3);
    badges.forEach((b) => expect(b.textContent?.trim()).not.toBe(""));
  });
});

describe("HowItFits", () => {
  it("explains each part in a sentence and links to the details", () => {
    render(<HowItFits />);
    expect(screen.getByRole("heading", { level: 2, name: "How it fits together" })).toBeTruthy();
    for (const part of ["Server", "Engine", "Apps", "Casting", "Design system"])
      expect(screen.getByRole("heading", { level: 3, name: part })).toBeTruthy();
    expect(screen.getByRole("img", { name: /server.*apps.*receivers/i })).toBeTruthy();
    expect(screen.getByRole("link", { name: "Read the project plan" }).getAttribute("href")).toBe(
      "https://github.com/Azazel55605/tonearm/blob/main/docs/PLAN.md",
    );
  });
});

describe("GetIt", () => {
  it("gives the server setup and where to get the apps", () => {
    const { container } = render(<GetIt />);
    expect(container.querySelector("section#get-it")).toBeTruthy();
    expect(screen.getByRole("heading", { level: 2, name: "Get Tonearm" })).toBeTruthy();
    expect(container.querySelector("pre code")?.textContent).toContain(
      "ghcr.io/azazel55605/tonearm",
    );
    expect(screen.getByRole("link", { name: "Build the apps from source" })).toBeTruthy();
  });
});

describe("Footer", () => {
  it("names the licence and links to the code", () => {
    render(
      <MemoryRouter>
        <Footer />
      </MemoryRouter>,
    );
    expect(screen.getByText(/MIT licence/)).toBeTruthy();
    expect(screen.getByRole("link", { name: "GitHub" }).getAttribute("href")).toBe(
      "https://github.com/Azazel55605/tonearm",
    );
    expect(screen.getByRole("link", { name: "Privacy" }).getAttribute("href")).toBe("/privacy");
  });
});
