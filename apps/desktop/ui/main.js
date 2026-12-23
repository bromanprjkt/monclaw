// Klien gateway MonClaw v4 untuk UI desktop scaffolding.
// Alur sama dengan Control UI: tunggu event connect.challenge,
// kirim req connect, terima hello-ok, lalu req/res + event chat.
"use strict";

const $ = (id) => document.getElementById(id);
const logEl = $("log");
let ws = null;
let nextId = 1;
const pending = new Map();

function log(baris) {
  logEl.textContent += baris + "\n";
  logEl.scrollTop = logEl.scrollHeight;
}

function kirimReq(method, params) {
  const id = "req-" + nextId++;
  ws.send(JSON.stringify({ type: "req", id, method, params }));
  return new Promise((resolve, reject) => pending.set(id, { resolve, reject, method }));
}

function platform() {
  const p = (navigator.platform || "").toLowerCase();
  if (p.includes("mac")) return "macos";
  if (p.includes("win")) return "windows";
  return "linux";
}

$("connect").addEventListener("click", () => {
  const url = $("url").value.trim();
  if (ws) ws.close();
  pending.clear();
  log("menghubungkan ke " + url + " ...");
  ws = new WebSocket(url);
  ws.addEventListener("error", () => log("galat WebSocket (gateway jalan? URL benar?)"));
  ws.addEventListener("close", (ev) => {
    log("koneksi ditutup (kode " + ev.code + ")");
    $("health").disabled = true;
    $("send").disabled = true;
  });
  ws.addEventListener("message", (ev) => {
    let frame;
    try { frame = JSON.parse(ev.data); } catch { log("frame bukan JSON"); return; }
    if (frame.type === "event" && frame.event === "connect.challenge") {
      const params = {
        minProtocol: 4,
        maxProtocol: 4,
        client: { id: "monclaw-desktop", version: "0.1.0", platform: platform(), mode: "ui" },
        role: "operator",
        scopes: ["operator.read", "operator.write", "operator.sessions.read", "operator.sessions.write"],
        caps: [],
        commands: [],
        permissions: {},
      };
      const token = $("token").value;
      if (token) params.auth = { token };
      kirimReq("connect", params)
        .then((hello) => {
          log("terhubung: hello-ok protocol=" + hello.protocol +
              " metode=" + (hello.features?.methods?.length ?? "?"));
          $("health").disabled = false;
          $("send").disabled = false;
        })
        .catch((e) => log("connect ditolak: " + e.message));
    } else if (frame.type === "res") {
      const p = pending.get(frame.id);
      if (!p) return;
      pending.delete(frame.id);
      if (frame.ok) p.resolve(frame.payload);
      else p.reject(new Error((frame.error?.message || "error gateway") +
        (frame.error?.details?.code ? " [" + frame.error.details.code + "]" : "")));
    } else if (frame.type === "event" && frame.event === "chat") {
      const teks = frame.payload?.message?.content?.[0]?.text || frame.payload?.deltaText || "";
      log("chat " + (frame.payload?.state || "?") + ": " + teks);
    } else if (frame.type === "event") {
      log("event " + frame.event);
    }
  });
});

$("health").addEventListener("click", () => {
  kirimReq("health", {})
    .then((h) => log("health: " + JSON.stringify(h)))
    .catch((e) => log("health gagal: " + e.message));
});

$("send").addEventListener("click", () => {
  const message = $("message").value.trim();
  if (!message) return;
  kirimReq("chat.send", {
    sessionKey: "agent:main:main",
    message,
    idempotencyKey: "desktop-" + Date.now() + "-" + nextId,
  })
    .then((r) => log("chat.send diterima: " + JSON.stringify(r)))
    .catch((e) => log("chat.send gagal: " + e.message));
});
