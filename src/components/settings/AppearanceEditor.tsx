import { message } from "../../lib/i18n";
import {
  tr,
  chooseLanguage,
  preferredLanguage,
  type Language,
} from "../../lib/i18n";
import {
  Check,
  Copy,
  Download,
  FileUp,
  Palette,
  Play,
  SkipBack,
  SkipForward,
  RotateCcw,
  Save,
  Search,
  Trash2,
  X,
} from "lucide-react";
import { useEffect, useMemo, useRef, useState } from "react";
import {
  deleteTheme as removeTheme,
  duplicateTheme,
  exportTheme,
  getEditableTheme,
  getThemeTokenRegistry,
  importTheme,
  resolveTheme,
  saveThemeEdits,
} from "../../lib/tauri";
import type {
  EditableTheme,
  ResolvedTheme,
  ThemeSummary,
  ThemeTokenDescriptor,
  ThemeTokenValue,
} from "../../lib/types";
import { packTheme, readThemeFile } from "../../theme/package";
import { ScenePreview } from "../../theme/Scene";
import { duskRoles, previewPalette } from "../../theme/pixelArt";
import { useTheme } from "../../theme/ThemeProvider";
import {
  Button,
  Checkbox,
  Dialog,
  DialogActions,
  RangeInput,
  SegmentedControl,
  Toggle,
} from "../ui";

const BASIC_TOKENS = new Set([
  "effects.pixelPalette",
  "effects.scene",
  "effects.corner",
  "effects.response",
  "effects.spread",
  "effects.decay",
  "effects.viscosity",
  "effects.glow",
  "effects.pigment.outer",
  "effects.pigment.middle",
  "effects.pigment.inner",
  "effects.pigment.light",
  "color.background.canvas",
  "color.background.surface",
  "color.text.primary",
  "color.accent.primary",
  "shape.radius.surface",
  "density.scale",
  "type.scale",
  "effects.surfaceOpacity",
  "effects.backdropBlur",
  "shape.radius.artwork",
  "effects.artworkSaturation",
  "motion.duration.normal",
  "color.lyrics.active",
  "color.lyrics.past",
  "color.lyrics.upcoming",
  "color.lyrics.translation",
  "component.lyrics.activeScale",
  "component.lyrics.inactiveOpacity",
]);

