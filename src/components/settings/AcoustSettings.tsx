import { ExternalLink, KeyRound } from "lucide-react";
import { useState } from "react";
import { acousticApi } from "../../lib/tauri";
import type { AcoustAction } from "../../lib/bindings";
import { tr } from "../../lib/i18n";
import { Button, TextInput } from "../ui";

export function AcoustSettings() {
  const [open, setOpen] = useState(false);
  const [saved, setSaved] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [editing, setEditing] = useState(false);
  const [notice, setNotice] = useState("");
  async function act(action: AcoustAction) {
    if (busy) return;
    setBusy(true);
    setError("");
    setNotice("");
    try {
      const configured = await acousticApi.settings(action);
      if (action.action === "applicationPage" || action.action === "userPage")
        return;
      setSaved(configured);
      setEditing(!configured);
      setOpen(action.action === "status");
      if (action.action === "save") setNotice(tr("Keys saved"));
      if (action.action === "remove") setNotice(tr("Keys removed"));
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  }
  return (
    <div className="connection">
      <div className="metadata-tools">
        <strong>AcoustID</strong>
        {notice && <span role="status">{notice}</span>}
        <Button
          disabled={busy}
          aria-expanded={open}
          onClick={() => {
            if (open) {
              setError("");
              setOpen(false);
            } else void act({ action: "status" });
          }}
        >
          {!open && <KeyRound size={16} aria-hidden />}
          {open ? tr("Close") : tr("API keys")}
        </Button>
      </div>
      {open &&
        (editing ? (
          <form
            autoComplete="off"
            className="metadata-tools acoust-keys"
            onSubmit={(e) => {
              e.preventDefault();
              const data = new FormData(e.currentTarget);
              void act({
                action: "save",
                client: String(data.get("client") ?? "").trim(),
                user: String(data.get("user") ?? "").trim(),
              });
            }}
          >
            <label>
              {tr("Application key")}
              <TextInput
                required
                type="password"
                name="client"
                maxLength={128}
                autoComplete="off"
              />
            </label>
            <label>
              {tr("User key")}
              <TextInput
                required
                type="password"
                name="user"
                maxLength={128}
                autoComplete="off"
              />
            </label>
            <Button type="submit" variant="primary" disabled={busy}>
              {tr("Save")}
            </Button>
            <div className="metadata-tools">
              <Button
                variant="text"
                size="compact"
                disabled={busy}
                onClick={() => void act({ action: "applicationPage" })}
              >
                <ExternalLink size={14} aria-hidden />
                {tr("Register application")}
              </Button>
              <Button
                variant="text"
                size="compact"
                disabled={busy}
                onClick={() => void act({ action: "userPage" })}
              >
                <ExternalLink size={14} aria-hidden />
                {tr("Get user key")}
              </Button>
            </div>
          </form>
        ) : (
          saved && (
            <div className="metadata-tools">
              <Button disabled={busy} onClick={() => setEditing(true)}>
                {tr("Replace keys")}
              </Button>
              <Button
                disabled={busy}
                variant="text"
                onClick={() => void act({ action: "remove" })}
              >
                {tr("Remove keys")}
              </Button>
            </div>
          )
        ))}
      {error && (
        <p className="inline-error" role="alert">
          {error}
        </p>
      )}
    </div>
  );
}
