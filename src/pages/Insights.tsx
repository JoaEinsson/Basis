import { useEffect, useState } from "react";
import {
  Link,
  useLocation,
  useNavigate,
  useSearchParams,
} from "react-router-dom";
import { ArtworkPlaceholder } from "../components/library/ArtworkPlaceholder";
import {
  displayTrackTitle,
  formatDuration,
} from "../components/library/format";
import { useLibraryContext } from "../components/shell/LibraryContext";
import { usePlayer } from "../components/player/PlayerContext";
import { Button, LocalErrorState, Skeleton } from "../components/ui";
import { getLibraryReport } from "../lib/tauri";
import type {
  LibraryReport,
  Ranking,
  ReportKind,
  ReportRow,
} from "../lib/types";

type InsightTab = Exclude<ReportKind, "history">;
const tabs: Record<InsightTab, string> = {
  rankings: "Rankings",
  collections: "Compilations & multi-disc",
  duplicates: "Possible duplicates",
  metadata: "Metadata",
};
const empty: Record<ReportKind, string> = {
  rankings: "No rankings in this period.",
  history: "No plays in this period.",
  collections: "No compilations or multi-disc albums.",
  duplicates: "No possible duplicates.",
  metadata: "No missing fields or numbering conflicts.",
};
const periods = [7, 30, 90, 0];

function Rankings({
  items,
  kind,
}: {
  items: Ranking[];
  kind: "artists" | "albums";
}) {
  if (!items.length) return null;
  return (
    <section>
      <h2>Top {kind}</h2>
      {items.map((item, index) => (
        <Link
          key={item.key}
          className="insight-rank"
          to={"/" + kind + "/" + item.key}
        >
          <span>{index + 1}</span>
          <span className="entity-title">
            {item.name}
            {item.credit && " · " + item.credit}
          </span>
          <strong>{item.plays}</strong>
        </Link>
      ))}
    </section>
  );
}

export function missingFields({ track: t, conflict }: ReportRow) {
  const missing = [
    !t.title?.trim() && "title",
    !t.artist?.trim() && "artist",
    !t.album?.trim() && "album",
    (t.year ?? 0) <= 0 && "year",
    !t.trackNo && "track number",
    !t.artworkKey && "cover",
  ].filter(Boolean);
  return [
    missing.length > 0 && "Missing " + missing.join(", "),
    conflict && "Conflicting track number",
  ]
    .filter(Boolean)
    .join(" · ");
}

