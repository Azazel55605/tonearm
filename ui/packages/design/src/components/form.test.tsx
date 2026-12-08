import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { Checkbox, Progress, SelectField, TextField } from "./Form";

afterEach(cleanup);

describe("TextField", () => {
  it("labels the input and links its hint", () => {
    render(<TextField label="Folder path" hint="An absolute path." />);
    const input = screen.getByLabelText("Folder path");
    expect(input.getAttribute("aria-describedby")).toBeTruthy();
    expect(document.getElementById(input.getAttribute("aria-describedby") ?? "")?.textContent).toBe(
      "An absolute path.",
    );
  });

  it("shows an error in place of the hint and marks the input invalid", () => {
    render(<TextField label="Password" hint="At least 8" error="Too short." />);
    const input = screen.getByLabelText("Password");
    expect(input.getAttribute("aria-invalid")).toBe("true");
    expect(screen.getByRole("alert").textContent).toBe("Too short.");
    expect(screen.queryByText("At least 8")).toBeNull();
  });
});

describe("SelectField", () => {
  const options = [
    { value: "user", label: "Listener" },
    { value: "admin", label: "Admin" },
    { value: "guest", label: "Guest" },
  ];

  it("shows the chosen option and opens a list", () => {
    render(<SelectField label="Role" defaultValue="admin" options={options} />);
    const box = screen.getByRole("combobox", { name: "Role" });
    expect(box.textContent).toBe("Admin");
    expect(box.getAttribute("aria-expanded")).toBe("false");
    fireEvent.click(box);
    expect(box.getAttribute("aria-expanded")).toBe("true");
    expect(screen.getAllByRole("option")).toHaveLength(3);
    expect(screen.getByRole("option", { name: "Admin" }).getAttribute("aria-selected")).toBe(
      "true",
    );
  });

  it("is driven by the keyboard and reports changes", () => {
    const onChange = vi.fn();
    render(<SelectField label="Role" value="user" options={options} onChange={onChange} />);
    const box = screen.getByRole("combobox", { name: "Role" });
    fireEvent.keyDown(box, { key: "ArrowDown" }); // opens on the current option
    fireEvent.keyDown(box, { key: "ArrowDown" });
    expect(box.getAttribute("aria-activedescendant")).toMatch(/opt-1$/);
    fireEvent.keyDown(box, { key: "Enter" });
    expect(onChange).toHaveBeenCalledWith({ target: { value: "admin" } });
    expect(box.getAttribute("aria-expanded")).toBe("false");
    // Typing a letter picks the first match while closed.
    fireEvent.keyDown(box, { key: "g" });
    expect(onChange).toHaveBeenLastCalledWith({ target: { value: "guest" } });
    // Escape closes without choosing.
    fireEvent.keyDown(box, { key: "End" });
    fireEvent.keyDown(box, { key: "Escape" });
    expect(onChange).toHaveBeenCalledTimes(2);
  });

  it("chooses with a click", () => {
    const onChange = vi.fn();
    render(<SelectField label="Role" defaultValue="user" options={options} onChange={onChange} />);
    fireEvent.click(screen.getByRole("combobox", { name: "Role" }));
    fireEvent.click(screen.getByRole("option", { name: "Guest" }));
    expect(onChange).toHaveBeenCalledWith({ target: { value: "guest" } });
    expect(screen.getByRole("combobox", { name: "Role" }).textContent).toBe("Guest");
  });
});

describe("Checkbox", () => {
  it("is a labelled checkbox", () => {
    render(<Checkbox label="Accept a self-signed certificate" hint="Only for your own server." />);
    const box = screen.getByRole("checkbox", { name: /Accept a self-signed certificate/ });
    fireEvent.click(box);
    expect((box as HTMLInputElement).checked).toBe(true);
  });
});

describe("Progress", () => {
  it("reports a clamped percentage", () => {
    render(<Progress label="Scan" value={1.4} />);
    expect(screen.getByRole("progressbar").getAttribute("aria-valuenow")).toBe("100");
  });

  it("is indeterminate without a value", () => {
    render(<Progress label="Scan" />);
    const bar = screen.getByRole("progressbar");
    expect(bar.getAttribute("aria-valuenow")).toBeNull();
    expect(bar.hasAttribute("data-indeterminate")).toBe(true);
  });
});