export function AppearanceEditor({
  libraryReady,
  visible = true,
}: {
  libraryReady: boolean;
  visible?: boolean;
}) {
  const nameRef = useRef<HTMLInputElement>(null);
  const opener = useRef<HTMLButtonElement | null>(null);
  const theme = useTheme();
  const { preview, clearPreview } = theme;
  const [previews, setPreviews] = useState<Record<string, ResolvedTheme>>({});
  const [registry, setRegistry] = useState<ThemeTokenDescriptor[]>([]);
  const [editing, setEditing] = useState<EditableTheme | null>(null);
  const [baseTokens, setBaseTokens] = useState<Record<string, ThemeTokenValue>>(
    {},
  );
  const [draftTokens, setDraftTokens] = useState<
    Record<string, ThemeTokenValue>
  >({});
  const [draftName, setDraftName] = useState("");
  const [mode, setMode] = useState<"basic" | "advanced">("basic");
  const [query, setQuery] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [duplicateSource, setDuplicateSource] = useState<ThemeSummary | null>(
    null,
  );
  const [importOpen, setImportOpen] = useState(false);
  const [importSource, setImportSource] = useState("");
  const [importReplace, setImportReplace] = useState(false);
  const [exported, setExported] = useState<{
    name: string;
    source: string;
  } | null>(null);
  const [confirmingDelete, setConfirmingDelete] = useState(false);
  const [confirmingDiscard, setConfirmingDiscard] = useState(false);
  const [confirmingReset, setConfirmingReset] = useState(false);

  useEffect(() => {
    if (!libraryReady || !editing) return;
    void getThemeTokenRegistry()
      .then((tokens) =>
        setRegistry(
          tokens.map((token) => ({
            ...token,
            label: tr(token.label),
            category: tr(token.category),
          })),
        ),
      )
      .catch(() => setRegistry([]));
  }, [libraryReady, editing]);

  useEffect(() => {
    if (!theme.catalog || !visible || editing) return;
    let active = true;
    void Promise.allSettled(
      theme.catalog.themes.map(
        async (item) => [item.id, await resolveTheme(item.id)] as const,
      ),
    ).then((results) => {
      if (!active) return;
      setPreviews(
        Object.fromEntries(
          results.flatMap((result) =>
            result.status === "fulfilled" ? [result.value] : [],
          ),
        ),
      );
    });
    return () => {
      active = false;
    };
  }, [theme.catalog, visible, editing]);

  useEffect(() => {
    if (!editing) return;
    if (visible)
      preview(
        previewPalette({ ...baseTokens, ...draftTokens }),
        editing.appearance,
        editing.pixelArt ?? undefined,
      );
  }, [baseTokens, draftTokens, editing, preview, visible]);
  useEffect(() => {
    if (!editing || !visible) return;
    return clearPreview;
  }, [visible, editing, clearPreview]);
  useEffect(() => {
    if (
      !visible ||
      busy ||
      duplicateSource ||
      importOpen ||
      confirmingDelete ||
      confirmingDiscard
    )
      return;
    if (editing) {
      nameRef.current?.focus({ preventScroll: true });
      const editor = nameRef.current?.closest(".theme-editor");
      const canvas = editor?.closest(".main-canvas");
      if (canvas && editor) {
        // scrollIntoView would also move the fixed window chrome for tall themes.
        canvas.scrollTop +=
          editor.getBoundingClientRect().top -
          canvas.getBoundingClientRect().top -
          20;
      }
    } else if (opener.current) {
      opener.current.focus();
      opener.current = null;
    }
  }, [
    editing,
    visible,
    busy,
    duplicateSource,
    importOpen,
    confirmingDelete,
    confirmingDiscard,
  ]);

  async function perform(action: () => Promise<void>) {
    setBusy(true);
    setError(null);
    try {
      await action();
    } catch (cause) {
      setError(messageFor(cause));
    } finally {
      setBusy(false);
    }
  }

  async function beginEdit(item: ThemeSummary) {
    await perform(async () => {
      if (item.builtIn) {
        setDuplicateSource(item);
        return;
      }
      const editable = await getEditableTheme(item.id);
      const base = await resolveTheme(
        editable.basedOn ??
          (editable.appearance === "light"
            ? "builtin:paper"
            : "builtin:nocturne"),
      );
      setEditing(editable);
      setBaseTokens(base.tokens);
      setDraftTokens(editable.tokens);
      setDraftName(editable.name);
      setQuery("");
    });
  }

  async function createDuplicate(name: string) {
    if (!duplicateSource) return;
    await perform(async () => {
      const created = await duplicateTheme(duplicateSource.id, name);
      setDuplicateSource(null);
      await theme.refresh();
      await beginEdit(created);
    });
  }

  async function save() {
    if (!editing) return;
    await perform(async () => {
      const savedName = draftName.trim();
      await saveThemeEdits(editing.id, savedName, draftTokens);
      setEditing(null);
      await theme.refresh();
    });
  }

  async function deleteCurrent() {
    if (!editing) return;
    await perform(async () => {
      await removeTheme(editing.id);
      theme.clearPreview();
      setEditing(null);
      setConfirmingDelete(false);
      await theme.refresh();
    });
  }

  async function importJson() {
    await perform(async () => {
      const imported = await importTheme(importSource, importReplace);
      setImportOpen(false);
      setImportSource("");
      setImportReplace(false);
      await theme.refresh();
      await beginEdit(imported);
    });
  }

  async function prepareExport(item: ThemeSummary) {
    await perform(async () => {
      setExported({ name: item.name, source: await exportTheme(item.id) });
    });
  }

  const scene = draftTokens["effects.scene"] ?? baseTokens["effects.scene"];
  const hasArt = !!editing?.pixelArt;
  const palette = hasArt ? draftTokens["effects.pixelPalette"] : undefined;
  const framed = palette === "night" || palette === "dusk";
  const displayedTokens = useMemo(() => {
    const normalized = query.trim().toLocaleLowerCase();
    return registry.filter((descriptor) => {
      if (descriptor.id === "effects.pixelPalette" && !hasArt) return false;
      const dusk = palette === "dusk";
      if (descriptor.id.startsWith("pixel.dusk.") && !dusk) return false;
      if (dusk && Object.hasOwn(duskRoles, descriptor.id)) return false;
      if (
        framed &&
        descriptor.category === tr("Scene") &&
        !["effects.pixelPalette", "effects.response", "effects.decay"].includes(
          descriptor.id,
        )
      )
        return false;
      if (descriptor.id === "color.background.titlebar") return false;
      if (descriptor.id === "effects.viscosity" && scene !== "ink")
        return false;
      if (
        mode === "basic" &&
        !framed &&
        (!scene || scene === "none") &&
        descriptor.id.startsWith("effects.") &&
        descriptor.id !== "effects.pixelPalette" &&
        descriptor.id !== "effects.scene" &&
        descriptor.category === tr("Scene")
      )
        return false;
      if (
        mode === "basic" &&
        !BASIC_TOKENS.has(descriptor.id) &&
        !descriptor.id.startsWith("pixel.dusk.")
      )
        return false;
      return (
        !normalized ||
        descriptor.id.toLocaleLowerCase().includes(normalized) ||
        descriptor.label.toLocaleLowerCase().includes(normalized) ||
        descriptor.category.toLocaleLowerCase().includes(normalized)
      );
    });
  }, [mode, query, registry, scene, hasArt, framed, palette]);

  const sections = useMemo(() => {
    const grouped = new Map<string, ThemeTokenDescriptor[]>();
    for (const descriptor of displayedTokens) {
      const group = grouped.get(descriptor.category) ?? [];
      group.push(descriptor);
      grouped.set(descriptor.category, group);
    }
    return [...grouped.entries()];
  }, [displayedTokens]);

  const previewTokens = useMemo(
    () => previewPalette({ ...baseTokens, ...draftTokens }),
    [baseTokens, draftTokens],
  );
  const contrast = contrastReport(previewTokens);
  const dirty =
    editing !== null &&
    (draftName.trim() !== editing.name ||
      !sameTokenMap(draftTokens, editing.tokens));

  function closeEditor() {
    if (dirty) {
      setConfirmingDiscard(true);
      return;
    }
    setEditing(null);
  }

  return (
    <section
      className="settings-section appearance-settings"
      id="settings-appearance"
      aria-labelledby="appearance-settings"
    >
      <LanguagePicker dirty={dirty} busy={busy} />
      <div className="settings-section-heading">
        <div>
          <h2 id="appearance-settings">{tr("Themes")}</h2>
        </div>
        <button
          type="button"
          disabled={!libraryReady || busy || !!editing}
          onClick={(e) => {
            opener.current = e.currentTarget;
            setImportSource("");
            setError(null);
            setImportOpen(true);
          }}
        >
          <FileUp aria-hidden="true" size={16} /> {tr("Import Theme")}
        </button>
      </div>

      {!libraryReady && (
        <p className="inline-error">
          {tr("Add a music folder to manage themes.")}
        </p>
      )}
      {!importOpen && (error ?? theme.error) && (
        <p className="inline-error" role="alert">
          {error ?? theme.error}
        </p>
      )}
      {theme.catalog?.warnings.map((warning) => (
        <p className="theme-warning" key={warning}>
          {warning}
        </p>
      ))}

      <Toggle
        className="system-theme-toggle"
        checked={theme.selection?.followSystemAppearance ?? false}
        disabled={!libraryReady || busy || !!editing || !theme.selection}
        onChange={(event) =>
          void perform(() => theme.setFollowSystem(event.target.checked))
        }
      >
        {tr("Follow system appearance")}
      </Toggle>

      <div className="theme-card-grid" aria-label={tr("Available Themes")}>
        {theme.catalog?.themes.map((item) => {
          const selected =
            item.appearance === "light"
              ? theme.selection?.lightSelection === item.id
              : theme.selection?.darkSelection === item.id;
          const active = selected && theme.activeAppearance === item.appearance;
          const colors = previews[item.id]?.tokens;
          return (
            <article
              className="theme-card"
              data-active={active || undefined}
              key={item.id}
            >
              <button
                className="theme-preview"
                aria-pressed={
                  theme.selection?.followSystemAppearance ? selected : active
                }
                type="button"
                disabled={busy || !!editing}
                aria-label={message(
                  "Use {0} for {1} appearance",
                  item.name,
                  tr(item.appearance),
                )}
                onClick={() =>
                  void perform(() => theme.select(item.appearance, item.id))
                }
                style={previewStyle(colors)}
              >
                {colors && (
                  <ScenePreview
                    tokens={colors}
                    art={previews[item.id]?.pixelArt}
                  />
                )}
                <span className="theme-preview-surface">
                  <span className="theme-preview-accent" />
                  <span className="theme-preview-lyric" data-state="past" />
                  <span className="theme-preview-lyric" data-state="active" />
                  <span className="theme-preview-lyric" data-state="upcoming" />
                </span>
              </button>
              <div className="theme-card-label">
                <span>
                  <strong>{item.name}</strong>
                </span>
                {(active ||
                  (selected && theme.selection?.followSystemAppearance)) && (
                  <Check aria-label={tr("Selected")} size={17} />
                )}
              </div>
              <div className="theme-card-actions">
                <button
                  type="button"
                  disabled={busy || !!editing}
                  aria-label={`${item.builtIn ? tr("Duplicate") : tr("Edit")} ${item.name}`}
                  title={item.builtIn ? tr("Duplicate") : tr("Edit")}
                  onClick={(e) => {
                    opener.current = e.currentTarget;
                    void beginEdit(item);
                  }}
                >
                  <Palette aria-hidden="true" size={16} />
                </button>
                <button
                  type="button"
                  disabled={busy || !!editing}
                  title={tr("Export")}
                  aria-label={message("Export {0}", item.name)}
                  onClick={() => void prepareExport(item)}
                >
                  <Download aria-hidden="true" size={16} />
                </button>
              </div>
            </article>
          );
        })}
      </div>

      {editing && (
        <div
          className="theme-editor"
          data-basic={mode === "basic" || undefined}
          aria-label={message("Edit {0}", editing.name)}
        >
          <div className="theme-editor-heading">
            <label>
              <span>{tr("Theme name")}</span>
              <input
                ref={nameRef}
                value={draftName}
                onChange={(event) => setDraftName(event.target.value)}
              />
            </label>
            <div className="theme-editor-actions">
              <span className="theme-editor-state" role="status">
                {dirty ? tr("Unsaved changes") : null}
              </span>
              <button type="button" disabled={busy} onClick={closeEditor}>
                <X aria-hidden="true" size={16} /> {tr("Close")}
              </button>
              <button
                type="button"
                disabled={busy}
                onClick={() => setConfirmingDelete(true)}
              >
                <Trash2 aria-hidden="true" size={16} /> {tr("Delete")}
              </button>
              <button
                className="primary-action"
                type="button"
                disabled={busy || !draftName.trim() || !dirty}
                onClick={() => void save()}
              >
                <Save aria-hidden="true" size={16} /> {tr("Save")}
              </button>
            </div>
          </div>

          <div className="theme-editor-toolbar">
            <SegmentedControl
              ariaLabel={tr("Editor mode")}
              className="segmented-control"
              value={mode}
              onChange={setMode}
              options={[
                { label: tr("Basic"), value: "basic" },
                { label: tr("Advanced"), value: "advanced" },
              ]}
            />
            <label className="theme-token-search">
              <Search aria-hidden="true" size={16} />
              <span className="sr-only">{tr("Search theme tokens")}</span>
              <input
                value={query}
                onChange={(event) => setQuery(event.target.value)}
                placeholder={tr("Search tokens")}
              />
            </label>
            <button
              type="button"
              disabled={Object.keys(draftTokens).length === 0}
              onClick={() => setConfirmingReset(true)}
            >
              <RotateCcw aria-hidden="true" size={16} />{" "}
              {tr("Reset all to base")}
            </button>
          </div>

          <div className="theme-live" style={previewStyle(previewTokens)}>
            <ScenePreview
              tokens={previewTokens}
              art={editing.pixelArt}
              interactive
            >
              <div className="theme-live-sample" aria-hidden="true">
                <div>
                  <small>{tr("Now playing")}</small>
                  <strong>Signal Bloom</strong>
                  <span>Northbound</span>
                </div>
                <div>
                  <small>{tr("Lyrics")}</small>
                  <strong>Afterimage</strong>
                  <span>Low Tide</span>
                </div>
                <div>
                  <SkipBack size={16} />
                  <Play size={30} fill="currentColor" />
                  <SkipForward size={16} />
                </div>
              </div>
            </ScenePreview>
          </div>
          <details
            className="contrast-status"
            data-warning={contrast.ok === false || undefined}
          >
            <summary>
              {contrast.ok === null
                ? tr("Contrast")
                : contrast.ok
                  ? tr("Contrast AA")
                  : tr("Contrast warning")}
            </summary>
            <span>{contrast.message}</span>
          </details>
          <div className="theme-token-sections">
            {sections.length === 0 && (
              <p className="theme-token-empty" role="status">
                {tr("No matching theme tokens.")}
              </p>
            )}
            {sections.map(([category, descriptors]) => (
              <section className="theme-token-section" key={category}>
                <div className="theme-token-section-heading">
                  <h3>{category}</h3>
                  <button
                    type="button"
                    onClick={() => {
                      const next = { ...draftTokens };
                      for (const descriptor of descriptors)
                        delete next[descriptor.id];
                      setDraftTokens(next);
                    }}
                  >
                    {tr("Reset section")}
                  </button>
                </div>
                <div className="theme-token-list">
                  {descriptors.map((descriptor) => (
                    <ThemeTokenControl
                      key={descriptor.id}
                      descriptor={descriptor}
                      value={
                        draftTokens[descriptor.id] ??
                        baseTokens[descriptor.id] ??
                        descriptor.defaultValue
                      }
                      overridden={Object.hasOwn(draftTokens, descriptor.id)}
                      onChange={(value) =>
                        setDraftTokens((current) => ({
                          ...current,
                          [descriptor.id]: value,
                        }))
                      }
                      onReset={() =>
                        setDraftTokens((current) => {
                          const next = { ...current };
                          delete next[descriptor.id];
                          return next;
                        })
                      }
                    />
                  ))}
                </div>
              </section>
            ))}
          </div>
        </div>
      )}

      {duplicateSource && (
        <NameDialog
          title={message("Duplicate {0}", duplicateSource.name)}
          initialName={message("{0} Copy", duplicateSource.name)}
          busy={busy}
          onCancel={() => setDuplicateSource(null)}
          onSave={(name) => void createDuplicate(name)}
        />
      )}
      {importOpen && (
        <JsonDialog
          title={tr("Import Theme")}
          error={error}
          value={importSource}
          busy={busy}
          primaryLabel={tr("Import")}
          onChange={(value) => {
            setError(null);
            setImportSource(value);
          }}
          replace={importReplace}
          onReplace={setImportReplace}
          onCancel={() => {
            setImportOpen(false);
            setError(null);
            setImportReplace(false);
          }}
          onPrimary={() => void importJson()}
        />
      )}
      {exported && (
        <ExportDialog exported={exported} onClose={() => setExported(null)} />
      )}
      {confirmingDelete && editing && (
        <Dialog
          className="small-dialog"
          ariaLabelledBy="delete-theme-title"
          dismissible={!busy}
          onClose={() => setConfirmingDelete(false)}
        >
          <h2 id="delete-theme-title">
            {tr("Delete “")}
            {editing.name}”?
          </h2>
          {error && (
            <p className="inline-error" role="alert">
              {error}
            </p>
          )}
          <DialogActions>
            <button type="button" onClick={() => setConfirmingDelete(false)}>
              {tr("Cancel")}
            </button>
            <Button
              variant="destructive"
              disabled={busy}
              onClick={() => void deleteCurrent()}
            >
              {tr("Delete Theme")}
            </Button>
          </DialogActions>
        </Dialog>
      )}
      {confirmingDiscard && (
        <Dialog
          className="small-dialog"
          ariaLabelledBy="discard-theme-title"
          onClose={() => setConfirmingDiscard(false)}
        >
          <h2 id="discard-theme-title">{tr("Discard unsaved changes?")}</h2>
          <DialogActions>
            <button type="button" onClick={() => setConfirmingDiscard(false)}>
              {tr("Keep editing")}
            </button>
            <button
              type="button"
              onClick={() => {
                setConfirmingDiscard(false);
                setEditing(null);
              }}
            >
              {tr("Discard changes")}
            </button>
          </DialogActions>
        </Dialog>
      )}
      {confirmingReset && (
        <Dialog
          className="small-dialog"
          ariaLabelledBy="reset-theme-title"
          onClose={() => setConfirmingReset(false)}
        >
          <h2 id="reset-theme-title">{tr("Reset all tokens?")}</h2>
          <p>
            {tr("All overrides in this draft will return to the base Theme.")}
          </p>
          <DialogActions>
            <button type="button" onClick={() => setConfirmingReset(false)}>
              {tr("Cancel")}
            </button>
            <button
              type="button"
              onClick={() => {
                setDraftTokens({});
                setConfirmingReset(false);
              }}
            >
              {tr("Reset all")}
            </button>
          </DialogActions>
        </Dialog>
      )}
    </section>
  );
}

