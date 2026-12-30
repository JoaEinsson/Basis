"use strict";
const $ = (id) => document.getElementById(id);
const pt = navigator.language.toLowerCase().startsWith("pt");
const t = (en, br) => (pt ? br : en);
document.documentElement.lang = pt ? "pt-BR" : "en";
const invite = location.hash.slice(1);
history.replaceState(null, "", "/");
let token = invite || sessionStorage.getItem("basisRemote");
let playing = false,
  timer,
  pending = false,
  busy = false;
const clock = (ms) =>
  Math.floor(ms / 60000) +
  ":" +
  String(Math.floor(ms / 1000) % 60).padStart(2, "0");
function stop() {
  clearTimeout(timer);
  token = null;
  sessionStorage.removeItem("basisRemote");
  sessionStorage.removeItem("basisCode");
  $("controls").hidden = true;
  $("pair").hidden = false;
  $("prompt").textContent = t(
    "Scan a new code in Basis",
    "Escaneie um novo código no Basis",
  );
  $("code").textContent = "";
  $("status").textContent = "";
}
function showCode(code) {
  $("prompt").textContent = t(
    "Confirm this code in Basis",
    "Confirme este código no Basis",
  );
  $("code").textContent = code;
}
function render(data) {
  sessionStorage.removeItem("basisCode");
  $("code").textContent = "";
  $("controls").hidden = false;
  $("pair").hidden = true;
  $("title").textContent = data.available
    ? data.title || "Basis"
    : t("Queue is empty", "Fila vazia");
  $("artist").textContent = data.artist || "";
  playing = data.playing;
  $("toggle").setAttribute(
    "aria-label",
    playing ? t("Pause", "Pausar") : t("Play", "Reproduzir"),
  );
  $("icon").setAttribute(
    "d",
    playing ? "M6 5h3v14H6zM15 5h3v14h-3z" : "M7 4v16l13-8z",
  );
  for (const id of ["toggle", "previous", "next"])
    $(id).disabled = !data.available;
  $("progress").value = Math.min(1, data.position / Math.max(1, data.duration));
  $("position").textContent = clock(data.position);
  $("duration").textContent = clock(data.duration);
  $("mute").textContent = data.muted
    ? t("Muted", "Sem som")
    : data.volume + "%";
  $("mute").setAttribute(
    "aria-label",
    data.muted ? t("Unmute", "Ativar som") : t("Mute", "Silenciar"),
  );
}
async function send(action) {
  if (!token) return stop();
  if (busy) {
    if (action !== "status") pending = action;
    return;
  }
  busy = true;
  clearTimeout(timer);
  try {
    const res = await fetch("/" + action, {
      method: "POST",
      headers: { Authorization: "Bearer " + token },
      credentials: "omit",
      redirect: "error",
      signal: AbortSignal.timeout(6000),
    });
    if (res.status === 403) return stop();
    if (res.status === 202) return;
    if (res.status === 429) {
      if (action !== "status") pending = action;
      return;
    }
    if (!res.ok) throw Error();
    const data = await res.json();
    $("status").textContent = "";
    if (action === "pair") {
      token = data.token;
      sessionStorage.setItem("basisRemote", token);
      sessionStorage.setItem("basisCode", data.code);
      showCode(data.code);
    } else render(data);
  } catch {
    if (action === "pair") return stop();
    $("status").textContent = t(
      "Could not reach Basis",
      "Não foi possível conectar ao Basis",
    );
  } finally {
    busy = false;
    if (token && !document.hidden) {
      const next = pending || "status";
      pending = false;
      timer = setTimeout(() => send(next), next === "status" ? 1500 : 180);
    }
  }
}
for (const [id, en, br] of [
  ["previous", "Previous", "Anterior"],
  ["next", "Next", "Próxima"],
  ["quieter", "Volume down", "Diminuir volume"],
  ["louder", "Volume up", "Aumentar volume"],
  ["mute", "Mute", "Silenciar"],
]) {
  $(id).setAttribute("aria-label", t(en, br));
  $(id).onclick = () => send(id);
}
$("toggle").onclick = () => send(playing ? "pause" : "play");
$("progress").setAttribute(
  "aria-label",
  t("Playback progress", "Progresso da reprodução"),
);
document.addEventListener("visibilitychange", () => {
  if (document.hidden) clearTimeout(timer);
  else send("status");
});
$("prompt").textContent = t("Connecting…", "Conectando…");
const savedCode = sessionStorage.getItem("basisCode");
if (!invite && savedCode) showCode(savedCode);
send(invite ? "pair" : "status");
