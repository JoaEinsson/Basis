// A bounded 2D implicit surface. Unlike a radial outline it can develop
// necks, break into islands, and reconnect without swapping SVG elements.
const step = 3,
  cols = 165,
  rows = 165,
  margin = 3;
const thresholds = [0, 17, 36, 58];
export type Motion = {
  attack: number;
  hit: number;
  sway: number;
  phase: number;
  shimmer: number;
};
export const quiet: Motion = {
  attack: 0,
  hit: 0,
  sway: 0,
  phase: 0,
  shimmer: 0,
};
const anchors = [
  [0, 0, 109],
  [12, 89, 76],
  [81, 39, 71],
  [139, 17, 50],
  [190, 4, 28],
  [10, 164, 53],
  [36, 201, 35],
  [11, 237, 24],
  [84, 116, 40],
];
const clamp = (n: number) => Math.min(1, Math.max(0, n));
type Drop = {
  age: number;
  life: number;
  angle: number;
  reach: number;
  radius: number;
  drift: number;
  start: number;
};

// Rasterize only the neighbourhood of each particle. A polynomial smooth
// union rounds the junctions. Elongation follows the direction of flight.
function deposit(
  field: Float32Array,
  x: number,
  y: number,
  r: number,
  k: number,
  angle = 0,
  stretch = 1,
) {
  const span = (r + k) * stretch;
  const left = Math.max(0, Math.floor((x - span) / step) + margin);
  const right = Math.min(cols - 1, Math.ceil((x + span) / step) + margin);
  const bottom = Math.max(0, Math.floor((y - span) / step) + margin);
  const top = Math.min(rows - 1, Math.ceil((y + span) / step) + margin);
  const cos = Math.cos(angle),
    sin = Math.sin(angle);
  for (let j = bottom; j <= top; j++) {
    const dy = (j - margin) * step - y;
    for (let i = left; i <= right; i++) {
      const dx = (i - margin) * step - x;
      const u = (dx * cos + dy * sin) / stretch,
        v = dy * cos - dx * sin;
      const value = r - Math.sqrt(u * u + v * v);
      const index = j * cols + i,
        old = field[index];
      if (value <= old - k) continue;
      const weight = Math.max(0, k - Math.abs(value - old));
      field[index] = Math.max(value, old) + (weight * weight) / (4 * k);
    }
  }
}

// Marching squares. Shared edges are identified by grid vertex and axis.
// Pad the two canvas edges so the liquid closes outside the visible area.
function outline(
  field: Float32Array,
  level: number,
  links: Int32Array,
  other: Int32Array,
) {
  links.fill(-1);
  other.fill(-1);
  const connect = (a: number, b: number) => {
    (links[a] < 0 ? links : other)[a] = b;
    (links[b] < 0 ? links : other)[b] = a;
  };
  for (let j = 0; j < rows - 1; j++) {
    for (let i = 0; i < cols - 1; i++) {
      const n = j * cols + i;
      const a = field[n],
        b = field[n + 1],
        c = field[n + 1 + cols],
        d = field[n + cols];
      const mask =
        Number(a >= level) +
        2 * Number(b >= level) +
        4 * Number(c >= level) +
        8 * Number(d >= level);
      if (mask === 0 || mask === 15) continue;
      const bottom = 2 * n,
        right = bottom + 3,
        top = bottom + 2 * cols,
        left = bottom + 1;
      switch (mask) {
        case 1:
        case 14:
          connect(left, bottom);
          break;
        case 2:
        case 13:
          connect(bottom, right);
          break;
        case 3:
        case 12:
          connect(left, right);
          break;
        case 4:
        case 11:
          connect(right, top);
          break;
        case 6:
        case 9:
          connect(bottom, top);
          break;
        case 7:
        case 8:
          connect(left, top);
          break;
        default:
          if ((a - level) * (c - level) > (b - level) * (d - level)) {
            connect(bottom, right);
            connect(left, top);
          } else {
            connect(left, bottom);
            connect(right, top);
          }
      }
    }
  }
  let path = "";
  for (let start = 0; start < links.length; start++) {
    if (links[start] < 0) continue;
    let edge = start,
      previous = -1;
    const points: number[] = [];
    do {
      const n = edge >> 1,
        vertical = edge & 1;
      const t =
        (level - field[n]) / (field[n + (vertical ? cols : 1)] - field[n]);
      const x = ((n % cols) - margin + (vertical ? 0 : t)) * step;
      const y = (Math.floor(n / cols) - margin + (vertical ? t : 0)) * step;
      points.push(x, y);
      const next = links[edge] === previous ? other[edge] : links[edge];
      links[edge] = -1;
      previous = edge;
      edge = next;
    } while (edge >= 0 && edge !== start);
    if (points.length < 6) continue;
    const count = points.length;
    const pair = (x: number, y: number) => x.toFixed(1) + " " + y.toFixed(1);
    const mid = (i: number, j: number) =>
      pair((points[i] + points[j]) / 2, (points[i + 1] + points[j + 1]) / 2);
    path += "M" + mid(count - 2, 0);
    for (let i = 0; i < count; i += 2) {
      path +=
        "Q" + pair(points[i], points[i + 1]) + " " + mid(i, (i + 2) % count);
    }
    path += "Z";
  }
  return path;
}