function sameTokenMap(
  first: Record<string, ThemeTokenValue>,
  second: Record<string, ThemeTokenValue>,
) {
  const firstKeys = Object.keys(first);
  const secondKeys = Object.keys(second);
  return (
    firstKeys.length === secondKeys.length &&
    firstKeys.every((key) => first[key] === second[key])
  );
}

function ThemeTokenControl({
  descriptor,
  value,
  overridden,
  onChange,
  onReset,
}: {
  descriptor: ThemeTokenDescriptor;
  value: ThemeTokenValue;
  overridden: boolean;
  onChange: (value: ThemeTokenValue) => void;
  onReset: () => void;
}) {
  const id = `theme-token-${descriptor.id.replaceAll(".", "-")}`;
  return (
    <div className="theme-token-row" data-overridden={overridden || undefined}>
      <label htmlFor={id}>
        <strong>{descriptor.label}</strong>
        <code>{descriptor.id}</code>
      </label>
      <div className="theme-token-input">
        {descriptor.kind === "color" &&
          typeof value === "string" &&
          isHexColor(value) && (
            <input
              aria-label={message("{0} color picker", descriptor.label)}
              type="color"
              value={value.slice(0, 7)}
              onChange={(event) => onChange(event.target.value)}
            />
          )}
        {descriptor.kind === "number" && typeof value === "number" ? (
          <>
            <RangeInput
              id={id}
              min={descriptor.minimum ?? undefined}
              max={descriptor.maximum ?? undefined}
              step={numberStep(descriptor)}
              value={value}
              onChange={(event) => onChange(event.target.valueAsNumber)}
            />
            <input
              aria-label={message("{0} value", descriptor.label)}
              className="theme-number-input"
              type="number"
              min={descriptor.minimum ?? undefined}
              max={descriptor.maximum ?? undefined}
              step={numberStep(descriptor)}
              value={value}
              onChange={(event) => {
                if (Number.isFinite(event.target.valueAsNumber))
                  onChange(event.target.valueAsNumber);
              }}
            />
          </>
        ) : descriptor.id === "effects.pixelPalette" ||
          descriptor.id === "effects.scene" ||
          descriptor.id === "effects.corner" ? (
          <select
            id={id}
            value={String(value)}
            onChange={(event) => onChange(event.target.value)}
          >
            {(descriptor.id === "effects.pixelPalette"
              ? ["none", "night", "dusk"]
              : descriptor.id === "effects.scene"
                ? ["none", "ink"]
                : ["left", "right"]
            ).map((key) => (
              <option key={key} value={key}>
                {tr(key[0].toUpperCase() + key.slice(1))}
              </option>
            ))}
          </select>
        ) : descriptor.kind === "boolean" ? (
          <Checkbox
            id={id}
            checked={value === true}
            onChange={(event) => onChange(event.target.checked)}
          >
            {tr("Enabled")}
          </Checkbox>
        ) : (
          <input
            id={id}
            value={typeof value === "string" ? value : ""}
            onChange={(event) => onChange(event.target.value)}
          />
        )}
        <button
          type="button"
          disabled={!overridden}
          aria-label={message("Reset {0}", descriptor.label)}
          onClick={onReset}
        >
          <RotateCcw aria-hidden="true" size={14} />
        </button>
      </div>
    </div>
  );
}

