import { useEffect, useState, useRef } from "react";
import { requestThumbnail } from "./thumbnailQueue";
import { ArtworkFrame } from "../ui";

type ArtworkPlaceholderProps = {
  title: string;
  artworkKey?: string | null;
  seed?: string;
  className?: string;
  priority?: boolean;
  dimension?: 64 | 128 | 256 | 512;
};

export function ArtworkPlaceholder({
  title,
  artworkKey,
  seed,
  className = "",
  priority = false,
  dimension = 256,
}: ArtworkPlaceholderProps) {
  const frame = useRef<HTMLDivElement>(null);
  const [source, setSource] = useState<string | null>(null);
  const [loaded, setLoaded] = useState(false);
  const letters = title
    .split(/\s+/)
    .filter(Boolean)
    .slice(0, 2)
    .map((part) => part[0]?.toUpperCase())
    .join("");

  useEffect(() => {
    setLoaded(false);
    setSource(null);
    if (!artworkKey) return;
    const load = () =>
      requestThumbnail(artworkKey, dimension, priority, setSource);
    if (!frame.current || typeof IntersectionObserver === "undefined")
      return load();
    let cancel: (() => void) | undefined;
    let active = true;
    let visible = false;
    const observer = new IntersectionObserver(
      (entries) => {
        // A fast scroll can queue multiple crossings or outlive this tile.
        const entry = entries[entries.length - 1];
        if (!active || !entry || entry.isIntersecting === visible) return;
        visible = entry.isIntersecting;
        if (visible) {
          cancel = load();
        } else {
          cancel?.();
          cancel = undefined;
          setSource(null);
          setLoaded(false);
        }
      },
      { rootMargin: priority ? "0px" : "360px 0px" },
    );
    observer.observe(frame.current);
    return () => {
      active = false;
      observer.disconnect();
      cancel?.();
    };
  }, [artworkKey, dimension, priority]);

  return (
    <ArtworkFrame
      ref={frame}
      className={`artwork-placeholder ${className}`.trim()}
      data-artwork-key={artworkKey ?? undefined}
      data-loading={Boolean(source && !loaded) || undefined}
      hasArtwork={Boolean(source && loaded)}
      style={
        {
          "--mv-artwork-seed-angle": `${seedAngle(seed ?? artworkKey ?? title)}deg`,
        } as React.CSSProperties
      }
      aria-hidden="true"
    >
      <span>{letters || "B"}</span>
      {source && (
        <img
          decoding="async"
          alt=""
          src={source}
          data-loaded={loaded || undefined}
          onLoad={() => setLoaded(true)}
          onError={() => {
            setLoaded(false);
            setSource(null);
          }}
        />
      )}
    </ArtworkFrame>
  );
}

function seedAngle(seed: string) {
  let hash = 2_166_136_261;
  for (const character of seed) {
    hash ^= character.codePointAt(0) ?? 0;
    hash = Math.imul(hash, 16_777_619);
  }
  return Math.abs(hash) % 360;
}
