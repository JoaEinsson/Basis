import { fireEvent, render } from "@testing-library/react";
import { afterEach, expect, it, vi } from "vitest";
import { Launch } from "./Launch";
import { sampleRibbon, waveAt } from "./launchWaves";

vi.mock("../../theme/ThemeProvider", () => ({
  useTheme: () => ({ resolved: {} }),
}));
afterEach(() => vi.unstubAllGlobals());

it("opens the four rings into mirrored ribbons before handing off to BasisMark", () => {
  const points = sampleRibbon({
    getTotalLength: () => 432,
    getPointAtLength: (n: number) => ({ x: 401 + n, y: 323 }),
  } as unknown as SVGPathElement);
  const paths = [0, 1, 2, 3].map((i) => waveAt(points, i, 428));
  expect(new Set(paths.map((p) => p.d)).size).toBe(4);
  expect(paths.every((p) => p.alpha > 0 && p.alpha <= 1)).toBe(true);
  expect(waveAt(points, 3, 80).alpha).toBe(0);
  expect(waveAt(points, 0, 1000).d).toMatch(/^M-237,-334 /);
  for (const time of [0, 350, 690, 1000, 1350]) {
    const p = waveAt(points, 2, time);
    expect(p.d).not.toMatch(/NaN|Infinity/);
    expect(p.alpha).toBeGreaterThanOrEqual(0);
    expect(p.alpha).toBeLessThanOrEqual(1);
  }
});

it("lets input dismiss the intro before the curtain finishes", () => {
  vi.stubGlobal("matchMedia", () => ({ matches: false }));
  const done = vi.fn();
  const { container, unmount } = render(<Launch ready done={done} />);
  expect(
    container.querySelectorAll(".basis-launch svg:first-child path"),
  ).toHaveLength(8);
  expect(container.querySelector(".brand-mark")).toBeInTheDocument();
  fireEvent.keyDown(window, { key: "Tab" });
  expect(done).toHaveBeenCalledOnce();
  unmount();
  fireEvent.pointerDown(window);
  expect(done).toHaveBeenCalledOnce();
});

it("skips the entire intro for reduced motion", () => {
  vi.stubGlobal("matchMedia", () => ({ matches: true }));
  const { container } = render(<Launch ready done={vi.fn()} />);
  expect(container).toBeEmptyDOMElement();
});
