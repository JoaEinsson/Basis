import { useEffect, useRef, useState, type ReactNode } from "react";
import { ImagePlus, Pencil, Search, Undo2 } from "lucide-react";
import type {
  ArtistDto,
  ArtistProfile,
  ArtistSource,
  Biography,
  ProfileSheet,
  WikiLanguage,
} from "../../lib/bindings";
import { profileApi, metadataApi } from "../../lib/tauri";
import { tr, locale, message } from "../../lib/i18n";
import { useLibraryContext } from "../shell/LibraryContext";
import { Button, Dialog, TextArea, TextInput } from "../ui";

function Sources({ data }: { data: ArtistProfile }) {
  const [error, setError] = useState("");
  function visit(source: ArtistSource) {
    setError("");
    void profileApi
      .source(source)
      .catch((e) => setError(String(e.message ?? e)));
  }
  const { article, credit } = data;
  if (!article && !credit) return null;
  return (
    <div className="artist-sources">
      {article && (
        <div>
          <button
            type="button"
            onClick={() =>
              visit({
                source: "wikipedia",
                language: article.language,
                page: article.page,
              })
            }
          >
            {tr("Adapted from Wikipedia")} · {article.title}
          </button>
          {" · "}
          <button
            type="button"
            onClick={() => visit({ source: "license", code: "CC BY-SA 4.0" })}
          >
            CC BY-SA 4.0
          </button>
        </div>
      )}
      {credit && (
        <div>
          <button
            type="button"
            onClick={() => visit({ source: "commons", page: credit.page })}
          >
            {message("Photo (resized) by {0}", credit.creator)}
          </button>
          {" · "}
          <button
            type="button"
            onClick={() => visit({ source: "license", code: credit.license })}
          >
            {credit.license}
          </button>
        </div>
      )}
      {error && <p role="alert">{error}</p>}
    </div>
  );
}

export function ArtistHeader({
  artist,
  children,
}: {
  artist: ArtistDto;
  children: ReactNode;
}) {
  const { library } = useLibraryContext();
  const [sheet, setSheet] = useState<ProfileSheet>();
  const [error, setError] = useState("");
  const [edit, setEdit] = useState(false);
  const [expanded, setExpanded] = useState(false);
  const [retry, setRetry] = useState(0);
  const libraryId = library?.libraryId,
    rootHash = library?.rootInstanceHash;
  useEffect(() => {
    let alive = true;
    setError("");
    setSheet(undefined);
    setExpanded(false);
    setEdit(false);
    if (libraryId && rootHash) {
      void profileApi
        .read(libraryId, rootHash, artist.artistKey)
        .then((s) => {
          if (alive) setSheet(s);
        })
        .catch((e) => {
          if (alive) setError(String(e.message ?? e));
        });
    }
    return () => {
      alive = false;
    };
  }, [artist.artistKey, libraryId, rootHash, retry]);
  const current = sheet?.current;
  const bio = current?.bio ?? "";
  const preview = Array.from(bio.replace(/\s+/g, " ")).slice(0, 261);
  const long = preview.length > 260 || bio.split("\n").length > 3;
  return (
    <header className="artist-header">
      <div className="artist-intro">
        {sheet?.image && (
          <img
            className="artist-portrait"
            src={sheet.image}
            alt={artist.name}
          />
        )}
        <div className="artist-titles">
          <div className="artist-name">
            <h1>{artist.name}</h1>
            {sheet && (
              <Button
                size="compact"
                variant="text"
                aria-label={tr("Edit artist profile")}
                title={tr("Edit artist profile")}
                onClick={() => setEdit(true)}
              >
                <Pencil size={16} aria-hidden />
              </Button>
            )}
          </div>
          {children}
        </div>
      </div>
      {error && (
        <div role="alert" className="metadata-tools">
          <span>{error}</span>
          <Button variant="text" onClick={() => setRetry(retry + 1)}>
            {tr("Retry")}
          </Button>
        </div>
      )}
      {current && (bio || current.credit) && (
        <div className="artist-about">
          {bio && (
            <p className="artist-bio">
              {long && !expanded
                ? preview.length > 260
                  ? preview
                      .slice(0, 260)
                      .join("")
                      .replace(/[\s.,;:…]+$/, "") + "…"
                  : preview.join("")
                : bio}
            </p>
          )}
          {long && (
            <Button
              variant="text"
              size="compact"
              aria-expanded={expanded}
              onClick={() => setExpanded(!expanded)}
            >
              {expanded ? tr("Show less") : tr("Read more")}
            </Button>
          )}
          {(current.article || current.credit) && (
            <details className="artist-attribution">
              <summary>{tr("Sources")}</summary>
              <Sources data={current} />
            </details>
          )}
        </div>
      )}
      {edit && sheet && libraryId && rootHash && (
        <ProfileEditor
          artist={artist}
          sheet={sheet}
          libraryId={libraryId}
          rootHash={rootHash}
          close={(s) => {
            if (s) {
              setSheet(s);
              setExpanded(false);
            }
            setEdit(false);
          }}
        />
      )}
    </header>
  );
}