function NameDialog({
  title,
  initialName,
  busy,
  onCancel,
  onSave,
}: {
  title: string;
  initialName: string;
  busy: boolean;
  onCancel: () => void;
  onSave: (name: string) => void;
}) {
  const [name, setName] = useState(initialName);
  return (
    <Dialog
      className="small-dialog"
      ariaLabel={title}
      dismissible={!busy}
      onClose={onCancel}
    >
      <form
        className="ui-dialog-form"
        onSubmit={(event) => {
          event.preventDefault();
          if (name.trim()) onSave(name.trim());
        }}
      >
        <h2>{title}</h2>
        <label>
          {tr("Name")}
          <input
            autoFocus
            value={name}
            onChange={(event) => setName(event.target.value)}
          />
        </label>
        <DialogActions>
          <button type="button" onClick={onCancel}>
            {tr("Cancel")}
          </button>
          <button
            type="submit"
            className="primary-action"
            disabled={busy || !name.trim()}
          >
            {tr("Create Theme")}
          </button>
        </DialogActions>
      </form>
    </Dialog>
  );
}

function JsonDialog({
  title,
  error,
  value,
  busy,
  primaryLabel,
  onChange,
  replace,
  onReplace,
  onCancel,
  onPrimary,
}: {
  title: string;
  error: string | null;
  value: string;
  busy: boolean;
  primaryLabel: string;
  onChange: (value: string) => void;
  replace: boolean;
  onReplace: (replace: boolean) => void;
  onCancel: () => void;
  onPrimary: () => void;
}) {
  const [reading, setReading] = useState(false);
  const [problem, setProblem] = useState(false);
  const [filename, setFilename] = useState("");
  async function load(file: File) {
    setReading(true);
    setProblem(false);
    setFilename("");
    onChange("");
    try {
      onChange(await readThemeFile(file));
      setFilename(file.name);
    } catch {
      setProblem(true);
    } finally {
      setReading(false);
    }
  }
  return (
    <Dialog
      className="small-dialog json-dialog"
      ariaLabel={title}
      dismissible={!busy && !reading}
      onClose={onCancel}
    >
      <h2>{title}</h2>
      <div className="dialog-fields">
        <label className="file-input-action">
          <FileUp aria-hidden="true" size={16} /> {tr("Choose theme file")}
          <input
            type="file"
            accept=".basis-theme,application/json,.json"
            disabled={busy || reading}
            onChange={(event) => {
              const file = event.target.files?.[0];
              event.target.value = "";
              if (file) void load(file);
            }}
          />
        </label>
        {(error || problem) && (
          <p role="alert" className="inline-error">
            {error ||
              tr(
                "Could not read this theme. Choose a supported .basis-theme or JSON file.",
              )}
          </p>
        )}
        {filename ? (
          <div className="theme-file-selection">
            <strong role="status">{filename}</strong>
            <button
              type="button"
              disabled={busy}
              onClick={() => setFilename("")}
            >
              {tr("Edit JSON")}
            </button>
          </div>
        ) : (
          <textarea
            autoFocus
            disabled={busy || reading}
            aria-label={tr("Theme JSON")}
            placeholder={tr("Paste theme JSON")}
            spellCheck={false}
            value={value}
            onChange={(event) => {
              setProblem(false);
              onChange(event.target.value);
            }}
          />
        )}
        <Checkbox
          className="import-replace-option"
          checked={replace}
          onChange={(event) => onReplace(event.target.checked)}
        >
          {tr("Replace a custom Theme with the same ID")}
        </Checkbox>
      </div>
      <DialogActions>
        <button type="button" disabled={reading || busy} onClick={onCancel}>
          {tr("Cancel")}
        </button>
        <button
          type="button"
          className="primary-action"
          disabled={busy || reading || !value.trim()}
          onClick={onPrimary}
        >
          {primaryLabel}
        </button>
      </DialogActions>
    </Dialog>
  );
}

