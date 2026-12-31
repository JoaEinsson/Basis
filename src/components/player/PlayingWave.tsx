import { tr } from "../../lib/i18n";

export function PlayingWave({ active }: { active: boolean }) {
  return (
    <svg
      role="img"
      aria-label={tr("Now playing")}
      className="playing-wave"
      data-active={active || undefined}
      viewBox="0 0 18 18"
      width="16"
      height="16"
      fill="currentColor"
    >
      {[4, 10, 16, 8, 12, 5].map((height, i) => (
        <rect
          key={i}
          x={i * 3 + 0.5}
          y={(18 - height) / 2}
          width="2"
          height={height}
          rx="1"
        />
      ))}
    </svg>
  );
}
