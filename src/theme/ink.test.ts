import { expect, it } from "vitest";
import { inkSimulation, quiet } from "./ink";

function burst(viscosity: number, decay: number, force: number) {
  const step = inkSimulation(viscosity, decay);
  return Array.from({ length: 36 }, (_, i) => {
    const paths = step(
      {
        ...quiet,
        attack: i === 0 ? force : 0,
        hit: force * Math.exp((-i * 126) / decay),
      },
      42,
      1,
    );
    for (const path of paths) {
      expect(path).not.toMatch(/NaN|Infinity/);
      expect(path).toMatch(/^M.*Z$/);
    }
    return paths[0].split("M").length - 1;
  });
}

it("ripples, detaches droplets and rejoins with a slower release for viscous ink", () => {
  const acid = burst(0.13, 780, 1);
  const iris = burst(0.88, 1360, 1);
  const small = burst(0.13, 780, 0.22);
  const medium = burst(0.13, 780, 0.52);
  expect(Math.max(...small)).toBe(1);
  expect(medium[7]).toBeGreaterThan(1);
  expect(acid[7]).toBeGreaterThan(medium[7]);
  expect(acid.findIndex((x) => x > 1)).toBeLessThan(
    iris.findIndex((x) => x > 1),
  );
  expect(acid[21]).toBe(1);
  expect(iris[21]).toBeGreaterThan(1);
  expect(iris.at(-1)).toBe(1);
});
it("keeps a still surface when response is disabled", () => {
  const step = inkSimulation(0, 300);
  const rest = step(quiet, 0, 0);
  expect(step({ ...quiet, attack: 1, hit: 1, sway: 1 }, 200, 0)).toEqual(rest);
});