function ExportDialog({
  exported,
  onClose,
}: {
  exported: { name: string; source: string };
  onClose: () => void;
}) {
  const [failure, setFailure] = useState(false);
  async function download(asPackage: boolean) {
    try {
      setFailure(false);
      const blob = asPackage
        ? new Blob([new Uint8Array(await packTheme(exported.source))], {
            type: "application/octet-stream",
          })
        : new Blob([exported.source], { type: "application/json" });
      const url = URL.createObjectURL(blob);
      const anchor = document.createElement("a");
      anchor.href = url;
      anchor.download =
        safeFilename(exported.name) +
        (asPackage ? ".basis-theme" : ".basis-theme.json");
      anchor.click();
      window.setTimeout(() => URL.revokeObjectURL(url), 1000);
    } catch {
      setFailure(true);
    }
  }
  return (
    <Dialog
      className="small-dialog json-dialog"
      ariaLabel={message("Export {0}", exported.name)}
      onClose={onClose}
    >
      <h2>
        {tr("Export")} {exported.name}
      </h2>
      <textarea
        aria-label={tr("Export")}
        readOnly
        spellCheck={false}
        value={exported.source}
      />
      <DialogActions>
        <button
          type="button"
          onClick={() => void navigator.clipboard.writeText(exported.source)}
        >
          <Copy aria-hidden="true" size={15} /> {tr("Copy")}
        </button>
        {failure && (
          <span role="alert">{tr("Could not export this theme.")}</span>
        )}
        <button type="button" onClick={() => void download(false)}>
          <Download aria-hidden="true" size={15} /> {tr("Download JSON")}
        </button>
        <button
          type="button"
          className="primary-action"
          onClick={() => void download(true)}
        >
          <Download aria-hidden="true" size={15} /> {tr("Download package")}
        </button>
        <button type="button" onClick={onClose}>
          {tr("Close")}
        </button>
      </DialogActions>
    </Dialog>
  );
}