export function inkSimulation(viscosity: number, decay: number) {
  const field = new Float32Array(cols * rows),
    links = new Int32Array(field.length * 2),
    other = new Int32Array(links.length);
  const drops: Drop[] = [];
  const nodes = anchors.map(() => ({ speed: 0, offset: 0 }));
  let serial = 0,
    age = 0;
  const thin = 1 - viscosity;
  const edgeRadius = (angle: number) => {
    let radius = 0;
    const cos = Math.cos(angle),
      sin = Math.sin(angle);
    for (const [x, y, r] of anchors) {
      const side = x * sin - y * cos;
      if (Math.abs(side) < r)
        radius = Math.max(
          radius,
          x * cos + y * sin + Math.sqrt(r * r - side * side),
        );
    }
    return radius;
  };
  function strike(force: number) {
    serial++;
    const direction = 0.28 + ((serial * 0.618) % 1) * 1.02;
    const strong = force >= 0.68;
    const count = strong
      ? Math.round(5 + thin * 7)
      : force >= 0.33
        ? Math.round(2 + thin * 2)
        : 0;
    // The surface yields under a sudden load. Weaker forces mostly move
    // neighbouring nodes together, stronger ones eject a fan of droplets.
    const yieldFactor = force * (0.4 + force * 0.8);
    for (const [i, node] of nodes.entries()) {
      const [x, y] = anchors[i];
      const weight = 0.38 + 0.62 * Math.cos((Math.atan2(y, x) - direction) * 4);
      node.speed += yieldFactor * (180 + thin * 370) * weight;
    }
    for (let i = 0; i < count; i++) {
      const seed = serial * 31 + i * 13;
      const unit = (n: number) => 0.5 + 0.5 * Math.sin(seed * n);
      // Keep one spray at the open edge beside the cover in split view.
      const angle =
        i === 0
          ? direction
          : i === 1
            ? 1.445 + unit(1.72) * 0.085
            : 0.13 + unit(1.72) * 1.29;
      const radius =
        (i === 0 ? 14 + viscosity * 8 : 3 + unit(2.12) * 6 + viscosity * 4) *
        (0.66 + force * 0.4);
      const life = decay * (0.63 + unit(1.3) * 0.45);
      // Smaller drops travel farther. Reserve the long jets for steep attacks.
      const spray = force ** 2 * (1 - radius / 34) * (i % 3 === 0 ? 0.15 : 1);
      const reach =
        (50 + thin * 52 + unit(0.4) * 64) * (0.48 + 0.64 * force) +
        spray * (60 + thin * 50 + unit(4.1) * 50);
      const start = edgeRadius(angle) - radius * 0.6;
      drops.push({
        age: -unit(5.4) * 65,
        life,
        angle,
        radius,
        reach: Math.min(
          reach,
          (i % 3 === 0 ? 326 : i === 1 ? 375 : 440) - start,
        ),
        drift: (unit(3.3) - 0.5) * (i === 1 ? 0.08 : 0.36),
        start,
      });
    }
    if (drops.length > 38) drops.splice(0, drops.length - 38);
  }
  return (motion: Motion, ms: number, response: number) => {
    const dt = Math.max(0, Math.min(ms, 650));
    if (motion.attack * response > 0.08)
      strike(clamp(motion.attack * response));
    age += dt;
    const slices = Math.max(1, Math.ceil(dt / 10)),
      delta = dt / slices / 1000;
    for (let n = 0; n < slices; n++) {
      for (const node of nodes) {
        const shear = clamp(Math.abs(node.speed) / 360);
        const drag = 11 + viscosity * 9 * (1 - shear * 0.7);
        node.speed +=
          (-node.offset * (78 + thin * 80) - node.speed * drag) * delta;
        node.offset = Math.max(
          -16,
          Math.min(43, node.offset + node.speed * delta),
        );
      }
    }
    field.fill(-100);
    const pressure = motion.hit * response,
      sway = motion.sway * response;
    for (const [i, [x, y, r]] of anchors.entries()) {
      const wave = Math.sin(motion.phase * 1.3 + i * 1.8);
      const lag = Math.sin(age / 175 - i * 1.3) * pressure;
      const outward =
        nodes[i].offset + pressure * (9 + 6 * wave) + sway * 7 * wave;
      const angle = Math.atan2(y, x);
      const bend = sway * 10 * Math.sin(motion.phase + i) + lag * 5;
      deposit(
        field,
        x + outward * Math.cos(angle) - bend * Math.sin(angle),
        y + outward * Math.sin(angle) + bend * Math.cos(angle),
        r + lag * 3,
        29 + viscosity * 20,
      );
    }
    for (let i = drops.length - 1; i >= 0; i--) {
      const d = drops[i];
      d.age += dt;
      if (d.age >= d.life) {
        drops.splice(i, 1);
        continue;
      }
      if (d.age <= 0) continue;
      const t = d.age / d.life;
      const travel = Math.sin(Math.PI * Math.pow(t, 0.58 + 0.32 * viscosity));
      const angle = d.angle + d.drift * travel;
      const length = d.start + d.reach * travel;
      const x = length * Math.cos(angle),
        y = length * Math.sin(angle);
      const stretch =
        1 + (0.4 + viscosity * 0.75) * Math.exp(-(((t - 0.11) / 0.13) ** 2));
      const radius = d.radius * Math.min(1, t * 18, (1 - t) * 10);
      const tension = 7 + viscosity * 18;
      deposit(field, x, y, radius, tension, angle, stretch);
      // A thick ligament pinches off behind the fast leading drop.
      const pinch = 0.13 + viscosity * 0.24;
      if (t < pinch) {
        const pull = 1 - (t / pinch) ** 2;
        const half = (length - d.start) * 0.5 * pull;
        const neck = d.start + half;
        const width = radius * (0.48 + viscosity * 0.36) * pull;
        if (width > 1)
          deposit(
            field,
            neck * Math.cos(angle),
            neck * Math.sin(angle),
            width,
            Math.min(tension * pull, width * 0.85),
            angle,
            1 + half / width,
          );
      }
    }
    for (let j = 0; j < rows; j++) {
      field[j * cols] = -100;
      field[j * cols + cols - 1] = -100;
    }
    field.fill(-100, 0, cols);
    field.fill(-100, field.length - cols);
    return thresholds.map((level) => outline(field, level, links, other));
  };
}
