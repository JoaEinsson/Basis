import { useEffect, useRef, useState } from "react";
import { ChevronLeft, ChevronRight, ImageIcon, Search } from "lucide-react";
import type {
  AlbumEdition,
  ArchivePicture,
  CoverPreview,
  Details,
  EditionTrack,
} from "../../lib/bindings";
import { tr, message } from "../../lib/i18n";
import { fields, keys, patch, value } from "../../lib/metadata";
import { metadataApi } from "../../lib/tauri";
import { Button, TextInput, Toggle } from "../ui";

const pageSize = 6;
function position(disc: string, track: string) {
  return [disc, track].every((n) => /^\d{1,4}$/.test(n) && Number(n) > 0)
    ? Number(disc) + ":" + Number(track)
    : "";
}
export function alignAlbum(rows: Details[], tracks: EditionTrack[]) {
  const single = tracks.every((t) => t.fields.disc === "1");
  const positions = rows.map((row) =>
    position(value(row, "disc") || (single ? "1" : ""), value(row, "track")),
  );
  const seen = new Set<string>();
  const duplicates = new Set<string>();
  for (const key of positions) {
    if (seen.has(key)) duplicates.add(key);
    seen.add(key);
  }
  const map = new Map<string, number>();
  tracks.forEach(({ fields: f }, i) => {
    const key = position(f.disc, f.track);
    if (key) map.set(key, map.has(key) ? -1 : i);
  });
  return rows.map((row, i) => {
    const key = positions[i];
    const index = map.get(key) ?? -1;
    if (index < 0 || duplicates.has(key)) return -1;
    const { fields, seconds } = tracks[index];
    if (
      row.durationMs &&
      seconds &&
      Math.abs(row.durationMs / 1000 - seconds) > 5
    )
      return -1;
    if (
      (["recordingId", "releaseId"] as const).some((k) => {
        const current = value(row, k);
        return current && current !== fields[k];
      })
    )
      return -1;
    return index;
  });
}
function label(t: EditionTrack) {
  const f = t.fields;
  const time = t.seconds
    ? " · " +
      Math.floor(t.seconds / 60) +
      ":" +
      String(t.seconds % 60).padStart(2, "0")
    : "";
  return f.disc + "." + f.track + "  " + f.title + time;
}
export function AlbumLookup({
  rows,
  onChange,
  onCover,
}: {
  rows: Details[];
  onChange: (updates: Details[]) => void;
  onCover: (image: CoverPreview) => void;
}) {
  const [album, setAlbum] = useState(value(rows[0], "album"));
  const [artist, setArtist] = useState(
    value(rows[0], "albumArtist") || value(rows[0], "artist"),
  );
  const [editions, setEditions] = useState<AlbumEdition[]>();
  const [release, setRelease] = useState("");
  const [tracks, setTracks] = useState<EditionTrack[]>([]);
  const [mapping, setMapping] = useState<number[]>([]);
  const [replace, setReplace] = useState(false);
  const [pictures, setPictures] = useState<ArchivePicture[]>();
  const [picture, setPicture] = useState(0);
  const [size, setSize] = useState(0);
  const [preview, setPreview] = useState<CoverPreview>();
  const [page, setPage] = useState(0);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");
  const active = useRef(false);
  const group = useRef<HTMLFieldSetElement>(null);
  const returnFocus = useRef<HTMLElement | null>(null);
  useEffect(() => {
    if (busy || !returnFocus.current) return;
    const from = returnFocus.current;
    returnFocus.current = null;
    if (document.activeElement !== document.body) return;
    const next = group.current?.querySelector<HTMLElement>("[data-next]");
    (next ?? from).focus();
  }, [busy]);
  useEffect(() => {
    active.current = true;
    return () => {
      active.current = false;
    };
  }, []);
  async function request<T>(task: () => Promise<T>, done: (v: T) => void) {
    const trigger = document.activeElement;
    returnFocus.current =
      trigger instanceof HTMLElement && group.current?.contains(trigger)
        ? trigger
        : null;
    setBusy(true);
    setError("");
    setNotice("");
    try {
      const result = await task();
      if (active.current) done(result);
    } catch (e) {
      if (active.current)
        setError(tr(e instanceof Error ? e.message : String(e)));
    } finally {
      if (active.current) setBusy(false);
    }
  }
  function clear() {
    setRelease("");
    setTracks([]);
    setMapping([]);
    setPictures(undefined);
    setPreview(undefined);
    setReplace(false);
    setPage(0);
    setNotice("");
    setError("");
  }
  function search() {
    clear();
    setEditions(undefined);
    void request(
      () => metadataApi.editions(album.trim(), artist.trim()),
      setEditions,
    );
  }
  function choose(id: string) {
    clear();
    if (!id) return;
    void request(
      () => metadataApi.edition(id),
      (items) => {
        setRelease(id);
        setTracks(items);
        setMapping(alignAlbum(rows, items));
      },
    );
  }
  function selectPicture(items: ArchivePicture[], i: number) {
    setPicture(i);
    setPreview(undefined);
    setSize(items[i]?.sizes.at(-1) ?? 0);
    setNotice("");
  }
  const current = pictures?.[picture];
  const matches = mapping.filter((i) => i >= 0).length;
  const selected = new Set(mapping);
  const conflicts = new Set<number>();
  const updated: Details[] = [];
  rows.forEach((row, i) => {
    const target = tracks[mapping[i]];
    if (!target) return;
    const diff = keys.filter(
      (k) =>
        target.fields[k] &&
        target.fields[k] !== value(row, k) &&
        (replace || !value(row, k)),
    );
    if (
      !replace &&
      (["releaseId", "recordingId"] as const).some(
        (k) => value(row, k) && value(row, k) !== target.fields[k],
      )
    ) {
      conflicts.add(i);
      return;
    }
    if (diff.length)
      updated.push(
        patch(row, Object.fromEntries(diff.map((k) => [k, target.fields[k]]))),
      );
  });
  const pages = Math.ceil(rows.length / pageSize);
  return (
    <fieldset
      ref={group}
      className="edition-lookup"
      disabled={busy}
      aria-busy={busy}
    >
      <div className="metadata-fields">
        <label>
          {fields.album}
          <TextInput
            value={album}
            onChange={(e) => {
              setAlbum(e.target.value);
              clear();
              setEditions(undefined);
            }}
          />
        </label>
        <label>
          {fields.albumArtist}
          <TextInput
            value={artist}
            onChange={(e) => {
              setArtist(e.target.value);
              clear();
              setEditions(undefined);
            }}
          />
        </label>
      </div>
      <div className="metadata-tools">
        <Button disabled={!album.trim()} onClick={search}>
          <Search aria-hidden size={16} />
          {tr("Find editions")}
        </Button>
        {busy && <span role="status">{tr("Loading…")}</span>}
        {editions?.length === 0 && (
          <span role="status">{tr("No matches")}</span>
        )}
      </div>
      {!!editions?.length && (
        <select
          className="ui-input"
          data-next={!pictures && !release ? "" : undefined}
          aria-label={tr("Album edition")}
          value={release}
          onChange={(e) => choose(e.target.value)}
        >
          <option value="">{tr("Choose an edition")}</option>
          {editions.map((r) => (
            <option key={r.id} value={r.id}>
              {[r.title, r.artist, r.details, r.id.slice(0, 8)]
                .filter(Boolean)
                .join(" · ")}
            </option>
          ))}
        </select>
      )}
      {release && !tracks.length && !busy && (
        <span role="status">{tr("No matches")}</span>
      )}
      {!!tracks.length && (
        <>
          <div className="personal-heading">
            <strong>
              {message(
                "Matched: {0} of {1}",
                matches - conflicts.size,
                rows.length,
              )}
            </strong>
            {pages > 1 && (
              <div className="metadata-tools">
                <Button
                  size="compact"
                  variant="text"
                  aria-label={tr("Previous")}
                  disabled={!page}
                  onClick={() => setPage(page - 1)}
                >
                  <ChevronLeft aria-hidden size={16} />
                </Button>
                {page + 1} / {pages}
                <Button
                  size="compact"
                  variant="text"
                  aria-label={tr("Next")}
                  disabled={page + 1 === pages}
                  onClick={() => setPage(page + 1)}
                >
                  <ChevronRight aria-hidden size={16} />
                </Button>
              </div>
            )}
          </div>
          {rows.slice(page * pageSize, (page + 1) * pageSize).map((row, j) => {
            const i = page * pageSize + j;
            const file = row.path.split("/").at(-1);
            return (
              <label
                className="edition-pair"
                key={row.id}
                data-unmatched={mapping[i] < 0 || conflicts.has(i) || undefined}
              >
                <span title={row.path}>
                  {file}
                  {conflicts.has(i) ? (
                    <small>{tr("Conflicting IDs")}</small>
                  ) : mapping[i] < 0 ? (
                    <small>{tr("Unmatched")}</small>
                  ) : null}
                </span>
                <select
                  className="ui-input"
                  aria-label={message("Match for {0}", row.path)}
                  value={mapping[i]}
                  onChange={(e) => {
                    setMapping(
                      mapping.map((n, k) =>
                        k === i ? Number(e.target.value) : n,
                      ),
                    );
                    setNotice("");
                  }}
                >
                  <option value="-1">{tr("Skip track")}</option>
                  {tracks.map((t, k) => (
                    <option
                      value={k}
                      key={k}
                      disabled={selected.has(k) && mapping[i] !== k}
                    >
                      {label(t)}
                    </option>
                  ))}
                </select>
              </label>
            );
          })}
          <div className="metadata-tools">
            <Toggle
              checked={replace}
              onChange={(e) => {
                setReplace(e.target.checked);
                setNotice("");
              }}
            >
              {tr("Replace existing values")}
            </Toggle>
            <Button
              variant="primary"
              disabled={!updated.length}
              onClick={() => {
                onChange(updated);
                setNotice(tr("Added to draft"));
              }}
            >
              {updated.length
                ? message("Add to draft ({0})", updated.length)
                : tr("No changes")}
            </Button>
            {!pictures?.length && (
              <Button
                variant="text"
                onClick={() =>
                  void request(
                    () => metadataApi.artwork(release),
                    (items) => {
                      setPictures(items);
                      selectPicture(items, 0);
                    },
                  )
                }
              >
                <ImageIcon aria-hidden size={16} />
                {tr("Browse artwork")}
              </Button>
            )}
            {pictures?.length === 0 && (
              <span role="status">{tr("No artwork for this edition")}</span>
            )}
          </div>
          {pictures && current && (
            <>
              <div className="edition-pair">
                <select
                  className="ui-input"
                  data-next={!preview ? "" : undefined}
                  aria-label={tr("Artwork")}
                  value={picture}
                  onChange={(e) =>
                    selectPicture(pictures, Number(e.target.value))
                  }
                >
                  {pictures.map((p, i) => (
                    <option key={p.id} value={i}>
                      {i + 1} ·{" "}
                      {p.types
                        .map((t) =>
                          t === "Back"
                            ? tr("Back cover")
                            : t === "Front"
                              ? tr("Front cover")
                              : t,
                        )
                        .join(", ") || tr("Artwork")}
                    </option>
                  ))}
                </select>
                <select
                  className="ui-input"
                  aria-label={tr("Resolution")}
                  value={size}
                  onChange={(e) => {
                    setSize(Number(e.target.value));
                    setPreview(undefined);
                    setNotice("");
                  }}
                >
                  {current.sizes.map((n) => (
                    <option value={n} key={n}>
                      {n} px
                    </option>
                  ))}
                  <option value={0}>{tr("Original (up to 1200 px)")}</option>
                </select>
              </div>
              <div className="metadata-tools">
                {preview ? (
                  <>
                    <img
                      className="edition-preview"
                      src={preview.image}
                      alt={tr("Selected cover")}
                    />
                    <Button
                      data-next=""
                      onClick={() => {
                        onCover(preview);
                        setNotice(tr("Cover added to draft"));
                      }}
                    >
                      {tr("Use cover for selection")}
                    </Button>
                  </>
                ) : (
                  <Button
                    onClick={() =>
                      void request(
                        () => metadataApi.picture(release, current.id, size),
                        setPreview,
                      )
                    }
                  >
                    {tr("Preview cover")}
                  </Button>
                )}
              </div>
            </>
          )}
        </>
      )}
      {error && <p role="alert">{error}</p>}
      {notice && <p role="status">{notice}</p>}
    </fieldset>
  );
}