export function Insights() {
  const { library } = useLibraryContext();
  const player = usePlayer();
  const navigate = useNavigate();
  const [params, setParams] = useSearchParams();
  const location = useLocation();
  const tab = params.get("tab") as InsightTab;
  const kind =
    location.pathname === "/history"
      ? "history"
      : Object.hasOwn(tabs, tab)
        ? tab
        : "rankings";
  const timed = kind === "history" || kind === "rankings";
  const title = kind === "history" ? "Listening history" : "Insights";
  const days = periods.find((d) => String(d) === params.get("days")) ?? 30;
  const history = location.state as {
    cursors: LibraryReport["cursor"][];
    until: number;
  } | null;
  const cursors = kind === "history" ? (history?.cursors ?? []) : [];
  const page =
    kind === "history"
      ? cursors.length
      : kind === "rankings"
        ? 0
        : Math.min(
            100000,
            Math.max(0, Math.trunc(Number(params.get("page")) || 0)),
          );
  const cursor = cursors.at(-1) ?? null;
  const [refreshTime, setRefreshTime] = useState(Date.now);
  const until =
    kind === "history" && page > 0 && history
      ? history.until
      : Math.max(history?.until ?? 0, refreshTime);
  const [retry, setRetry] = useState(0);
  const [result, setResult] = useState<{
    key: string;
    data: LibraryReport;
  } | null>(null);
  const [error, setError] = useState(false);
  const libraryKey = library?.rootInstanceHash;
  const key = JSON.stringify([libraryKey, kind, days, page]);
  const report = result?.key === key ? result.data : null;
  useEffect(() => {
    const refresh = (event: Event) => {
      const kinds = (event as CustomEvent<{ kinds?: string[] }>).detail?.kinds;
      if (kinds && !kinds.includes("audio") && !timed) return;
      if (kind === "history" && page > 0) return;
      setRefreshTime(Date.now());
    };
    window.addEventListener("basis:library-projection-changed", refresh);
    return () =>
      window.removeEventListener("basis:library-projection-changed", refresh);
  }, [kind, page, timed]);
  useEffect(() => {
    if (!libraryKey) return;
    let current = true;
    setError(false);
    void getLibraryReport(
      kind,
      days ? until - days * 86400000 : null,
      until,
      page,
      cursor,
    )
      .then((data) => {
        if (current) setResult({ key, data });
      })
      .catch(() => {
        if (current) setError(true);
      });
    return () => {
      current = false;
    };
  }, [libraryKey, kind, page, until, days, key, cursor, retry]);
  function change(next: ReportKind, range = days, offset = 0) {
    document.querySelector(".main-canvas")?.scrollTo?.(0, 0);
    const nextCursors =
      next === "history" && offset > page && report?.cursor
        ? [...cursors, report.cursor]
        : cursors.slice(0, offset);
    setParams(
      {
        ...(next === "history" ? {} : { tab: next }),
        days: String(range),
        page: String(offset),
      },
      {
        replace: true,
        state: {
          cursors: nextCursors,
          until: offset === 0 ? Date.now() : until,
        },
      },
    );
  }
  if (!library)
    return (
      <section className="page">
        <Link to="/home">Open library</Link>
      </section>
    );
  return (
    <article className="page insights">
      <header className="page-heading">
        <h1>
          {title}
          {kind === "history" && report && report.total > 0 && (
            <small> · {report.total}</small>
          )}
        </h1>
        {timed && (
          <select
            aria-label="Period"
            value={days}
            onChange={(e) => change(kind, Number(e.target.value))}
          >
            {periods.map((d) => (
              <option key={d} value={d}>
                {d ? "Last " + d + " days" : "All time"}
              </option>
            ))}
          </select>
        )}
      </header>
      {kind !== "history" && (
        <nav aria-label="Insights">
          {(Object.keys(tabs) as InsightTab[]).map((t) => (
            <button key={t} aria-pressed={kind === t} onClick={() => change(t)}>
              {tabs[t]}
            </button>
          ))}
        </nav>
      )}
      {error ? (
        <LocalErrorState
          title={
            kind === "history"
              ? "Could not load listening history"
              : "Could not load insights"
          }
          onRetry={() => setRetry((r) => r + 1)}
        >
          {null}
        </LocalErrorState>
      ) : !report ? (
        <Skeleton
          label={
            kind === "history"
              ? "Loading listening history"
              : "Loading insights"
          }
        />
      ) : kind === "rankings" ? (
        report.artists.length + report.albums.length > 0 ? (
          <div className="insight-ranks">
            <Rankings items={report.artists} kind="artists" />
            <Rankings items={report.albums} kind="albums" />
          </div>
        ) : (
          <p>{empty.rankings}</p>
        )
      ) : (
        <>
          {(kind !== "history" || page > 0 || report.hasMore) && (
            <div className="page-heading">
              {kind !== "history" && (
                <h2>
                  {tabs[kind]}{" "}
                  {report.total > 0 && <small> · {report.total}</small>}
                </h2>
              )}
              {(page > 0 || report.hasMore) && (
                <div className="page-actions">
                  <Button
                    disabled={!page}
                    onClick={() => change(kind, days, page - 1)}
                  >
                    Previous
                  </Button>
                  <Button
                    disabled={!report.hasMore}
                    onClick={() => change(kind, days, page + 1)}
                  >
                    Next
                  </Button>
                </div>
              )}
            </div>
          )}
          {!report.rows.length && (
            <p>{page ? "No more results." : empty[kind]}</p>
          )}
          {report.rows.map((row, index) => {
            const t = row.track;
            const album = kind === "collections";
            const title = album
              ? t.album
              : displayTrackTitle(t.title, t.relPath);
            const content = (
              <>
                <ArtworkPlaceholder
                  title={title ?? ""}
                  artworkKey={t.artworkKey}
                  dimension={64}
                />
                <span>
                  <strong>{title}</strong>
                  <small>
                    {album
                      ? (t.albumArtist ?? t.artist)
                      : kind === "history"
                        ? [t.artist, t.album].filter(Boolean).join(" · ")
                        : t.relPath}
                  </small>
                </span>
                <span>
                  {kind === "metadata"
                    ? missingFields(row)
                    : album
                      ? t.year
                      : row.playedAt !== null
                        ? new Date(row.playedAt).toLocaleString()
                        : [
                            t.codec?.toUpperCase(),
                            t.bitrate && t.bitrate + " kbps",
                            formatDuration(t.durationMs),
                          ]
                            .filter(Boolean)
                            .join(" · ")}
                </span>
              </>
            );
            return album ? (
              <Link
                className="insight-row"
                key={row.albumKey}
                to={"/albums/" + row.albumKey}
              >
                {content}
              </Link>
            ) : kind !== "history" ? (
              <div className="insight-row" key={t.id}>
                {content}
              </div>
            ) : (
              <button
                key={t.id + "-" + index}
                className="insight-row"
                onClick={() =>
                  void player
                    .playCollection([t.id], t.id, "replace")
                    .then((ok) => {
                      if (ok) navigate("/now-playing");
                    })
                }
              >
                {content}
              </button>
            );
          })}
          {kind === "history" && player.error && (
            <p role="alert">{player.error}</p>
          )}
        </>
      )}
    </article>
  );
}
