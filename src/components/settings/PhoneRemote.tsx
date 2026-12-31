import { useEffect, useRef, useState } from "react";
import { QrCode, RefreshCw, Smartphone } from "lucide-react";
import { tr, message } from "../../lib/i18n";
import type { RemoteAction, RemoteStatus } from "../../lib/bindings";
import { phoneRemote } from "../../lib/tauri";
import { Button, SelectInput } from "../ui";

function Code({ rows }: { rows: string[] }) {
  const size = rows.length + 8;
  const path = rows
    .flatMap((row, y) =>
      [...row].map((v, x) =>
        v === "1" ? "M" + (x + 4) + " " + (y + 4) + "h1v1h-1Z" : "",
      ),
    )
    .join("");
  return (
    <svg
      width="196"
      height="196"
      viewBox={"0 0 " + size + " " + size}
      role="img"
      aria-label={tr("Scan with your phone")}
      shapeRendering="crispEdges"
    >
      <rect width={size} height={size} fill="white" />
      <path d={path} fill="black" />
    </svg>
  );
}

export function PhoneRemote() {
  const [state, set] = useState<RemoteStatus>();
  const [address, select] = useState("");
  const [busy, working] = useState(false);
  const [error, fail] = useState("");
  const seq = useRef(0);
  useEffect(() => {
    const id = ++seq.current;
    phoneRemote({ action: "status" })
      .then((s) => {
        if (id === seq.current) set(s);
      })
      .catch(() => {
        if (id === seq.current) fail("Phone remote unavailable");
      });
    return () => {
      seq.current++;
    };
  }, []);
  useEffect(() => {
    if (!state?.url || busy) return;
    const id = seq.current;
    const refresh = setTimeout(
      () =>
        void phoneRemote({ action: "status" })
          .then((s) => {
            if (id === seq.current) set(s);
          })
          .catch(() => {
            if (id === seq.current) fail("Phone remote unavailable");
          }),
      state.pending || state.qr ? 1200 : 15000,
    );
    return () => clearTimeout(refresh);
  }, [state, busy]);
  async function act(request: RemoteAction) {
    const id = ++seq.current;
    working(true);
    fail("");
    try {
      const next = await phoneRemote(request);
      if (id === seq.current) set(next);
    } catch (e) {
      fail(e instanceof Error ? e.message : String(e));
    } finally {
      working(false);
    }
  }
  const choices = state?.addresses ?? [];
  const selected = choices.includes(address) ? address : choices[0];
  const pending = state?.pending;
  return (
    <div className="connection phone-remote">
      <div className="metadata-tools">
        <strong>{tr("Phone remote")}</strong>
        {state?.url ? (
          <Button disabled={busy} onClick={() => void act({ action: "stop" })}>
            {tr("Stop remote")}
          </Button>
        ) : selected ? (
          <>
            <SelectInput
              aria-label={tr("Local address")}
              disabled={busy}
              value={selected}
              onChange={(e) => select(e.target.value)}
            >
              {choices.map((ip) => (
                <option key={ip}>{ip}</option>
              ))}
            </SelectInput>
            <Button
              disabled={busy}
              onClick={() => void act({ action: "start", address: selected })}
            >
              <Smartphone size={16} aria-hidden />
              {tr("Start remote")}
            </Button>
          </>
        ) : state || error ? (
          <Button
            disabled={busy}
            onClick={() => void act({ action: "status" })}
          >
            <RefreshCw size={16} aria-hidden />
            {tr("Refresh")}
          </Button>
        ) : null}
      </div>
      {error && <p role="alert">{tr(error)}</p>}
      {!error && state && !state.url && !selected && (
        <p role="status">{tr("No private network found")}</p>
      )}
      {state?.url && (
        <>
          {pending ? (
            <div
              className="metadata-tools"
              role="group"
              aria-label={tr("Confirm pairing")}
            >
              <span role="status">
                {message("Does your phone show {0}?", pending.code ?? "")} ·{" "}
                {pending.address}
              </span>
              <Button
                disabled={busy}
                variant="primary"
                onClick={() => void act({ action: "accept", id: pending.id })}
              >
                {tr("Pair")}
              </Button>
              <Button
                disabled={busy}
                onClick={() => void act({ action: "cancel" })}
              >
                {tr("Reject")}
              </Button>
            </div>
          ) : state.qr ? (
            <div className="pair-code">
              <Code rows={state.qr} />
              <div>
                <strong>{tr("Scan with your phone")}</strong>
                <p>{state.url}</p>
                <details>
                  <summary>{tr("Certificate fingerprint")}</summary>
                  <code>SHA-256 · {state.fingerprint}</code>
                </details>
                <Button
                  variant="text"
                  disabled={busy}
                  onClick={() => void act({ action: "cancel" })}
                >
                  {tr("Cancel pairing")}
                </Button>
              </div>
            </div>
          ) : (
            state.devices.length < 4 && (
              <Button
                disabled={busy}
                variant="text"
                onClick={() => void act({ action: "invite" })}
              >
                <QrCode size={16} aria-hidden />
                {tr("Pair phone")}
              </Button>
            )
          )}
          {state.devices.map((device) => (
            <div key={device.id} className="metadata-tools">
              <Smartphone size={16} aria-hidden />
              <strong>{device.address}</strong>
              <Button
                disabled={busy}
                aria-label={message("Revoke access for {0}", device.address)}
                onClick={() => void act({ action: "revoke", id: device.id })}
              >
                {tr("Revoke access")}
              </Button>
            </div>
          ))}
        </>
      )}
    </div>
  );
}
