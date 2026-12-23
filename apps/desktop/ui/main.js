// Klien gateway MonClaw v4 untuk UI desktop scaffolding.
// Logika murni di protocol.js; berkas ini hanya DOM + WebSocket.
// Alur: tunggu event connect.challenge -> req connect -> hello-ok.
"use strict";

const $ = (id) => document.getElementById(id);
const P = MonClawProtocol;
const logEl = $("log");
let ws = null;
let nextId = 1;
let connected = false;
const pending = new Map(); // id -> {resolve, reject, timer}
const REQUEST_TIMEOUT_MS = 30000;

function log(baris) {
  logEl.textContent += baris + "\n";
  // Batasi log agar sesi panjang tidak menumbuhkan DOM tanpa batas.
  if (logEl.textContent.length > 100000) {
    logEl.textContent = logEl.textContent.slice(-50000);
  }
  logEl.scrollTop = logEl.scrollHeight;
}

function setStatus(teks, siap) {
  connected = siap;
  $("status").textContent = teks;
  $("health").disabled = !siap;
  $("send").disabled = !siap;
  $("disconnect").disabled = !ws;
}

function tolakSemuaPending(alasan) {
  for (const [, p] of pending) {
    clearTimeout(p.timer);
    p.reject(new Error(alasan));
  }
  pending.clear();
}

function kirimReq(method, params) {
  if (!ws || ws.readyState !== WebSocket.OPEN) {
    return Promise.reject(new Error("belum terhubung"));
  }
  const id = "req-" + nextId++;
  const socket = ws;
  return new Promise((resolve, reject) => {
    const timer = setTimeout(() => {
      pending.delete(id);
      reject(new Error(method + " timeout " + REQUEST_TIMEOUT_MS / 1000 + " dtk"));
    }, REQUEST_TIMEOUT_MS);
    pending.set(id, { resolve, reject, timer });
    socket.send(JSON.stringify({ type: "req", id, method, params }));
  });
}

function platform() {
  const p = (navigator.platform || "").toLowerCase();
  if (p.includes("mac")) return "macos";
  if (p.includes("win")) return "windows";
  return "linux";
}

function putuskan() {
  if (ws) ws.close();
}

$("disconnect").addEventListener("click", putuskan);

$("connect").addEventListener("click", () => {
  let tujuan;
  try {
    tujuan = P.normalizeGatewayUrl($("url").value);
  } catch (e) {
    log("URL tidak valid: " + e.message);
    return;
  }
  if (tujuan.plaintextWarning) {
    log("PERINGATAN: ws:// non-loopback, token/pesan jalan plaintext. Pakai wss:// untuk remote.");
  }
  if (ws) ws.close();
  tolakSemuaPending("koneksi diganti");
  log("menghubungkan ke " + tujuan.url + " ...");
  setStatus("menghubungkan…", false);
  const socket = new WebSocket(tujuan.url);
  ws = socket;
  $("disconnect").disabled = false;

  socket.addEventListener("error", () => {
    if (ws === socket) log("galat WebSocket (gateway jalan? URL benar?)");
  });
  socket.addEventListener("close", (ev) => {
    if (ws !== socket) return; // soket lama yang sudah diganti
    ws = null;
    tolakSemuaPending("koneksi ditutup (kode " + ev.code + ")");
    log("koneksi ditutup (kode " + ev.code + ")");
    setStatus("terputus", false);
  });
  socket.addEventListener("message", (ev) => {
    if (ws !== socket) return;
    let frame;
    try { frame = JSON.parse(ev.data); } catch { log("frame bukan JSON"); return; }
    if (frame.type === "event" && frame.event === "connect.challenge") {
      const params = P.connectParams({
        platform: platform(),
        token: $("token").value || undefined,
      });
      kirimReq("connect", params)
        .then((hello) => {
          log("terhubung: hello-ok protocol=" + hello.protocol +
              " server=" + (hello.server?.version ?? "?") +
              " metode=" + (hello.features?.methods?.length ?? "?"));
          setStatus("terhubung", true);
        })
        .catch((e) => {
          log("connect ditolak: " + e.message);
          setStatus("connect ditolak", false);
        });
    } else if (frame.type === "res") {
      const p = pending.get(frame.id);
      if (!p) return;
      pending.delete(frame.id);
      clearTimeout(p.timer);
      if (frame.ok) p.resolve(frame.payload);
      else p.reject(new Error(P.frameError(frame)));
    } else if (frame.type === "event" && frame.event === "chat") {
      const chat = P.chatEvent(frame.payload);
      if (chat.state === "delta") log("chat delta: " + chat.text);
      else log("chat " + chat.state + ": " + chat.text);
    } else if (frame.type === "event" && frame.event !== "tick") {
      log("event " + frame.event);
    }
  });
});

$("health").addEventListener("click", () => {
  kirimReq("health", {})
    .then((h) => log("health ok=" + h.ok + " durasi=" + (h.durationMs ?? "?") + "ms"))
    .catch((e) => log("health gagal: " + e.message));
});

function kirimPesan() {
  const message = $("message").value.trim();
  if (!message || !connected) return;
  kirimReq("chat.send", P.chatSendParams(
    message, "desktop-" + Date.now() + "-" + nextId))
    .then((r) => log("chat.send diterima runId=" + (r.runId ?? "?")))
    .catch((e) => log("chat.send gagal: " + e.message));
}
$("send").addEventListener("click", kirimPesan);
$("message").addEventListener("keydown", (ev) => {
  if (ev.key === "Enter" && (ev.ctrlKey || ev.metaKey)) kirimPesan();
});