function previewStyle(tokens?: Record<string, ThemeTokenValue>) {
  return {
    "--theme-preview-canvas": colorToken(
      tokens,
      "color.background.canvas",
      "transparent",
    ),
    "--theme-preview-on-accent": colorToken(
      tokens,
      "color.accent.onAccent",
      "currentColor",
    ),
    "--theme-preview-surface": colorToken(
      tokens,
      "color.background.surface",
      "transparent",
    ),
    "--theme-preview-accent": colorToken(
      tokens,
      "color.accent.primary",
      "currentColor",
    ),
    "--theme-preview-text": colorToken(
      tokens,
      "color.text.primary",
      "currentColor",
    ),
    "--theme-preview-lyrics-active": colorToken(
      tokens,
      "color.lyrics.active",
      "currentColor",
    ),
    "--theme-preview-lyrics-past": colorToken(
      tokens,
      "color.lyrics.past",
      "currentColor",
    ),
    "--theme-preview-lyrics-upcoming": colorToken(
      tokens,
      "color.lyrics.upcoming",
      "currentColor",
    ),
    "--theme-preview-lyrics-opacity": numberToken(
      tokens,
      "component.lyrics.inactiveOpacity",
      1,
    ),
    "--theme-preview-lyrics-scale": numberToken(
      tokens,
      "component.lyrics.activeScale",
      1,
    ),
    "--theme-preview-radius": `${numberToken(tokens, "shape.radius.surface", 0)}px`,
    "--theme-preview-elevation": textToken(tokens, "elevation.surface", "none"),
  } as React.CSSProperties;
}

