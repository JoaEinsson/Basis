import type { CSSProperties } from "react";
import { Link } from "react-router-dom";
import type { AlbumDto, ViewDensity } from "../../lib/types";
import { useGridWindow } from "./useGridWindow";
import { ArtworkPlaceholder } from "./ArtworkPlaceholder";

type AlbumGridProps = {
  albums: AlbumDto[];
  coverSize?: number | null;
  density?: ViewDensity;
};

export function AlbumGrid({
  albums,
  coverSize,
  density = "comfortable",
}: AlbumGridProps) {
  const grid = useGridWindow(albums.length, density + coverSize);
  const style = coverSize
    ? ({ "--mv-view-cover-size": `${coverSize}px` } as CSSProperties)
    : undefined;

  return (
    <div
      ref={grid.ref}
      className="album-grid"
      data-density={density}
      data-short-collection={albums.length <= 12 || undefined}
      style={style}
    >
      {grid.top > 0 && (
        <div
          data-grid-spacer
          aria-hidden="true"
          style={{ gridColumn: "1 / -1", height: grid.top }}
        />
      )}
      {albums.slice(grid.start, grid.end).map((album, index) => (
        <Link
          className="album-tile"
          to={`/albums/${album.albumKey}`}
          key={album.albumKey}
          style={{ "--mv-collection-item-index": index } as CSSProperties}
        >
          <ArtworkPlaceholder
            className="album-artwork"
            title={album.title}
            artworkKey={album.artworkKey}
            seed={album.albumKey}
          />
          <span className="entity-title" title={album.title}>
            {album.title}
          </span>
          <span className="entity-subtitle" title={album.albumArtist}>
            {album.albumArtist}
            {album.year === null ? "" : ` · ${album.year}`}
          </span>
        </Link>
      ))}
      {grid.bottom > 0 && (
        <div
          data-grid-spacer
          aria-hidden="true"
          style={{ gridColumn: "1 / -1", height: grid.bottom }}
        />
      )}
    </div>
  );
}
