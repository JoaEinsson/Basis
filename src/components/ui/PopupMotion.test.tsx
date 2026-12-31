import { render, screen } from "@testing-library/react";
import { StrictMode } from "react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { Dialog } from "./Dialog";

const animate = vi.fn(() => ({ cancel: vi.fn() }));
const original = Object.getOwnPropertyDescriptor(Element.prototype, "animate");
const style = document.createElement("style");
style.textContent = ".ui-dialog { --mv-motion-overlay: 180ms; }";

beforeEach(() => {
  document.head.append(style);
  Object.defineProperty(Element.prototype, "animate", {
    configurable: true,
    value: animate,
  });
  vi.spyOn(HTMLElement.prototype, "offsetHeight", "get").mockImplementation(
    function (this: HTMLElement) {
      return this.getAttribute("aria-label") === "Credits" ? 280 : 600;
    },
  );
});

afterEach(() => {
  style.remove();
  delete document.documentElement.dataset.themeReducedMotion;
  if (original) Object.defineProperty(Element.prototype, "animate", original);
  else Reflect.deleteProperty(Element.prototype, "animate");
  animate.mockClear();
  vi.restoreAllMocks();
});

function view(name: string, step = "list", text = "") {
  return (
    <StrictMode>
      <Dialog key={name} ariaLabel={name} step={step} onClose={() => {}}>
        <h2>{name}</h2>
        <div data-dialog-content>{text}</div>
      </Dialog>
    </StrictMode>
  );
}

it("continues from the previous dialog size in both directions, even under StrictMode", () => {
  const { rerender } = render(view("Details"));
  rerender(view("Credits"));
  expect(animate).toHaveBeenCalledWith(
    [
      expect.objectContaining({ height: "600px" }),
      expect.objectContaining({ height: "280px" }),
    ],
    expect.objectContaining({ duration: 180 }),
  );
  animate.mockClear();
  rerender(view("Details"));
  expect(animate).toHaveBeenCalledWith(
    [
      expect.objectContaining({ height: "280px" }),
      expect.objectContaining({ height: "600px" }),
    ],
    expect.objectContaining({ duration: 180 }),
  );
});

it("reveals only the changed page at equal height and leaves typing alone", () => {
  const { rerender } = render(view("Credits"));
  rerender(view("Credits", "form", "A"));
  expect(animate.mock.contexts).toEqual([screen.getByText("A")]);
  rerender(view("Credits", "form", "Ana"));
  expect(animate).toHaveBeenCalledTimes(1);
});

it("skips size and page motion when reduced motion is enabled", () => {
  document.documentElement.dataset.themeReducedMotion = "true";
  const { rerender } = render(view("Details"));
  rerender(view("Credits"));
  rerender(view("Credits", "form"));
  expect(animate).not.toHaveBeenCalled();
});
