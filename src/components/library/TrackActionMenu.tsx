import { tr } from "../../lib/i18n";
import { revealTrack } from "../../lib/tauri";
import { openCredits, openEditor } from "../../lib/metadata";
import type { TrackDto } from "../../lib/types";
import { MenuItem, MenuSurface } from "../ui";

export type TrackActionMenuPosition = {
  x: number;
  y: number;
};

type TrackActionMenuProps = {
  track: TrackDto;
  position: TrackActionMenuPosition;
  onClose: () => void;
  onPlayTrack?: (track: TrackDto) => void;
  onPlayNext?: (track: TrackDto) => void;
  onAddToQueue?: (track: TrackDto) => void;
  onAddToPlaylist?: (track: TrackDto) => void;
  onFavorite?: (track: TrackDto, value: boolean) => void;
  onSelectOnly?: (track: TrackDto) => void;
  onClearSelection?: () => void;
};

export function TrackActionMenu({
  track,
  position,
  onClose,
  onPlayTrack,
  onPlayNext,
  onAddToQueue,
  onAddToPlaylist,
  onFavorite,
  onSelectOnly,
  onClearSelection,
}: TrackActionMenuProps) {
  function action(callback: () => void) {
    callback();
    onClose();
  }

  return (
    <MenuSurface
      className="track-context-menu"
      ariaLabel={tr("Track selection actions")}
      position={position}
      onClose={onClose}
    >
      {onPlayTrack && (
        <MenuItem onClick={() => action(() => onPlayTrack(track))}>
          {tr("Play now")}
        </MenuItem>
      )}
      {onPlayNext && (
        <MenuItem onClick={() => action(() => onPlayNext(track))}>
          {tr("Play next")}
        </MenuItem>
      )}
      {onAddToQueue && (
        <MenuItem onClick={() => action(() => onAddToQueue(track))}>
          {tr("Add to queue")}
        </MenuItem>
      )}
      {onAddToPlaylist && (
        <MenuItem onClick={() => action(() => onAddToPlaylist(track))}>
          {tr("Add to playlist")}
        </MenuItem>
      )}
      {onFavorite && (
        <MenuItem
          onClick={() => action(() => onFavorite(track, !track.favorite))}
        >
          {track.favorite
            ? tr("Remove from Favorites")
            : tr("Add to Favorites")}
        </MenuItem>
      )}
      {onSelectOnly && (
        <MenuItem onClick={() => action(() => onSelectOnly(track))}>
          {tr("Select only this track")}
        </MenuItem>
      )}
      {onClearSelection && (
        <MenuItem onClick={() => action(onClearSelection)}>
          {tr("Clear selection")}
        </MenuItem>
      )}
      <MenuItem onClick={() => action(() => openCredits(track.id))}>
        {tr("Credits")}
      </MenuItem>
      <MenuItem onClick={() => action(() => openEditor([track.id]))}>
        {tr("Edit details")}
      </MenuItem>
      <MenuItem
        onClick={() =>
          action(
            () =>
              void revealTrack(track.id).catch((e) => window.alert(String(e))),
          )
        }
      >
        {tr("Show in folder")}
      </MenuItem>
    </MenuSurface>
  );
}
