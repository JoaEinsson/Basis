import { FolderOpen, Pencil, Play } from "lucide-react";
import { tr, locale, message } from "../lib/i18n";
import { openEditor } from "../lib/metadata";
import { revealTrack } from "../lib/tauri";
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
import { PlayingWave } from "../components/player/PlayingWave";
import { usePlayer } from "../components/player/PlayerContext";
import {
  ActionMenu,
  IconButton,
  Button,
  LocalErrorState,
  Skeleton,
} from "../components/ui";
import { getLibraryReport } from "../lib/tauri";
import type {
  LibraryReport,
  Ranking,
  ReportKind,
  ReportRow,
} from "../lib/types";

type InsightTab = Exclude<ReportKind, "history" | "collections">;
const tabs: Record<InsightTab, string> = {
  rankings: tr("Rankings"),
  duplicates: tr("Possible duplicates"),
  metadata: tr("Metadata"),
};
const empty: Record<InsightTab | "history", string> = {
  rankings: tr("No rankings in this period."),
  history: tr("No plays in this period."),
  duplicates: tr("No possible duplicates."),
  metadata: tr("No missing fields or numbering conflicts."),
};
const periods = [7, 30, 90, 365, 0];

export function calendarRange(value: string | null, now: Date) {
  const match = /^(\d{4})(?:-(0[1-9]|1[0-2]))?$/.exec(value ?? "");
  if (!match) return null;
  const year = Number(match[1]);
  const month = match[2] ? Number(match[2]) - 1 : null;
  if (year < 1970 || year > now.getFullYear()) return null;
  const from = new Date(year, month ?? 0, 1).getTime();
  const until = new Date(year, month === null ? 12 : month + 1, 1).getTime();
  return { year, month, from, until };
}
function periodKey(year: number, month: number | null) {
  return (
    String(year) +
    (month === null ? "" : "-" + String(month + 1).padStart(2, "0"))
  );
}
const monthName = new Intl.DateTimeFormat(locale, { month: "long" });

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
      <h2>
        {tr("Top")} {tr(kind)}
      </h2>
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
    missing.length > 0 &&
      tr("Missing ") + missing.map((m) => tr(String(m))).join(", "),
    conflict && tr("Conflicting track number"),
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
  const title = kind === "history" ? tr("Listening history") : tr("Insights");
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
  const today = new Date();
  const period =
    kind === "rankings" ? calendarRange(params.get("period"), today) : null;
  const from = period?.from ?? (days ? until - days * 86400000 : null);
  const end = period?.until ?? until;
  const key = JSON.stringify([
    libraryKey,
    kind,
    days,
    page,
    period?.from,
    period?.until,
  ]);
  const changeCalendar = (year: number, month: number | null) =>
    setParams(
      { tab: "rankings", period: periodKey(year, month) },
      { replace: true },
    );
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
    void getLibraryReport(kind, from, end, page, cursor)
      .then((data) => {
        if (current) setResult({ key, data });
      })
      .catch(() => {
        if (current) setError(true);
      });
    return () => {
      current = false;
    };
  }, [libraryKey, kind, page, from, end, key, cursor, retry, refreshTime]);
  function change(next: InsightTab | "history", range = days, offset = 0) {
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
        <Link to="/home">{tr("Open library")}</Link>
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
      </header>
      <div className="report-toolbar">
        {kind !== "history" && (
          <nav aria-label={tr("Insights")}>
            {(Object.keys(tabs) as InsightTab[]).map((t) => (
              <button
                key={t}
                aria-pressed={kind === t}
                onClick={() => change(t)}
              >
                {tabs[t]}
              </button>
            ))}
          </nav>
        )}
        {timed && (
          <div className="period-controls">
            <select
              aria-label={tr("Period")}
              value={period ? (period.month === null ? "year" : "month") : days}
              onChange={(e) => {
                const choice = e.target.value;
                if (choice === "year" || choice === "month")
                  changeCalendar(
                    period?.year ?? today.getFullYear(),
                    choice === "year" ? null : today.getMonth(),
                  );
                else change(kind, Number(choice));
              }}
            >
              {periods.map((d) => (
                <option key={d} value={d}>
                  {d ? tr("Last ") + d + " " + tr("days") : tr("All time")}
                </option>
              ))}
              {kind === "rankings" && (
                <>
                  <option value="month">{tr("Monthly")}</option>
                  <option value="year">{tr("Year in review")}</option>
                </>
              )}
            </select>
            {period && (
              <>
                {period.month !== null && (
                  <select
                    aria-label={tr("Month")}
                    value={period.month}
                    onChange={(e) =>
                      changeCalendar(period.year, Number(e.target.value))
                    }
                  >
                    {Array.from({ length: 12 }, (_, i) => (
                      <option key={i} value={i}>
                        {monthName.format(new Date(2020, i, 1))}
                      </option>
                    ))}
                  </select>
                )}
                <select
                  aria-label={tr("Year")}
                  value={period.year}
                  onChange={(e) =>
                    changeCalendar(Number(e.target.value), period.month)
                  }
                >
                  {Array.from(
                    { length: today.getFullYear() - 1969 },
                    (_, i) => today.getFullYear() - i,
                  ).map((y) => (
                    <option key={y} value={y}>
                      {y}
                    </option>
                  ))}
                </select>
              </>
            )}
          </div>
        )}
      </div>
      {error ? (
        <LocalErrorState
          title={
            kind === "history"
              ? tr("Could not load listening history")
              : tr("Could not load insights")
          }
          onRetry={() => setRetry((r) => r + 1)}
        >
          {null}
        </LocalErrorState>
      ) : !report ? (
        <Skeleton
          label={
            kind === "history"
              ? tr("Loading listening history")
              : tr("Loading insights")
          }
        />
      ) : kind === "rankings" ? (
        report.artists.length + report.albums.length > 0 ||
        report.summary?.plays ||
        report.summary?.skips ? (
          <>
            {period && report.summary && <Recap data={report.summary} />}
            {report.summary && <ListeningTotals data={report.summary} />}
            <div className="insight-ranks">
              <Rankings items={report.artists} kind="artists" />
              <Rankings items={report.albums} kind="albums" />
            </div>
          </>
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
                    {tr("Previous")}
                  </Button>
                  <Button
                    disabled={!report.hasMore}
                    onClick={() => change(kind, days, page + 1)}
                  >
                    {tr("Next")}
                  </Button>
                </div>
              )}
            </div>
          )}
          {!report.rows.length && (
            <p>{page ? tr("No more results.") : empty[kind]}</p>
          )}
          {report.rows.map((row, index) => {
            const t = row.track;
            const title = displayTrackTitle(t.title, t.relPath);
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
                    {kind === "history"
                      ? [t.artist, t.album].filter(Boolean).join(" · ")
                      : t.relPath}
                  </small>
                </span>
                <span>
                  {kind === "metadata"
                    ? missingFields(row)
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
            return kind !== "history" ? (
              <div
                className="insight-result"
                role="group"
                aria-label={t.relPath}
                key={t.id}
              >
                <div className="insight-row">{content}</div>
                {kind === "duplicates" && (
                  <IconButton
                    title={tr("Play")}
                    aria-label={tr("Play")}
                    onClick={() => void player.playCollection([t.id], t.id)}
                  >
                    <Play size={16} />
                  </IconButton>
                )}
                <IconButton
                  title={tr("Edit details")}
                  aria-label={tr("Edit details")}
                  onClick={() => openEditor([t.id])}
                >
                  <Pencil size={16} />
                </IconButton>
                <ActionMenu
                  label={tr("More actions")}
                  items={[
                    {
                      icon: FolderOpen,
                      label: tr("Show in folder"),
                      run: () =>
                        void revealTrack(t.id).catch((e) =>
                          window.alert(String(e)),
                        ),
                    },
                  ]}
                />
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

function Recap({ data }: { data: NonNullable<LibraryReport["summary"]> }) {
  const player = usePlayer();
  const top = data.topTracks;
  const first = top[0]?.track;

  return (
    <section aria-label={tr("Top tracks")} className="recap">
      <div className="recap-cover">
        {first && (
          <ArtworkPlaceholder
            title={displayTrackTitle(first.title, first.relPath)}
            artworkKey={first.artworkKey}
            seed={first.id}
            className="album-artwork"
          />
        )}
        <div>
          <span>
            {message(
              data.activeDays === 1
                ? "{0} day of listening"
                : "{0} days of listening",
              data.activeDays,
            )}
          </span>
        </div>
      </div>
      {!!top.length && (
        <div>
          <h2>{tr("Top tracks")}</h2>
          {top.map(({ track, plays }, index) => (
            <button
              className="insight-rank"
              key={track.id}
              onClick={() =>
                void player.playCollection(
                  top.map((t) => t.track.id),
                  track.id,
                )
              }
            >
              {player.snapshot?.currentTrack?.track.id === track.id ? (
                <PlayingWave active={player.snapshot.status === "playing"} />
              ) : (
                <span>{index + 1}</span>
              )}
              <span className="entity-title">
                {displayTrackTitle(track.title, track.relPath)}
                {track.artist && <small> · {track.artist}</small>}
              </span>
              <strong>{plays}</strong>
            </button>
          ))}
        </div>
      )}
    </section>
  );
}

function ListeningTotals({
  data: d,
}: {
  data: NonNullable<LibraryReport["summary"]>;
}) {
  const duration = (s: number) =>
    Math.floor(s / 3600) + " h " + Math.floor((s % 3600) / 60) + " min";
  const months = new Intl.DateTimeFormat(locale, {
    month: "short",
    year: "numeric",
    timeZone: "UTC",
  });
  const delta = d.previousSeconds
    ? ((d.seconds ?? 0) - d.previousSeconds) / d.previousSeconds
    : null;
  const groups: [string, [string, number][]][] = [
    [tr("Top genres"), d.genres],
    [
      tr("Busiest hours"),
      d.hours.map(([h, n]) => [
        /^\d{1,2}$/.test(h) ? h.padStart(2, "0") + ":00" : h,
        n,
      ]),
    ],
    [
      tr("Monthly plays"),
      d.months.map(([m, n]) => {
        const date = new Date(m + "-01T00:00:00Z");
        return [Number.isNaN(date.getTime()) ? m : months.format(date), n];
      }),
    ],
  ];
  return (
    <section className="listening-totals">
      <div className="time-heading">
        <span>{tr("Listening time")}</span>
        <strong>{duration(d.seconds ?? 0)}</strong>
        {delta !== null && (
          <span className="time-change">
            {new Intl.NumberFormat(locale, {
              style: "percent",
              maximumFractionDigits: 1,
              signDisplay: "exceptZero",
            }).format(delta)}
          </span>
        )}
      </div>
      <dl>
        {[
          ...(d.previousSeconds != null
            ? [[tr("Previous period"), duration(d.previousSeconds)]]
            : []),
          [tr("Plays"), d.plays],
          [tr("Skips"), d.skips],
          [tr("First plays"), d.discoveries],
          [tr("Albums heard in full"), d.completeAlbums],
        ].map(([label, n]) => (
          <div key={label}>
            <dt>{label}</dt>
            <dd>{n}</dd>
          </div>
        ))}
      </dl>
      <div className="listening-groups">
        {groups.map(([label, rows]) => {
          const max = Math.max(1, ...rows.map((r) => r[1]));
          return (
            rows.length > 0 && (
              <details key={label}>
                <summary>{label}</summary>
                <dl className="listening-bars">
                  {rows.map(([name, n]) => (
                    <div key={name}>
                      <dt>{name}</dt>
                      <dd>
                        <span
                          aria-hidden
                          style={{ width: (100 * n) / max + "%" }}
                        />
                        {n}
                      </dd>
                    </div>
                  ))}
                </dl>
              </details>
            )
          );
        })}
      </div>
    </section>
  );
}
