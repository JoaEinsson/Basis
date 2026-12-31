import { type RefObject, useLayoutEffect, useRef } from "react";

type Size = { width: number; height: number };

function sizeOf(panel: HTMLElement): Size {
  return { width: panel.offsetWidth, height: panel.offsetHeight };
}

function timing(panel: HTMLElement) {
  if (
    !panel.animate ||
    document.documentElement.dataset.themeReducedMotion === "true" ||
    window.matchMedia?.("(prefers-reduced-motion: reduce)").matches
  )
    return;
  const style = getComputedStyle(panel);
  const time = style.getPropertyValue("--mv-motion-overlay").trim();
  const duration = parseFloat(time) * (time.endsWith("ms") ? 1 : 1000);
  if (duration > 0)
    return {
      duration,
      easing:
        style.getPropertyValue("--mv-motion-easing-emphasized").trim() ||
        "ease",
    };
}

// A different dialog can replace this one in the same React commit (e.g.
// track details → credits). Never carry a frame over to a later opening.
type Frame = { size: Size; top: number };
let outgoing: { panel: HTMLElement; frame: Frame } | undefined;

function capture(panel: HTMLElement): Frame {
  return { size: sizeOf(panel), top: panel.getBoundingClientRect().top };
}

export function usePopupMotion(
  ref: RefObject<HTMLElement | null>,
  open = true,
  step?: string | number,
) {
  const start = useRef<Frame | undefined>(undefined);
  const changeStep = useRef<(() => void) | null>(null);

  useLayoutEffect(() => {
    const panel = ref.current;
    if (!open || !panel || !panel.animate) return;
    const modal = panel.getAttribute("aria-modal") === "true";
    // StrictMode replays layout effects on the same element before paint.
    if (modal && outgoing?.panel !== panel) start.current = outgoing?.frame;
    const previous = start.current;
    if (modal) outgoing = undefined;
    let size = sizeOf(panel);
    let resize: Animation | undefined;
    let content: Animation[] = [];

    const fit = (from: Size, top?: number) => {
      const to = sizeOf(panel);
      size = to;
      if (
        from.height === to.height &&
        from.width === to.width &&
        top === undefined
      )
        return;
      const options = timing(panel);
      if (!options) return;
      const first = { width: from.width + "px", height: from.height + "px" };
      const last = { width: to.width + "px", height: to.height + "px" };
      // Read the new grid's alignment at the starting size. Its own
      // centering will take care of the rest as the height changes.
      const motion = panel.animate([first, last], {
        ...options,
        fill: "backwards",
      });
      resize = motion;
      if (
        top !== undefined &&
        typeof KeyframeEffect !== "undefined" &&
        motion.effect instanceof KeyframeEffect
      ) {
        const dy = top - panel.getBoundingClientRect().top;
        if (dy)
          motion.effect.setKeyframes([
            { ...first, translate: "0 " + dy + "px" },
            { ...last, translate: "0 0" },
          ]);
      }
      motion.onfinish = () => {
        if (resize !== motion) return;
        resize = undefined;
        // Content may have loaded while the outer box had a fixed height.
        fit(size);
      };
    };

    const reveal = () => {
      content.forEach((a) => a.cancel());
      const options = timing(panel);
      if (!options) return;
      const parts = panel.querySelectorAll<HTMLElement>(
        "[data-dialog-content]",
      );
      content = Array.from(parts.length ? parts : panel.children, (child) =>
        child.animate(
          [
            { opacity: 0, translate: "0 var(--mv-motion-distance-overlay)" },
            { opacity: 1, translate: "0 0" },
          ],
          options,
        ),
      );
    };

    if (previous) {
      if (panel.parentElement) panel.parentElement.dataset.replacing = "true";
      fit(previous.size, previous.top);
      reveal();
    }

    changeStep.current = () => {
      const from = resize ? capture(panel) : { size, top: undefined };
      resize?.cancel();
      resize = undefined;
      fit(from.size, from.top);
      reveal();
    };

    // Ignore frames produced by our own animation. Observe the natural box
    // again at the end, including changes from asynchronous results.
    const observer =
      typeof ResizeObserver !== "undefined"
        ? new ResizeObserver(() => {
            if (!resize) fit(size);
          })
        : undefined;
    observer?.observe(panel, { box: "border-box" });
    return () => {
      if (modal) {
        const entry = { panel, frame: capture(panel) };
        outgoing = entry;
        queueMicrotask(() => {
          if (outgoing === entry) outgoing = undefined;
        });
      }
      observer?.disconnect();
      resize?.cancel();
      resize = undefined;
      content.forEach((a) => a.cancel());
      changeStep.current = null;
    };
  }, [open, ref]);

  const last = useRef(step);
  useLayoutEffect(() => {
    if (last.current !== step) changeStep.current?.();
    last.current = step;
  }, [step]);
}