function colorToken(
  tokens: Record<string, ThemeTokenValue> | undefined,
  id: string,
  fallback: string,
) {
  return textToken(tokens, id, fallback);
}

function textToken(
  tokens: Record<string, ThemeTokenValue> | undefined,
  id: string,
  fallback: string,
) {
  const value = tokens?.[id];
  return typeof value === "string" ? value : fallback;
}

function numberToken(
  tokens: Record<string, ThemeTokenValue> | undefined,
  id: string,
  fallback: number,
) {
  const value = tokens?.[id];
  return typeof value === "number" ? value : fallback;
}

export function contrastReport(tokens: Record<string, ThemeTokenValue>) {
  const canvas = textToken(tokens, "color.background.canvas", "");
  const text = textToken(tokens, "color.text.primary", "");
  const accent = textToken(tokens, "color.accent.primary", "");
  const onAccent = textToken(tokens, "color.accent.onAccent", "");
  const body = hexContrast(canvas, text);
  const control = hexContrast(accent, onAccent);
  const inactiveOpacity = numberToken(
    tokens,
    "component.lyrics.inactiveOpacity",
    0.62,
  );
  const lyricActive = hexContrast(
    canvas,
    textToken(tokens, "color.lyrics.active", ""),
  );
  const lyricPast = effectiveHexContrast(
    textToken(tokens, "color.lyrics.past", ""),
    canvas,
    inactiveOpacity,
  );
  const lyricUpcoming = effectiveHexContrast(
    textToken(tokens, "color.lyrics.upcoming", ""),
    canvas,
    inactiveOpacity,
  );
  const lyricTranslation = hexContrast(
    canvas,
    textToken(tokens, "color.lyrics.translation", ""),
  );
  const values = [
    body,
    control,
    lyricActive,
    lyricPast,
    lyricUpcoming,
    lyricTranslation,
  ];
  if (values.some((value) => value === null)) {
    return {
      ok: null,
      message: tr(
        "OKLCH contrast is checked again by the Theme Engine when saved.",
      ),
    };
  }
  const [safeBody, safeControl, active, past, upcoming, translation] =
    values as number[];
  const ok = values.every((value) => value !== null && value >= 4.5);
  return {
    ok,
    message:
      message(
        "Text {0}:1 · Accent {1}:1 · Lyrics active {2}:1, past {3}:1, upcoming {4}:1, translation {5}:1",
        ...[safeBody, safeControl, active, past, upcoming, translation].map(
          (x) => x.toFixed(2),
        ),
      ) + (ok ? "" : tr(" — target 4.5:1")),
  };
}

