import { message, tr } from "../../lib/i18n";
import { useCustomFields } from "../shell/LibraryContext";
import { customLabel, columnText } from "../../lib/customFields";
import { useVirtualizer } from "@tanstack/react-virtual";
import { PlayingWave } from "../player/PlayingWave";
import { MoreHorizontal } from "lucide-react";
import { useMemo, useRef, useState } from "react";
import type { QueryField, TrackDto, ViewDensity } from "../../lib/types";
import { useTheme } from "../../theme/ThemeProvider";
import { resolvedTrackRowHeight } from "../../theme/cssVariables";
import { displayTrackTitle, formatDuration } from "./format";
import { ArtworkPlaceholder } from "./ArtworkPlaceholder";
import { TrackActionMenu } from "./TrackActionMenu";

type TrackListProps = {
  tracks: TrackDto[];
  showDiscs?: boolean;
  albumArtist?: string;
  selectedIds?: string[];
  onSelectionChange?: (ids: string[]) => void;
  density?: ViewDensity;
  layout?: "list" | "table";
  visibleFields?: QueryField[];
  onPlayTrack?: (track: TrackDto) => void;
  onPlayNext?: (track: TrackDto) => void;
  onAddToQueue?: (track: TrackDto) => void;
  onAddToPlaylist?: (track: TrackDto) => void;
  onFavorite?: (track: TrackDto, value: boolean) => void;
  playing?: boolean;
  playingTrackId?: string | null;
};

