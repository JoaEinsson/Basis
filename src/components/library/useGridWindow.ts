import { useLayoutEffect, useRef, useState } from "react";

// The CSS grid owns column count, density, font metrics and cover size.
// Only window uniform rows. Preserve natural Tab order for keyboard users.
export function useGridWindow(count: number, layout: string) {
  const ref = useRef<HTMLDivElement>(null);
  const [range, setRange] = useState({ start: 0, end: 48, top: 0, bottom: 0 });
  const [keyboard, setKeyboard] = useState(false);
  const [canMeasure, setCanMeasure] = useState(true);
  const enabled =
    count > 60 &&
    canMeasure &&
    !keyboard &&
    typeof ResizeObserver !== "undefined";
  useLayoutEffect(() => {
    if (!keyboard) return;
    const resume = () => {
      if (!ref.current?.contains(document.activeElement)) setKeyboard(false);
    };
    document.addEventListener("pointerup", resume);
    return () => document.removeEventListener("pointerup", resume);
  }, [keyboard]);
  useLayoutEffect(() => {
    const grid = ref.current;
    const canvas = grid?.closest<HTMLElement>(".main-canvas");
    if (!enabled) return;
    if (!grid || !canvas) {
      setCanMeasure(false);
      return;
    }
    let frame = 0;
    let columns = 1,
      step = 0,
      gap = 0;
    const update = () => {
      frame = 0;
      if (!step) return;
      const offset =
        canvas.getBoundingClientRect().top - grid.getBoundingClientRect().top;
      const rows = Math.ceil(count / columns);
      const first = Math.min(
        rows - 1,
        Math.max(0, Math.floor(offset / step) - 3),
      );
      const last = Math.min(
        rows,
        Math.max(
          first + 1,
          Math.ceil((offset + canvas.clientHeight) / step) + 3,
        ),
      );
      const start = first * columns,
        end = Math.min(count, last * columns);
      const top = Math.max(0, first * step - gap),
        bottom = Math.max(0, (rows - last) * step - gap);
      setRange((old) =>
        old.start === start &&
        old.end === end &&
        old.top === top &&
        old.bottom === bottom
          ? old
          : { start, end, top, bottom },
      );
    };
    const measure = () => {
      const tile = grid.querySelector<HTMLElement>(
        ":scope > :not([data-grid-spacer])",
      );
      if (!tile || !tile.offsetHeight) return;
      const style = getComputedStyle(grid);
      columns = Math.max(1, style.gridTemplateColumns.split(" ").length);
      gap = parseFloat(style.rowGap) || 0;
      // Ignore temporary hover/entrance transforms when computing spacers.
      step =
        (parseFloat(getComputedStyle(tile).height) || tile.offsetHeight) + gap;
      update();
    };
    const schedule = () => {
      if (!frame) frame = requestAnimationFrame(update);
    };
    const observer = new ResizeObserver(measure);
    observer.observe(grid);
    observer.observe(canvas);
    const tile = grid.querySelector(":scope > :not([data-grid-spacer])");
    if (tile) observer.observe(tile);
    const key = (event: KeyboardEvent) => {
      if (
        event.key === "Tab" &&
        (grid.contains(document.activeElement) || grid.matches(":focus-within"))
      )
        setKeyboard(true);
    };
    document.addEventListener("keydown", key, true);
    canvas.addEventListener("scroll", schedule, { passive: true });
    measure();
    return () => {
      document.removeEventListener("keydown", key, true);
      observer.disconnect();
      canvas.removeEventListener("scroll", schedule);
      cancelAnimationFrame(frame);
    };
  }, [enabled, count, layout, range.start]);
  return {
    ref,
    ...(enabled && range.start < count
      ? range
      : { start: 0, end: count, top: 0, bottom: 0 }),
  };
}