type Mode = "edit" | "find" | "review" | "undo" | "discard";
function ProfileEditor({
  artist,
  sheet,
  libraryId,
  rootHash,
  close,
}: {
  artist: ArtistDto;
  sheet: ProfileSheet;
  libraryId: string;
  rootHash: string;
  close: (next?: ProfileSheet) => void;
}) {
  const [draft, setDraft] = useState(sheet.current);
  const [image, setImage] = useState(sheet.image);
  const [mode, setMode] = useState<Mode>("edit");
  const [term, setTerm] = useState(artist.name);
  const [language, setLanguage] = useState<WikiLanguage>(
    locale === "pt-BR" ? "pt" : "en",
  );
  const [hits, setHits] = useState<Biography[]>();
  const [index, setIndex] = useState(0);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const title = useRef<HTMLHeadingElement>(null);
  const body = useRef<HTMLFieldSetElement>(null);
  const alive = useRef(false);
  useEffect(() => {
    alive.current = true;
    return () => {
      alive.current = false;
    };
  }, []);
  useEffect(() => {
    title.current?.focus();
    if (body.current) body.current.scrollTop = 0;
  }, [mode]);
  const dirty = JSON.stringify(sheet.current) !== JSON.stringify(draft);
  const hit = hits?.[index];
  const reviewing = mode === "review" || mode === "undo";
  const current = mode === "undo" && sheet.undo ? sheet.undo : draft;
  const picture = mode === "undo" ? sheet.undoImage : image;
  async function run<T>(task: () => Promise<T>, done: (v: T) => void) {
    if (busy) return;
    setBusy(true);
    setError("");
    try {
      const result = await task();
      if (alive.current) done(result);
    } catch (e) {
      if (alive.current) setError(e instanceof Error ? e.message : String(e));
    } finally {
      if (alive.current) setBusy(false);
    }
  }
  function back() {
    if (busy) return;
    setError("");
    if (mode !== "edit") setMode("edit");
    else if (dirty) setMode("discard");
    else close();
  }
  function search() {
    if (!term.trim()) return;
    setHits(undefined);
    setIndex(0);
    setMode("find");
    void run(() => profileApi.search(language, term.trim()), setHits);
  }
  return (
    <Dialog
      origin="center"
      ariaLabelledBy="profile-title"
      step={mode === "find" ? `find-${index}` : mode}
      className="metadata-editor personal-fields"
      initialFocusRef={title}
      onClose={back}
      dismissible={!busy}
    >
      <h2 id="profile-title" tabIndex={-1} ref={title}>
        {mode === "discard"
          ? tr("Discard changes?")
          : reviewing
            ? tr("Review changes")
            : mode === "find"
              ? tr("Find biography")
              : artist.name}
      </h2>
      <fieldset
        data-dialog-content
        className="metadata-body"
        ref={body}
        disabled={busy}
      >
        {mode === "edit" && (
          <>
            <div className="metadata-tools profile-tools">
              {image && (
                <img
                  className="profile-preview"
                  alt={artist.name}
                  src={image}
                />
              )}
              <Button
                onClick={() =>
                  void run(
                    () => metadataApi.cover(),
                    (v) => {
                      if (v) {
                        setDraft({ ...draft, photo: v.digest, credit: null });
                        setImage(v.image);
                      }
                    },
                  )
                }
              >
                <ImagePlus size={16} aria-hidden />
                {tr("Choose photo")}
              </Button>
              {image && (
                <Button
                  variant="text"
                  onClick={() => {
                    setDraft({ ...draft, photo: null, credit: null });
                    setImage(null);
                  }}
                >
                  {tr("Remove photo")}
                </Button>
              )}
              <Button
                variant="text"
                onClick={() => {
                  setMode("find");
                  setError("");
                }}
              >
                <Search size={15} aria-hidden />
                {tr("Find biography")}
              </Button>
            </div>
            <label className="profile-text">
              {tr("Biography")}
              <TextArea
                rows={5}
                maxLength={32768}
                value={draft.bio}
                onChange={(e) =>
                  setDraft({
                    ...draft,
                    bio: e.target.value,
                    article: e.target.value.trim() ? draft.article : null,
                  })
                }
              />
            </label>
            <Sources data={draft} />
          </>
        )}
        {mode === "find" && (
          <>
            <form
              className="profile-search"
              onSubmit={(e) => {
                e.preventDefault();
                search();
              }}
            >
              <TextInput
                aria-label={tr("Artist")}
                value={term}
                onChange={(e) => {
                  setTerm(e.target.value);
                  setHits(undefined);
                }}
                maxLength={256}
              />
              <select
                className="ui-input"
                aria-label={tr("Language")}
                value={language}
                onChange={(e) => {
                  setLanguage(e.target.value as WikiLanguage);
                  setHits(undefined);
                }}
              >
                <option value="en">English</option>
                <option value="pt">Português</option>
              </select>
              <Button type="submit" disabled={!term.trim()}>
                <Search aria-hidden size={15} />
                Wikipedia
              </Button>
            </form>
            {hits?.length === 0 && <p role="status">{tr("No matches")}</p>}
            {hits && hit && (
              <>
                <select
                  className="ui-input"
                  aria-label={tr("Article")}
                  value={index}
                  onChange={(e) => {
                    setIndex(Number(e.target.value));
                    setError("");
                  }}
                >
                  {hits.map((h, i) => (
                    <option key={h.article.page} value={i}>
                      {h.article.title}
                    </option>
                  ))}
                </select>
                <div className="metadata-tools">
                  <Button
                    onClick={() => {
                      setDraft({
                        ...draft,
                        bio: hit.bio,
                        article: hit.article,
                      });
                      setError("");
                      setMode("edit");
                    }}
                  >
                    {tr("Use biography")}
                  </Button>
                  {hit.picture && (
                    <Button
                      variant="text"
                      onClick={() =>
                        void run(
                          () => profileApi.photo(hit.picture!),
                          (photo) => {
                            setDraft({
                              ...draft,
                              photo: photo.preview.digest,
                              credit: photo.credit,
                            });
                            setImage(photo.preview.image);
                            setMode("edit");
                          },
                        )
                      }
                    >
                      {tr("Preview photo")}
                    </Button>
                  )}
                </div>
                <Sources
                  data={{
                    article: hit.article,
                    credit: null,
                    photo: null,
                    bio: hit.bio,
                  }}
                />
                <p className="artist-bio">{hit.bio}</p>
              </>
            )}
          </>
        )}
        {reviewing && (
          <>
            <strong>{artist.name}</strong>
            {picture ? (
              <img
                className="profile-preview"
                alt={artist.name}
                src={picture}
              />
            ) : (
              sheet.image && <p>{tr("Remove photo")}</p>
            )}
            {current.bio ? (
              <p className="artist-bio">{current.bio}</p>
            ) : (
              sheet.current.bio && <p>{tr("Remove biography")}</p>
            )}
            <Sources data={current} />
          </>
        )}
        {busy && <p role="status">{tr("Loading…")}</p>}
        {error && (
          <p role="alert" className="inline-error">
            {error}
          </p>
        )}
      </fieldset>
      <div className="ui-dialog-actions">
        {mode === "edit" && !dirty && sheet.undo && (
          <Button
            disabled={busy}
            variant="text"
            onClick={() => setMode("undo")}
          >
            <Undo2 aria-hidden size={15} />
            {tr("Undo")}
          </Button>
        )}
        <Button disabled={busy} variant="text" onClick={back}>
          {mode === "discard"
            ? tr("Keep editing")
            : mode === "edit"
              ? tr("Cancel")
              : tr("Back")}
        </Button>
        {mode === "discard" && (
          <Button variant="destructive" onClick={() => close()}>
            {tr("Discard")}
          </Button>
        )}
        {mode === "edit" && (
          <Button
            disabled={busy || !dirty}
            variant="primary"
            onClick={() => {
              setMode("review");
              setError("");
            }}
          >
            {tr("Review")}
          </Button>
        )}
        {reviewing && (
          <Button
            disabled={busy}
            variant="primary"
            onClick={() =>
              void run(
                () =>
                  profileApi.save(
                    libraryId,
                    rootHash,
                    artist.name,
                    sheet.revision,
                    mode === "undo"
                      ? { action: "undo" }
                      : { action: "replace", profile: draft },
                  ),
                close,
              )
            }
          >
            {mode === "undo" ? tr("Undo") : tr("Save changes")}
          </Button>
        )}
      </div>
    </Dialog>
  );
}