export function TrackList({
  tracks,
  showDiscs = false,
  albumArtist,
  selectedIds = [],
  onSelectionChange,
  density = "comfortable",
  layout = "table",
  visibleFields = ["title", "artist", "album", "duration"],
  onPlayTrack,
  onPlayNext,
  onAddToQueue,
  onAddToPlaylist,
  onFavorite,
  playingTrackId,
  playing = false,
}: TrackListProps) {
  const { tokens } = useTheme();
  const defs = useCustomFields();
  const custom = visibleFields.filter((f) => f.startsWith("custom:"));
  const scrollRef = useRef<HTMLDivElement>(null);
  const selectionAnchorRef = useRef<number | null>(null);
  const prevSelectedCountRef = useRef(selectedIds.length);
  if (prevSelectedCountRef.current > 0 && selectedIds.length === 0) {
    selectionAnchorRef.current = null;
  }
  prevSelectedCountRef.current = selectedIds.length;
  const [contextMenu, setContextMenu] = useState<{
    trackId: string;
    x: number;
    y: number;
  } | null>(null);
  const rowHeight = resolvedTrackRowHeight(tokens, density);
  // Keep headers and tracks in one virtual viewport. Selection indexes always refer to tracks.
  const discRows = useMemo(() => {
    if (
      !showDiscs ||
      !tracks.some((t) => (t.discNo || 1) !== (tracks[0].discNo || 1))
    )
      return null;
    const rows: number[] = [];
    let previous = 0;
    tracks.forEach((t, i) => {
      const disc = t.discNo || 1;
      if (previous !== disc) rows.push(-disc);
      rows.push(i);
      previous = disc;
    });
    return rows;
  }, [showDiscs, tracks]);
  const virtualizer = useVirtualizer({
    count: discRows?.length ?? tracks.length,
    getScrollElement: () => scrollRef.current,
    estimateSize: () => rowHeight,
    overscan: 8,
  });
  const selected = new Set(selectedIds);
  function navigateTrack(
    event: React.KeyboardEvent<HTMLButtonElement>,
    index: number,
    virtualIndex: number,
  ) {
    if (event.altKey || event.metaKey || event.ctrlKey) return;
    let next = index;
    switch (event.key) {
      case "ArrowUp":
        next--;
        break;
      case "ArrowDown":
        next++;
        break;
      case "Home":
        next = 0;
        break;
      case "End":
        next = tracks.length - 1;
        break;
      default:
        return;
    }
    event.preventDefault();
    if (next < 0 || next >= tracks.length || next === index) return;
    const step = next > index ? 1 : -1;
    let target = next;
    if (discRows) {
      if (event.key === "Home") target = 1;
      else if (event.key === "End") target = discRows.length - 1;
      else {
        target = virtualIndex + step;
        if (discRows[target] < 0) target += step;
      }
    }
    if (event.shiftKey && onSelectionChange) {
      selectionAnchorRef.current ??= index;
      toggleSelection(next, tracks[next].id, false, true);
    }
    const source = event.currentTarget;
    virtualizer.scrollToIndex(target, { align: "auto" });
    requestAnimationFrame(() => {
      if (
        document.activeElement !== source &&
        document.activeElement !== document.body
      )
        return;
      const button = scrollRef.current?.querySelector<HTMLButtonElement>(
        `[data-track-index="${next}"]`,
      );
      if (button?.dataset.trackId === tracks[next].id)
        button.focus({ preventScroll: true });
    });
  }

  function toggleSelection(
    index: number,
    id: string,
    additive: boolean,
    range: boolean,
  ) {
    if (!onSelectionChange) {
      return;
    }
    if (range) {
      const anchor = selectionAnchorRef.current ?? index;
      if (selectionAnchorRef.current === null) {
        selectionAnchorRef.current = index;
      }
      const first = Math.min(anchor, index);
      const last = Math.max(anchor, index);
      const next = additive ? new Set(selected) : new Set<string>();
      for (let cursor = first; cursor <= last; cursor += 1) {
        next.add(tracks[cursor].id);
      }
      onSelectionChange([...next]);
      return;
    }
    selectionAnchorRef.current = index;
    if (!additive) {
      onSelectionChange(selected.has(id) && selected.size === 1 ? [] : [id]);
      return;
    }
    const next = new Set(selected);
    if (next.has(id)) {
      next.delete(id);
    } else {
      next.add(id);
    }
    onSelectionChange([...next]);
  }

  return (
    <div
      className="track-list-viewport"
      ref={scrollRef}
      role="listbox"
      aria-multiselectable={Boolean(onSelectionChange)}
      aria-label={tr("Tracks")}
    >
      <div
        className="track-list-virtual"
        style={{ height: virtualizer.getTotalSize() }}
      >
        {virtualizer.getVirtualItems().map((virtualRow) => {
          const index = discRows?.[virtualRow.index] ?? virtualRow.index;
          if (index < 0)
            return (
              <h3
                role="presentation"
                className="disc-heading"
                key={"disc" + index}
                style={{
                  height: virtualRow.size,
                  transform: "translateY(" + virtualRow.start + "px)",
                }}
              >
                {tr("Disc")} {-index}
              </h3>
            );
          const track = tracks[index];
          const isSelected = selected.has(track.id);
          const isPlaying = playingTrackId === track.id;
          const subtitle = [
            visibleFields.includes("artist") &&
              track.artist !== albumArtist &&
              (track.artist ?? tr("Unknown artist")),
            visibleFields.includes("year") && track.year,
            visibleFields.includes("genre") && track.genres.join(", "),
            visibleFields.includes("codec") && track.codec?.toUpperCase(),
            visibleFields.includes("lastPlayed") &&
              track.lastPlayed != null &&
              new Date(track.lastPlayed).toLocaleString(),
            visibleFields.includes("lastRecent") &&
              track.lastRecent != null &&
              new Date(track.lastRecent).toLocaleString(),
            visibleFields.includes("playCount") &&
              message(
                track.playCount === 1 ? "{0} play" : "{0} plays",
                track.playCount,
              ),
          ]
            .filter(Boolean)
            .join(" · ");
          return (
            <div
              className="track-row"
              data-selected={isSelected || undefined}
              data-playing={isPlaying || undefined}
              key={track.id}
              role="option"
              aria-selected={isSelected}
              aria-current={isPlaying ? "true" : undefined}
              onContextMenu={(event) => {
                if (
                  !onSelectionChange &&
                  !onPlayTrack &&
                  !onPlayNext &&
                  !onAddToQueue &&
                  !onAddToPlaylist &&
                  !onFavorite
                ) {
                  return;
                }
                event.preventDefault();
                setContextMenu({
                  trackId: track.id,
                  x: event.clientX,
                  y: event.clientY,
                });
              }}
              style={{
                height: virtualRow.size,
                transform: `translateY(${virtualRow.start}px)`,
              }}
            >
              <button
                className="track-row-main"
                data-track-index={index}
                data-track-id={track.id}
                onKeyDown={(event) =>
                  navigateTrack(event, index, virtualRow.index)
                }
                style={
                  custom.length
                    ? {
                        gridTemplateColumns: `2rem minmax(0,2fr) ${visibleFields.includes("album") ? "minmax(0,1fr)" : ""} repeat(${custom.length}, minmax(0,1fr)) ${visibleFields.includes("duration") ? "3.5rem" : ""}`,
                      }
                    : undefined
                }
                type="button"
                data-layout={layout}
                data-album={albumArtist !== undefined || undefined}
                draggable={Boolean(onAddToPlaylist)}
                onDragStart={(event) => {
                  if (!onAddToPlaylist) return;
                  event.dataTransfer.effectAllowed = "copy";
                  event.dataTransfer.setData(
                    "application/x-basis-track",
                    JSON.stringify({ ...track, customFields: undefined }),
                  );
                  event.dataTransfer.setData("text/plain", track.relPath);
                }}
                onClick={(event) => {
                  if (
                    onSelectionChange &&
                    (event.ctrlKey || event.metaKey || event.shiftKey)
                  ) {
                    toggleSelection(
                      index,
                      track.id,
                      event.ctrlKey || event.metaKey,
                      event.shiftKey,
                    );
                  } else {
                    onPlayTrack?.(track);
                  }
                }}
              >
                <span className="track-index">
                  {isPlaying ? (
                    <PlayingWave active={playing} />
                  ) : albumArtist === undefined &&
                    density !== "compact" &&
                    track.artworkKey ? (
                    <ArtworkPlaceholder
                      key={track.artworkKey}
                      title={track.album ?? track.title ?? ""}
                      artworkKey={track.artworkKey}
                      dimension={64}
                    />
                  ) : albumArtist !== undefined && track.trackNo ? (
                    track.trackNo
                  ) : (
                    index + 1
                  )}
                </span>
                <span className="track-primary">
                  <span
                    className="entity-title"
                    title={displayTrackTitle(track.title, track.relPath)}
                  >
                    {displayTrackTitle(track.title, track.relPath)}
                  </span>
                  {subtitle && (
                    <span className="entity-subtitle" title={subtitle}>
                      {subtitle}
                    </span>
                  )}
                </span>
                {albumArtist === undefined &&
                  visibleFields.includes("album") && (
                    <span
                      className="track-album"
                      title={track.album ?? undefined}
                    >
                      {track.album ?? tr("Unknown album")}
                    </span>
                  )}
                {custom.map((field) => {
                  const name = customLabel(field, defs),
                    value = columnText(track, field);
                  return (
                    <span
                      className="track-custom"
                      key={field}
                      title={name + " · " + value}
                    >
                      <small>{name}</small>
                      <span>{value}</span>
                    </span>
                  );
                })}
                {visibleFields.includes("duration") && (
                  <span className="track-duration">
                    {formatDuration(track.durationMs)}
                  </span>
                )}
              </button>
              {(onPlayTrack ||
                onPlayNext ||
                onAddToQueue ||
                onAddToPlaylist ||
                onFavorite) && (
                <button
                  className="track-row-actions"
                  type="button"
                  aria-label={message(
                    "Actions for {0}",
                    displayTrackTitle(track.title, track.relPath),
                  )}
                  onClick={(event) => {
                    const bounds = event.currentTarget.getBoundingClientRect();
                    setContextMenu({
                      trackId: track.id,
                      x: Math.max(bounds.left, bounds.right - 192),
                      y: bounds.bottom,
                    });
                  }}
                >
                  <MoreHorizontal aria-hidden="true" size={17} />
                </button>
              )}
            </div>
          );
        })}
      </div>
      {contextMenu && (
        <ResolvedTrackActionMenu
          tracks={tracks}
          contextMenu={contextMenu}
          onClose={() => setContextMenu(null)}
          onPlayTrack={onPlayTrack}
          onPlayNext={onPlayNext}
          onAddToQueue={onAddToQueue}
          onAddToPlaylist={onAddToPlaylist}
          onFavorite={onFavorite}
          selectedIds={selectedIds}
          onSelectionChange={onSelectionChange}
          onAnchorChange={(anchor) => {
            selectionAnchorRef.current = anchor;
          }}
        />
      )}
    </div>
  );
}

