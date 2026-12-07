import { afterEach, describe, expect, it } from "vitest";
import { cleanup, render, screen } from "@testing-library/react";
import { Progress, SelectField, TextField } from "./Form";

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
  it("renders its options", () => {
    render(
      <SelectField
        label="Role"
        defaultValue="admin"
        options={[
          { value: "user", label: "Listener" },
          { value: "admin", label: "Admin" },
        ]}
      />,
    );
    const select = screen.getByLabelText<HTMLSelectElement>("Role");
    expect(select.value).toBe("admin");
    expect(select.options).toHaveLength(2);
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
