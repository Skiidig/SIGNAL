import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { NumberField, ToastRegion } from "./Primitives";

describe("NumberField draft commits", () => {
  afterEach(cleanup);

  it("keeps keystrokes local and commits the clamped value on blur", () => {
    const onChange = vi.fn();
    render(
      <NumberField
        id="timeout"
        label="Timeout"
        value={15}
        min={1}
        max={240}
        onChange={onChange}
      />,
    );
    const input = screen.getByLabelText("Timeout") as HTMLInputElement;

    fireEvent.change(input, { target: { value: "2" } });
    expect(input.value).toBe("2");
    expect(onChange).not.toHaveBeenCalled();

    fireEvent.change(input, { target: { value: "20" } });
    fireEvent.blur(input);
    expect(onChange).toHaveBeenCalledTimes(1);
    expect(onChange).toHaveBeenCalledWith(20);
    expect(input.value).toBe("20");
  });

  it("clamps on Enter and reverts an invalid empty draft on blur", () => {
    const onChange = vi.fn();
    render(
      <NumberField
        id="timeout-2"
        label="Timeout"
        value={15}
        min={1}
        max={240}
        onChange={onChange}
      />,
    );
    const input = screen.getByLabelText("Timeout") as HTMLInputElement;

    fireEvent.change(input, { target: { value: "999" } });
    fireEvent.keyDown(input, { key: "Enter" });
    expect(onChange).toHaveBeenCalledTimes(1);
    expect(onChange).toHaveBeenCalledWith(240);
    expect(input.value).toBe("240");

    fireEvent.change(input, { target: { value: "" } });
    fireEvent.blur(input);
    expect(onChange).toHaveBeenCalledTimes(1);
    expect(input.value).toBe("15");
  });
});

describe("ToastRegion tones", () => {
  afterEach(cleanup);

  it("uses the alert icon for danger toasts", () => {
    const { container: danger } = render(
      <ToastRegion toasts={[{ id: 1, tone: "danger", message: "Save failed" }]} />,
    );
    const { container: alert } = render(
      <ToastRegion toasts={[{ id: 2, tone: "warn", message: "Clipboard unavailable" }]} />,
    );
    expect(danger.querySelector("svg")?.innerHTML).toBe(alert.querySelector("svg")?.innerHTML);
  });
});
