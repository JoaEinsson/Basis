import { message } from "../../lib/i18n";
import type { CSSProperties } from "react";
import { Link } from "react-router-dom";
import type { ArtistDto, ViewDensity } from "../../lib/types";

export function ArtistGrid({
  artists,
  density = "comfortable",
}: {
  artists: ArtistDto[];
  density?: ViewDensity;
}) {
  return (
    <div
      className="artist-grid"
      data-density={density}
      data-short-collection={artists.length <= 12 || undefined}
    >
      {artists.map((artist, index) => (
        <Link
          className="artist-entity"
          to={`/artists/${artist.artistKey}`}
          key={artist.artistKey}
          style={{ "--mv-collection-item-index": index } as CSSProperties}
        >
          <span className="artist-monogram" aria-hidden="true">
            {artist.name
              .split(/\s+/)
              .slice(0, 2)
              .map((word) => word[0])
              .join("")
              .toUpperCase()}
          </span>
          <span>
            <span className="entity-title">{artist.name}</span>
            <span className="entity-subtitle">
              {message(
                artist.albumCount === 1 ? "{0} album" : "{0} albums",
                artist.albumCount,
              )}{" "}
              ·{" "}
              {message(
                artist.trackCount === 1 ? "{0} track" : "{0} tracks",
                artist.trackCount,
              )}
            </span>
          </span>
        </Link>
      ))}
    </div>
  );
}
