import { PlayingWave } from "./PlayingWave";
import { focusableElements } from "../ui/Dialog";
import { message } from "../../lib/i18n";
import { tr } from "../../lib/i18n";
import { useVirtualizer, defaultRangeExtractor } from "@tanstack/react-virtual";
import {
  ArrowDown,
  ArrowUp,
  ListPlus,
  ListX,
  CircleStop,
  PanelTopOpen,
  Infinity as RepeatInfinity,
  Undo2,
  GripVertical,
  X,
} from "lucide-react";
import { useMemo, useEffect, useRef, useState } from "react";
import { displayTrackTitle } from "../library/format";
import {
  ActionMenu,
  Button,
  Dialog,
  DialogActions,
  DragHandle,
  EmptyState,
  IconButton,
  InlineStatus,
  InsertionMarker,
  ScrollRegion,
} from "../ui";
import { usePlayer } from "./PlayerContext";
import { PlaylistPicker } from "../playlists/PlaylistPicker";
import type { PlayerQueueItem } from "../../lib/bindings";

export function QueuePane() {
  const player = usePlayer();
  const [sessions, setSessions] = useState(false);
  const [slot, setSlot] = useState(1);
  const [saved, setSaved] = useState("");
  const snapshot = player.snapshot;
  const closeRef = useRef<HTMLButtonElement>(null);
  const draggingRef = useRef<string | null>(null);
  const [draggingId, setDraggingId] = useState<string | null>(null);
  const [dropIndex, setDropIndex] = useState<number | null>(null);
  const [announcement, setAnnouncement] = useState("");
  const [savingTracks, setSavingTracks] = useState<PlayerQueueItem[] | null>(
    null,
  );

  useEffect(() => {
    if (!player.queueOpen) return;
    const previous = document.activeElement as HTMLElement | null;
    const frame = window.requestAnimationFrame(() =>
      closeRef.current?.focus({ preventScroll: true }),
    );
    return () => {
      window.cancelAnimationFrame(frame);
      window.requestAnimationFrame(() => previous?.focus());
    };
  }, [player.queueOpen]);

  const scrollRef = useRef<HTMLDivElement>(null);
  const queue = player.queueOpen ? snapshot?.queue : undefined;
  const order = player.queueOpen ? snapshot?.playOrder : undefined;
  const ordered = useMemo(() => {
    if (!queue || !order) return [];
    const items = new Map(queue.map((item) => [item.queueId, item]));
    return order.flatMap((id) => items.get(id) ?? []);
  }, [queue, order]);
  const currentId = snapshot?.currentTrack?.queueId;
  const currentIndex = useMemo(
    () => ordered.findIndex((item) => item.queueId === currentId),
    [ordered, currentId],
  );
  const virtual = ordered.length > 60;
  const [focusId, setFocusId] = useState<string | null>(null);
  const list = useVirtualizer({
    enabled: virtual,
    count: ordered.length,
    getScrollElement: () => scrollRef.current,
    getItemKey: (index) => ordered[index].queueId,
    estimateSize: () => 68,
    initialRect: { width: 360, height: 600 },
    overscan: 6,
    rangeExtractor: (range) => {
      const rows = defaultRangeExtractor(range);
      for (const id of [focusId, draggingId]) {
        if (!id) continue;
        const index = ordered.findIndex((item) => item.queueId === id);
        if (index >= 0 && !rows.includes(index)) rows.push(index);
      }
      return rows.sort((a, b) => a - b);
    },
  });
  const opened = useRef(false);
  useEffect(() => {
    if (!player.queueOpen) {
      opened.current = false;
      return;
    }
    if (!opened.current && virtual && currentIndex >= 0)
      list.scrollToIndex(currentIndex, { align: "center" });
    opened.current = true;
  }, [player.queueOpen, virtual, currentIndex, list]);
  if (!player.queueOpen || !snapshot) return null;
  const rows = virtual
    ? (list.getVirtualItems().length
        ? list.getVirtualItems()
        : ordered.slice(0, 16).map((_, index) => ({ index, start: index * 68 }))
      ).map(({ index, start }) => ({ index, start }))
    : ordered.map((_, index) => ({ index, start: 0 }));
  const close = () => {
    setSessions(false);
    player.setQueueOpen(false);
  };
  const move = async (queueId: string, targetIndex: number, title: string) => {
    const moved = await player.reorderQueue(queueId, targetIndex);
    if (moved) {
      setAnnouncement(
        message("Moved {0} to queue position {1}.", title, targetIndex + 1),
      );
    }
    setDropIndex(null);
    draggingRef.current = null;
    setDraggingId(null);
  };

  return (
    <div className="queue-layer">
      <div className="queue-scrim" aria-hidden="true" onMouseDown={close} />
      <aside
        className="queue-pane"
        role="dialog"
        aria-modal="true"
        aria-labelledby="queue-title"
        onKeyDown={(event) => {
          if (sessions || savingTracks || event.defaultPrevented) return;
          if (event.key === "Tab") {
            const items = focusableElements(event.currentTarget);
            const first = items[0],
              last = items.at(-1);
            if (event.shiftKey && document.activeElement === first) {
              event.preventDefault();
              last?.focus();
            } else if (!event.shiftKey && document.activeElement === last) {
              event.preventDefault();
              first?.focus();
            }
          }
          if (event.key === "Escape") {
            event.preventDefault();
            close();
          }
        }}
      >
        <header>
          <div>
            <h2 id="queue-title">{tr("Queue")}</h2>
            <p>
              {message(
                ordered.length === 1 ? "{0} track" : "{0} tracks",
                ordered.length,
              )}
            </p>
          </div>
          <IconButton
            ref={closeRef}
            aria-label={tr("Close queue")}
            onClick={close}
          >
            <X aria-hidden="true" size={18} />
          </IconButton>
        </header>
        <div className="queue-actions">
          <IconButton
            aria-label={tr("Continue with daily mix")}
            title={tr("Continue with daily mix")}
            aria-pressed={!!snapshot.autoplay}
            onClick={() =>
              void player.queueAction({
                action: "autoplay",
                enabled: !snapshot.autoplay,
              })
            }
          >
            <RepeatInfinity size={18} />
          </IconButton>
          <IconButton
            aria-label={tr("Sessions")}
            title={tr("Sessions")}
            onClick={() => {
              setSaved("");
              setSessions(true);
            }}
          >
            <PanelTopOpen size={17} />
          </IconButton>
          <ActionMenu
            label={tr("Queue actions")}
            items={[
              {
                label: tr("Save as playlist"),
                icon: ListPlus,
                disabled: !ordered.length,
                run: () => setSavingTracks(ordered),
              },
              {
                label: tr("Clear upcoming"),
                icon: ListX,
                disabled: ordered.length <= currentIndex + 1,
                run: () =>
                  void player.clearUpcoming().then((cleared) => {
                    if (cleared)
                      setAnnouncement(tr("Upcoming tracks cleared."));
                  }),
              },
            ]}
          />
          {snapshot.canUndo && (
            <Button
              size="compact"
              onClick={() => void player.queueAction({ action: "undo" })}
            >
              <Undo2 size={15} />
              {tr("Undo removal")}
            </Button>
          )}
          {sessions && (
            <Dialog
              className="small-dialog queue-sessions"
              ariaLabel={tr("Sessions")}
              onClose={() => setSessions(false)}
            >
              <div className="section-heading">
                <h2>{tr("Sessions")}</h2>
                <IconButton
                  aria-label={tr("Close")}
                  onClick={() => setSessions(false)}
                >
                  <X size={16} />
                </IconButton>
              </div>
              <select
                aria-label={tr("Session")}
                value={slot}
                onChange={(e) => {
                  setSlot(Number(e.target.value));
                  setSaved("");
                }}
              >
                {[1, 2, 3].map((n) => (
                  <option key={n} value={n}>
                    {tr("Session")} {n}
                  </option>
                ))}
              </select>
              <span role="status">
                {tr(player.error || snapshot.error || saved)}
              </span>
              <DialogActions>
                <Button
                  disabled={!currentId}
                  onClick={() =>
                    void player
                      .queueAction({ action: "save", slot })
                      .then((ok) => setSaved(ok ? tr("Saved") : ""))
                  }
                >
                  {tr("Save / replace")}
                </Button>
                <Button
                  variant="primary"
                  onClick={() =>
                    void player
                      .queueAction({ action: "restore", slot })
                      .then((ok) => setSaved(ok ? tr("Restored") : ""))
                  }
                >
                  {tr("Restore")}
                </Button>
              </DialogActions>
            </Dialog>
          )}
          {savingTracks && (
            <PlaylistPicker
              createOnly
              tracks={savingTracks.map((item) => item.track)}
              chapters={savingTracks.map((item) => item.chapter ?? null)}
              onClose={() => setSavingTracks(null)}
            />
          )}
          {(player.error || snapshot.error) && (
            <InlineStatus tone="error">
              {tr(player.error || snapshot.error || "")}
            </InlineStatus>
          )}
        </div>
        {ordered.length === 0 ? (
          <EmptyState title={tr("Queue is empty")} />
        ) : (
          <ScrollRegion ref={scrollRef} className="queue-scroll">
            <p className="sr-only" aria-live="polite">
              {announcement}
            </p>
            <ol
              className="queue-items"
              style={
                virtual
                  ? { height: list.getTotalSize(), position: "relative" }
                  : undefined
              }
            >
              {rows.map(({ index, start }) => {
                const item = ordered[index];
                const title = displayTrackTitle(
                  item.track.title,
                  item.track.relPath,
                );
                const queueState =
                  index < currentIndex
                    ? "history"
                    : index === currentIndex
                      ? "current"
                      : "upcoming";
                const reorderable = currentIndex < 0 || index > currentIndex;
                return (
                  <li
                    key={item.queueId}
                    data-index={index}
                    aria-setsize={ordered.length}
                    aria-posinset={index + 1}
                    ref={virtual ? list.measureElement : undefined}
                    style={
                      virtual
                        ? {
                            position: "absolute",
                            top: 0,
                            width: "100%",
                            transform: "translateY(" + start + "px)",
                          }
                        : undefined
                    }
                    onFocus={() => setFocusId(item.queueId)}
                    onBlur={() => setFocusId(null)}
                    onKeyDown={(event) => {
                      if (
                        !virtual ||
                        !["ArrowUp", "ArrowDown", "Home", "End"].includes(
                          event.key,
                        )
                      )
                        return;
                      const next = Math.min(
                        ordered.length - 1,
                        Math.max(
                          currentIndex + 1,
                          event.key === "End"
                            ? ordered.length - 1
                            : event.key === "Home"
                              ? 0
                              : index + (event.key === "ArrowUp" ? -1 : 1),
                        ),
                      );
                      event.preventDefault();
                      list.scrollToIndex(next, { align: "auto" });
                      requestAnimationFrame(() =>
                        scrollRef.current
                          ?.querySelector<HTMLElement>(
                            '[data-index="' + next + '"] button:not(:disabled)',
                          )
                          ?.focus({ preventScroll: true }),
                      );
                    }}
                    data-current={item.queueId === currentId || undefined}
                    data-queue-state={queueState}
                    data-drop-target={dropIndex === index || undefined}
                    data-dragging={draggingId === item.queueId || undefined}
                    onDragOver={(event) => {
                      if (!reorderable || !draggingRef.current) return;
                      event.preventDefault();
                      event.dataTransfer.dropEffect = "move";
                      setDropIndex(index);
                    }}
                    onDrop={(event) => {
                      event.preventDefault();
                      const queueId =
                        event.dataTransfer.getData(
                          "application/x-basis-queue-id",
                        ) || draggingRef.current;
                      if (queueId && reorderable) {
                        const source = ordered.find(
                          (candidate) => candidate.queueId === queueId,
                        );
                        void move(
                          queueId,
                          index,
                          source
                            ? displayTrackTitle(
                                source.track.title,
                                source.track.relPath,
                              )
                            : "track",
                        );
                      }
                    }}
                  >
                    <InsertionMarker active={dropIndex === index} />
                    <span className="queue-position">
                      {queueState === "current" ? (
                        <span aria-hidden>
                          <PlayingWave active={snapshot.status === "playing"} />
                        </span>
                      ) : (
                        index + 1
                      )}
                    </span>
                    <span className="queue-item-copy">
                      <strong title={title}>{title}</strong>
                      <small>{item.track.artist ?? tr("Unknown artist")}</small>
                    </span>
                    <span
                      className={
                        queueState === "current" || index === currentIndex + 1
                          ? "queue-item-state"
                          : "sr-only"
                      }
                    >
                      {queueState === "current"
                        ? tr("Now playing")
                        : queueState === "history"
                          ? tr("Played")
                          : index === currentIndex + 1
                            ? tr("Up next")
                            : tr("Upcoming")}
                    </span>
                    {queueState === "current" && (
                      <IconButton
                        className="stop-after"
                        aria-pressed={snapshot.stopAfter === currentId}
                        aria-label={
                          snapshot.stopAfter === currentId
                            ? tr("Cancel stop")
                            : tr("Stop after this track")
                        }
                        title={
                          snapshot.stopAfter === currentId
                            ? tr("Cancel stop")
                            : tr("Stop after this track")
                        }
                        onClick={() =>
                          void player.queueAction({ action: "stop_after" })
                        }
                      >
                        <CircleStop size={17} />
                      </IconButton>
                    )}
                    {reorderable && (
                      <span className="queue-reorder-controls">
                        <IconButton
                          aria-label={message("Remove {0} from queue", title)}
                          onClick={() =>
                            void player.queueAction({
                              action: "remove",
                              id: item.queueId,
                            })
                          }
                        >
                          <X aria-hidden="true" size={15} />
                        </IconButton>
                        <DragHandle
                          draggable
                          aria-label={message("Drag {0} to reorder", title)}
                          onDragStart={(event) => {
                            draggingRef.current = item.queueId;
                            setDraggingId(item.queueId);
                            event.dataTransfer.effectAllowed = "move";
                            event.dataTransfer.setData(
                              "application/x-basis-queue-id",
                              item.queueId,
                            );
                            event.dataTransfer.setData("text/plain", title);
                          }}
                          onDragEnd={() => {
                            draggingRef.current = null;
                            setDraggingId(null);
                            setDropIndex(null);
                          }}
                        >
                          <GripVertical aria-hidden="true" size={15} />
                        </DragHandle>
                        <IconButton
                          aria-label={message("Move {0} up", title)}
                          disabled={index <= Math.max(currentIndex + 1, 0)}
                          onClick={() =>
                            void move(item.queueId, index - 1, title)
                          }
                        >
                          <ArrowUp aria-hidden="true" size={15} />
                        </IconButton>
                        <IconButton
                          aria-label={message("Move {0} down", title)}
                          disabled={index + 1 >= ordered.length}
                          onClick={() =>
                            void move(item.queueId, index + 1, title)
                          }
                        >
                          <ArrowDown aria-hidden="true" size={15} />
                        </IconButton>
                      </span>
                    )}
                  </li>
                );
              })}
            </ol>
          </ScrollRegion>
        )}
      </aside>
    </div>
  );
}
