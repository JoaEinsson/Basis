import { RefreshCw, Trash2, Plug, RotateCw, ExternalLink } from "lucide-react";
import { tr, message } from "../../lib/i18n";
import { useCallback, useEffect, useRef, useState } from "react";
import type {
  IntegrationAction,
  IntegrationStatus,
  Service,
  Sharing,
} from "../../lib/bindings";
import { integrationAction } from "../../lib/tauri";
import { AcoustSettings } from "./AcoustSettings";
import { PhoneRemote } from "./PhoneRemote";
import {
  ActionMenu,
  Dialog,
  DialogActions,
  Button,
  TextInput,
  Toggle,
  TextArea,
} from "../ui";
const names: Record<Service, string> = {
  lastFm: "Last.fm",
  listenBrainz: "ListenBrainz",
  discord: "Discord",
};
export type ExclusionDraft = { artists?: string; folders?: string };
export function Connections({
  draft,
  onDraft,
}: { draft?: ExclusionDraft; onDraft?: (next: ExclusionDraft) => void } = {}) {
  const [status, set] = useState<IntegrationStatus>();
  const [error, setError] = useState("");
  const [confirmClear, setConfirmClear] = useState(false);
  const [busy, setBusy] = useState(false);
  const [service, choose] = useState<Service>();
  useEffect(() => {
    let alive = true;
    integrationAction({ action: "status" })
      .then((s) => {
        if (alive) set(s);
      })
      .catch((e) => {
        if (alive) setError(tr(e instanceof Error ? e.message : String(e)));
      });
    return () => {
      alive = false;
    };
  }, []);
  const inFlight = useRef(false);
  const act = useCallback(async (input: IntegrationAction) => {
    if (inFlight.current) return;
    inFlight.current = true;
    setBusy(true);
    setError("");
    try {
      set(await integrationAction(input));
      if (input.action !== "createKey") choose(undefined);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      inFlight.current = false;
      setBusy(false);
    }
  }, []);
  useEffect(() => {
    if (!status?.authorizing) return;
    const finish = () => void act({ action: "finish" });
    window.addEventListener("focus", finish);
    return () => window.removeEventListener("focus", finish);
  }, [status?.authorizing, act]);
  function configure(patch: Partial<Sharing>) {
    if (status)
      void act({
        action: "configure",
        sharing: { ...status.sharing, ...patch },
      });
  }
  return (
    <section className="settings-section connections">
      {error && <p role="alert">{error}</p>}
      {status && (
        <>
          <Toggle
            checked={status.sharing.private}
            disabled={busy}
            onChange={(e) => configure({ private: e.target.checked })}
          >
            {tr("Private listening")}
          </Toggle>
          <div>
            {(Object.keys(names) as Service[])
              .sort((a, b) => Number(!!status[b]) - Number(!!status[a]))
              .map((s) => (
                <div
                  key={s}
                  className="connection"
                  data-connected={!!status[s] || undefined}
                >
                  <div className="metadata-tools">
                    <strong>{names[s]}</strong>
                    {status[s] ? (
                      <>
                        {s !== "discord" && (
                          <Button
                            variant="text"
                            disabled={busy}
                            onClick={() =>
                              void act({ action: "profile", service: s })
                            }
                          >
                            {status[s]}
                          </Button>
                        )}
                        <Button
                          disabled={busy}
                          onClick={() =>
                            void act({ action: "disconnect", service: s })
                          }
                        >
                          {tr("Disconnect")}
                        </Button>
                      </>
                    ) : s === "lastFm" && status.authorizing ? (
                      <>
                        <Button
                          disabled={busy}
                          onClick={() => void act({ action: "finish" })}
                        >
                          {tr("Finish authorization")}
                        </Button>
                        <Button
                          variant="text"
                          disabled={busy}
                          onClick={() => void act({ action: "reopen" })}
                        >
                          <ExternalLink size={15} aria-hidden />
                          {tr("Reopen browser")}
                        </Button>
                        <Button
                          disabled={busy}
                          onClick={() => void act({ action: "cancel" })}
                        >
                          {tr("Cancel")}
                        </Button>
                      </>
                    ) : (
                      <Button
                        disabled={busy}
                        onClick={() => choose(service === s ? undefined : s)}
                      >
                        {service !== s && <Plug size={16} aria-hidden />}
                        {service === s ? tr("Cancel") : tr("Connect")}
                      </Button>
                    )}
                  </div>
                  {service === s && (
                    <form
                      autoComplete="off"
                      className="metadata-tools"
                      onSubmit={(e) => {
                        e.preventDefault();
                        const data = new FormData(e.currentTarget);
                        const field = (k: string) =>
                          String(data.get(k) ?? "").trim();
                        void act(
                          s === "lastFm"
                            ? {
                                action: "begin",
                                key: field("key"),
                                secret: field("secret"),
                              }
                            : s === "listenBrainz"
                              ? {
                                  action: "listenBrainz",
                                  token: field("token"),
                                }
                              : {
                                  action: "discord",
                                  application: field("application"),
                                },
                        );
                        e.currentTarget.reset();
                      }}
                    >
                      {s === "lastFm" ? (
                        <>
                          <label>
                            {tr("API key")}
                            <TextInput
                              name="key"
                              required
                              maxLength={32}
                              type="password"
                            />
                          </label>
                          <label>
                            {tr("Shared secret")}
                            <TextInput
                              name="secret"
                              required
                              maxLength={32}
                              type="password"
                            />
                          </label>
                        </>
                      ) : s === "listenBrainz" ? (
                        <label>
                          {tr("User token")}
                          <TextInput
                            type="password"
                            name="token"
                            required
                            maxLength={128}
                          />
                        </label>
                      ) : (
                        <label>
                          {tr("Application ID")}
                          <TextInput
                            inputMode="numeric"
                            name="application"
                            required
                            maxLength={21}
                          />
                        </label>
                      )}
                      {s === "lastFm" && (
                        <Button
                          type="button"
                          variant="text"
                          disabled={busy}
                          onClick={() => void act({ action: "createKey" })}
                        >
                          <ExternalLink size={15} aria-hidden />
                          {tr("Get API key")}
                        </Button>
                      )}
                      <Button type="submit" variant="primary" disabled={busy}>
                        {s === "lastFm"
                          ? tr("Authorize in browser")
                          : tr("Save")}
                      </Button>
                    </form>
                  )}
                </div>
              ))}
            <AcoustSettings />
            <PhoneRemote />
          </div>
          {status.discord && (
            <>
              <Toggle
                disabled={busy}
                checked={!!status.sharing.discordAlbum}
                onChange={(e) => configure({ discordAlbum: e.target.checked })}
              >
                {tr("Show album on Discord")}
              </Toggle>
              <Toggle
                disabled={busy}
                checked={!!status.sharing.discordProgress}
                onChange={(e) =>
                  configure({ discordProgress: e.target.checked })
                }
              >
                {tr("Show progress on Discord")}
              </Toggle>
            </>
          )}
          {(status.lastFm || status.listenBrainz) && (
            <Toggle
              disabled={busy}
              checked={status.sharing.nowPlaying}
              onChange={(e) => configure({ nowPlaying: e.target.checked })}
            >
              {tr("Share now playing with listening services")}
            </Toggle>
          )}
          {status.lastFm && (
            <Toggle
              disabled={busy}
              checked={status.sharing.mirrorFavorites}
              onChange={(e) => configure({ mirrorFavorites: e.target.checked })}
            >
              {tr("Sync new favorites with Last.fm")}
            </Toggle>
          )}
          <details className="metadata-lookup">
            <summary>{tr("Exclusions")}</summary>
            <form
              onSubmit={(e) => {
                e.preventDefault();
                const data = new FormData(e.currentTarget);
                const lines = (k: string) =>
                  String(data.get(k) ?? "")
                    .split("\n")
                    .map((v) => v.trim())
                    .filter(Boolean);
                configure({
                  excludedArtists: lines("artists"),
                  excludedFolders: lines("folders"),
                });
              }}
            >
              <div className="metadata-fields">
                <label>
                  {tr("Artists · one per line")}
                  <TextArea
                    name="artists"
                    defaultValue={
                      draft?.artists ??
                      status.sharing.excludedArtists.join("\n")
                    }
                    onChange={(e) =>
                      onDraft?.({ ...draft, artists: e.currentTarget.value })
                    }
                  />
                </label>
                <label>
                  {tr("Library folders · one per line")}
                  <TextArea
                    name="folders"
                    defaultValue={
                      draft?.folders ??
                      status.sharing.excludedFolders.join("\n")
                    }
                    onChange={(e) =>
                      onDraft?.({ ...draft, folders: e.currentTarget.value })
                    }
                  />
                </label>
              </div>
              <Button type="submit" disabled={busy}>
                {tr("Save exclusions")}
              </Button>
            </form>
          </details>
          <div className="metadata-tools pending-controls">
            {status.pending > 0 && (
              <span>
                {status.pending} {tr("pending")}
              </span>
            )}
            <Button
              variant="text"
              disabled={busy}
              onClick={() => void act({ action: "status" })}
            >
              <RefreshCw size={15} aria-hidden />
              {tr("Refresh")}
            </Button>
            {status.pending > 0 && (
              <>
                <Button
                  disabled={busy || status.sharing.private}
                  onClick={() => void act({ action: "retry" })}
                >
                  <RotateCw size={15} aria-hidden />
                  {tr("Retry")}
                </Button>
                <ActionMenu
                  label={tr("Pending actions")}
                  items={[
                    {
                      label: tr("Clear pending listens"),
                      disabled: busy,
                      icon: Trash2,
                      danger: true,
                      run: () => setConfirmClear(true),
                    },
                  ]}
                />
                {confirmClear && (
                  <Dialog
                    className="small-dialog"
                    ariaLabel={tr("Clear pending listens")}
                    onClose={() => setConfirmClear(false)}
                  >
                    <h2>
                      {message(
                        "Discard pending listens ({0})?",
                        status.pending,
                      )}
                    </h2>
                    <p>
                      {tr(
                        "These listens won’t be sent. Your local history stays intact.",
                      )}
                    </p>
                    <DialogActions>
                      <Button
                        variant="text"
                        onClick={() => setConfirmClear(false)}
                      >
                        {tr("Cancel")}
                      </Button>
                      <Button
                        variant="destructive"
                        disabled={busy}
                        onClick={() => {
                          setConfirmClear(false);
                          void act({ action: "clear" });
                        }}
                      >
                        {tr("Clear pending listens")}
                      </Button>
                    </DialogActions>
                  </Dialog>
                )}
              </>
            )}
          </div>
          {status.issue && <p role="status">{tr(status.issue)}</p>}
        </>
      )}
    </section>
  );
}