function effectiveHexContrast(
  foreground: string,
  background: string,
  opacity: number,
) {
  const front = hexChannels(foreground);
  const back = hexChannels(background);
  if (!front || !back) return null;
  const alpha = Math.max(0, Math.min(1, opacity));
  const mixed = front.map((channel, index) =>
    Math.round(channel * alpha + back[index] * (1 - alpha)),
  );
  return contrastFromChannels(mixed, back);
}

function hexContrast(first: string, second: string) {
  const a = luminance(first);
  const b = luminance(second);
  if (a === null || b === null) return null;
  return (Math.max(a, b) + 0.05) / (Math.min(a, b) + 0.05);
}

function luminance(value: string) {
  const channels = hexChannels(value);
  if (!channels) return null;
  return luminanceFromChannels(channels);
}

function hexChannels(value: string) {
  if (!/^#[0-9a-f]{6}$/i.test(value)) return null;
  return [1, 3, 5].map((start) =>
    Number.parseInt(value.slice(start, start + 2), 16),
  );
}

function contrastFromChannels(first: number[], second: number[]) {
  const a = luminanceFromChannels(first);
  const b = luminanceFromChannels(second);
  return (Math.max(a, b) + 0.05) / (Math.min(a, b) + 0.05);
}

function luminanceFromChannels(channels: number[]) {
  const normalized = channels.map((channel) => channel / 255);
  const [red, green, blue] = normalized.map((channel) =>
    channel <= 0.04045 ? channel / 12.92 : ((channel + 0.055) / 1.055) ** 2.4,
  );
  return 0.2126 * red + 0.7152 * green + 0.0722 * blue;
}

function isHexColor(value: string) {
  return /^#[0-9a-f]{6}(?:[0-9a-f]{2})?$/i.test(value);
}

function numberStep(descriptor: ThemeTokenDescriptor) {
  const span = (descriptor.maximum ?? 1) - (descriptor.minimum ?? 0);
  return span <= 2 ? 0.01 : span <= 20 ? 0.1 : 1;
}

function safeFilename(name: string) {
  return (
    name
      .trim()
      .replace(/[^a-z0-9_-]+/gi, "-")
      .replace(/^-|-$/g, "") || "basis-theme"
  );
}

function messageFor(cause: unknown) {
  return cause instanceof Error
    ? cause.message
    : tr("The Theme operation could not be completed.");
}

function LanguagePicker({ dirty, busy }: { dirty: boolean; busy: boolean }) {
  const [failed, setFailed] = useState(false);
  return (
    <div className="settings-section-heading language-picker">
      <label htmlFor="basis-language">{tr("Language")}</label>
      <select
        id="basis-language"
        value={preferredLanguage()}
        disabled={dirty || busy}
        aria-describedby={dirty ? "language-theme-edits" : undefined}
        onChange={(e) => {
          try {
            chooseLanguage(e.currentTarget.value as Language);
          } catch {
            setFailed(true);
          }
        }}
      >
        <option value="system">{tr("System")}</option>
        <option value="en" lang="en">
          English
        </option>
        <option value="pt-BR" lang="pt-BR">
          Português (Brasil)
        </option>
      </select>
      {dirty && (
        <span id="language-theme-edits">
          {tr("Save or discard theme edits first.")}
        </span>
      )}
      {failed && <span role="alert">{tr("Could not save language.")}</span>}
    </div>
  );
}