function ResolvedTrackActionMenu({
  tracks,
  contextMenu,
  onClose,
  onPlayTrack,
  onPlayNext,
  onAddToQueue,
  onAddToPlaylist,
  onFavorite,
  selectedIds,
  onSelectionChange,
  onAnchorChange,
}: Pick<
  TrackListProps,
  | "tracks"
  | "onPlayTrack"
  | "onPlayNext"
  | "onAddToQueue"
  | "onAddToPlaylist"
  | "onFavorite"
  | "selectedIds"
  | "onSelectionChange"
> & {
  contextMenu: { trackId: string; x: number; y: number };
  onClose: () => void;
  onAnchorChange: (anchor: number | null) => void;
}) {
  const trackIndex = tracks.findIndex(
    (candidate) => candidate.id === contextMenu.trackId,
  );
  if (trackIndex < 0) return null;
  const track = tracks[trackIndex];
  return (
    <TrackActionMenu
      track={track}
      position={contextMenu}
      onClose={onClose}
      onPlayTrack={onPlayTrack}
      onPlayNext={onPlayNext}
      onAddToQueue={onAddToQueue}
      onAddToPlaylist={onAddToPlaylist}
      onFavorite={onFavorite}
      onSelectOnly={
        onSelectionChange
          ? (selectedTrack) => {
              onAnchorChange(trackIndex);
              onSelectionChange([selectedTrack.id]);
            }
          : undefined
      }
      onClearSelection={
        onSelectionChange && selectedIds && selectedIds.length > 0
          ? () => {
              onAnchorChange(null);
              onSelectionChange([]);
            }
          : undefined
      }
    />
  );
}
