import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { useTheme } from "../../theme/ThemeProvider";
import { BasisMark } from "./BasisMark";
import { ribbons, sampleRibbon, waveAt } from "./launchWaves";

function CircularWaves() {
  const ref = useRef<SVGSVGElement>(null);
  useLayoutEffect(() => {
    const svg = ref.current;
    if (!svg) return;
    const paths = Array.from(svg.querySelectorAll("path"));
    if (!paths[0]?.getTotalLength) return;
    // Sample independent curves so replaying the effect never reads a
    // partially animated frame from the visible paths.
    const curve = document.createElementNS(
      "http://www.w3.org/2000/svg",
      "path",
    );
    const samples = ribbons.map((d) => {
      curve.setAttribute("d", d);
      return sampleRibbon(curve);
    });
    let frame = 0;
    const start = performance.now();
    const draw = (now: number) => {
      const time = Math.min(1036, now - start);
      samples.forEach((points, i) => {
        const { d, alpha } = waveAt(points, i, time);
        for (const path of [paths[i], paths[i + ribbons.length]]) {
          path.setAttribute("d", d);
          path.setAttribute("opacity", String(alpha));
        }
      });
      if (time < 1036) frame = requestAnimationFrame(draw);
    };
    draw(start);
    return () => cancelAnimationFrame(frame);
  }, []);
  return (
    <svg ref={ref} viewBox="-940 -940 1880 1880" fill="currentColor">
      {[1, -1].map((side) => (
        <g key={side} transform={`scale(1 ${side})`}>
          {ribbons.map((d) => (
            <path key={d} />
          ))}
        </g>
      ))}
    </svg>
  );
}

export function Launch({ ready, done }: { ready: boolean; done: () => void }) {
  const { resolved, error } = useTheme();
  const show = !!(ready || resolved || error);
  const [motion] = useState(
    () => !window.matchMedia?.("(prefers-reduced-motion: reduce)").matches,
  );
  useEffect(() => {
    // Never cover an interaction or wait indefinitely for restoration.
    const finish = () => done();
    const id = setTimeout(finish, !motion ? 0 : show ? 1450 : 1600);
    window.addEventListener("pointerdown", finish, true);
    window.addEventListener("keydown", finish, true);
    return () => {
      clearTimeout(id);
      window.removeEventListener("pointerdown", finish, true);
      window.removeEventListener("keydown", finish, true);
    };
  }, [show, done, motion]);
  if (!motion || !show) return null;
  return (
    <div
      className="basis-launch"
      aria-hidden="true"
      onAnimationEnd={(e) => {
        if (e.target === e.currentTarget) done();
      }}
    >
      <CircularWaves />
      <BasisMark />
    </div>
  );
}
