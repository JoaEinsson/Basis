import {
  Heart,
  HeartOff,
  ListMusic,
  ListPlus,
  Pencil,
  Play,
  X,
} from "lucide-react";
import { useNavigate } from "react-router-dom";
import { tr, message } from "../../lib/i18n";
import { openEditor } from "../../lib/metadata";
import type { TrackDto } from "../../lib/types";
import { usePlayer } from "../player/PlayerContext";
import { ActionMenu, Button, IconButton } from "../ui";

export function SelectionActions({
  tracks,
  clear,
  addToPlaylist,
  favorite,
}: {
  tracks: TrackDto[];
  clear: () => void;
  addToPlaylist: (tracks: TrackDto[]) => void;
  favorite: (tracks: TrackDto[], value: boolean) => void;
}) {
  const player = usePlayer(),
    navigate = useNavigate();
  if (!tracks.length) return null;
  const ids = tracks.map((t) => t.id),
    all = tracks.every((t) => t.favorite);
  return (
    <div
      className="selection-actions"
      role="group"
      aria-label={tr("Selection actions")}
    >
      <span>
        {message(
          tracks.length === 1 ? "{0} track selected" : "{0} selected",
          tracks.length,
        )}
      </span>
      <Button
        size="compact"
        variant="primary"
        onClick={async () => {
          if (await player.playCollection(ids, ids[0]))
            navigate("/now-playing");
        }}
      >
        <Play aria-hidden size={15} />
        {tr("Play selected")}
      </Button>
      <Button size="compact" onClick={() => openEditor(ids)}>
        <Pencil aria-hidden size={15} />
        {tr("Edit details")}
      </Button>
      <ActionMenu
        label={tr("More selection actions")}
        items={[
          {
            label: tr("Add to queue"),
            icon: ListMusic,
            run: () => void player.playCollection(ids, ids[0], "append"),
          },
          {
            label: tr("Add to playlist"),
            icon: ListPlus,
            run: () => addToPlaylist(tracks),
          },
          {
            label: all ? tr("Remove from Favorites") : tr("Add to Favorites"),
            icon: all ? HeartOff : Heart,
            run: () => favorite(tracks, !all),
          },
        ]}
      />
      <IconButton title={tr("Clear")} aria-label={tr("Clear")} onClick={clear}>
        <X size={16} />
      </IconButton>
    </div>
  );
}
