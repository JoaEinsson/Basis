// Each semicircle opens into a ribbon of the upper bowl of BasisMark.
// Reflect the same paths for the lower bowl. Only the exact mark stays.
export const ribbons = [
  "M401 323 H703 C883 323 921 555 763 602",
  "M401 411 H597 C704 411 725 536 813 568",
  "M401 482 H518 C614 482 645 600 749 597",
  "M401 543 H459 C534 543 574 622 701 612",
];

const clamp = (x: number) => Math.max(0, Math.min(1, x));
function ease(t: number) {
  const x = clamp(t);
  return x * x * (3 - 2 * x);
}
const mix = (a: number, b: number, t: number) => a + (b - a) * t;

export function sampleRibbon(curve: SVGPathElement) {
  const length = curve.getTotalLength();
  return Array.from({ length: 80 }, (_, k) => {
    const u = k / 79;
    const p = curve.getPointAtLength(length * u);
    return {
      x: p.x - 638,
      y: p.y - 623,
      rx: -Math.cos(u * Math.PI),
      ry: -Math.sin(u * Math.PI),
      taper: ease((u - 0.4) / 0.6) * 0.85,
    };
  });
}

export function waveAt(
  points: ReturnType<typeof sampleRibbon>,
  i: number,
  time: number,
) {
  const t = time - i * 83;
  const radius = (520 - i * 107) * (1 - (1 - clamp(t / 493)) ** 3);
  const m = ease((time - 432 - i * 48) / 395);
  const width = mix(7, [68, 50, 42, 34][i], m);
  const alpha = ease(t / 100) * mix(0.52 + i * 0.13, 1, m);
  const line = points.map(({ x, y, rx, ry }) => ({
    x: mix(rx * radius, x, m),
    y: mix(ry * radius, y, m),
  }));
  const outside = [],
    inside = [];
  for (let k = 0; k < line.length; k++) {
    const { x, y } = line[k];
    const a = line[k - 1] ?? line[k],
      b = line[k + 1] ?? line[k];
    const dx = b.x - a.x,
      dy = b.y - a.y;
    const f =
      (width * 0.5 * (1 - m * points[k].taper)) / (Math.hypot(dx, dy) || 1);
    outside.push(Math.round(x + dy * f) + "," + Math.round(y - dx * f));
    inside.push(Math.round(x - dy * f) + "," + Math.round(y + dx * f));
  }
  return {
    d: "M" + outside.join(" ") + " " + inside.reverse().join(" ") + "Z",
    alpha,
  };
}
