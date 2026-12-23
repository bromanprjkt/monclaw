// Logika protokol gateway v4 murni untuk UI desktop (tanpa DOM),
// cerminan apps/shared/monclaw-client. Diuji node --test di
// protocol.test.mjs; dimuat index.html sebelum main.js.
"use strict";

const MonClawProtocol = (() => {
  const PROTOCOL_VERSION = 4;
  const DEFAULT_PORT = 18789;
  const MAIN_SESSION_KEY = "agent:main:main";
  const OPERATOR_SCOPES = [
    "operator.read", "operator.write",
    "operator.sessions.read", "operator.sessions.write",
  ];

  function isLoopbackHost(host) {
    if (host === "localhost" || host === "[::1]") return true;
    const m = /^127\.(\d{1,3})\.(\d{1,3})\.(\d{1,3})$/.exec(host);
    return Boolean(m) && m.slice(1).every((o) => Number(o) <= 255);
  }

  // Terima ws/wss/http/https/tanpa skema; tolak kredensial & query
  // (token tidak boleh jalan di URL). Mengembalikan URL ws ternormalisasi.
  function normalizeGatewayUrl(raw) {
    const teks = String(raw || "").trim();
    if (!teks) throw new Error("URL gateway kosong");
    if (/[\s\u0000-\u001f]/.test(teks)) throw new Error("URL gateway memuat spasi/karakter kontrol");
    let secure = false;
    let rest = teks;
    const skema = /^(wss?|https?):\/\//.exec(teks);
    if (skema) {
      secure = skema[1] === "wss" || skema[1] === "https";
      rest = teks.slice(skema[0].length);
    } else if (teks.includes("://")) {
      throw new Error("skema URL tidak didukung: " + teks);
    }
    if (rest.includes("@")) throw new Error("URL gateway tidak boleh memuat kredensial");
    const slash = rest.indexOf("/");
    const otoritas = slash >= 0 ? rest.slice(0, slash) : rest;
    const path = slash >= 0 ? rest.slice(slash) : "/";
    if (path.includes("?") || path.includes("#")) {
      throw new Error("URL gateway tidak boleh memuat query/fragment");
    }
    let host;
    let port = DEFAULT_PORT;
    if (otoritas.startsWith("[")) {
      const tutup = otoritas.indexOf("]");
      if (tutup < 0) throw new Error("otoritas tidak valid: " + otoritas);
      host = otoritas.slice(0, tutup + 1);
      const sisa = otoritas.slice(tutup + 1);
      if (sisa) {
        if (!/^:\d+$/.test(sisa)) throw new Error("otoritas tidak valid: " + otoritas);
        port = Number(sisa.slice(1));
      }
    } else {
      const titikDua = otoritas.lastIndexOf(":");
      if (titikDua > 0 && /^\d+$/.test(otoritas.slice(titikDua + 1))) {
        host = otoritas.slice(0, titikDua);
        port = Number(otoritas.slice(titikDua + 1));
      } else {
        host = otoritas;
      }
    }
    if (!host) throw new Error("host gateway kosong");
    if (!port || port > 65535) throw new Error("port gateway tidak valid: " + port);
    const hostPolos = host.replace(/^\[|\]$/g, "");
    if (!/^[A-Za-z0-9._:-]+$/.test(hostPolos)) throw new Error("host gateway tidak valid: " + host);
    const loopback = isLoopbackHost(host);
    return {
      url: (secure ? "wss" : "ws") + "://" + host + ":" + port + path,
      secure, host, port, path, loopback,
      plaintextWarning: !secure && !loopback,
    };
  }

  function connectParams({ platform, token, version = "0.1.0" }) {
    const params = {
      minProtocol: PROTOCOL_VERSION,
      maxProtocol: PROTOCOL_VERSION,
      client: { id: "monclaw-desktop", version, platform, mode: "ui" },
      role: "operator",
      scopes: [...OPERATOR_SCOPES],
      caps: [], commands: [], permissions: {},
    };
    if (token) params.auth = { token };
    return params;
  }

  function chatSendParams(message, idempotencyKey) {
    return { sessionKey: MAIN_SESSION_KEY, message, idempotencyKey };
  }

  function backoffMs(attempt, jitterMs = 0) {
    const dasar = 500 * 2 ** Math.min(attempt, 6);
    return Math.min(dasar, 30000) + Math.min(jitterMs, 250);
  }

  // Event chat -> {state, text}: delta dari deltaText, final dari
  // message.content[], error dari errorMessage.
  function chatEvent(payload) {
    const p = payload || {};
    let text = "";
    if (p.state === "delta") text = p.deltaText || "";
    else if (p.state === "error") text = p.errorMessage || "error chat";
    else if (p.state === "final") {
      const isi = p.message && p.message.content;
      if (typeof isi === "string") text = isi;
      else if (Array.isArray(isi)) text = isi.map((b) => b.text || "").join("");
    }
    return { state: p.state || "?", text, runId: p.runId || null };
  }

  function frameError(frame) {
    const pesan = (frame && frame.error && frame.error.message) || "error gateway";
    const kode = frame && frame.error && frame.error.details && frame.error.details.code;
    return kode ? pesan + " [" + kode + "]" : pesan;
  }

  return {
    PROTOCOL_VERSION, DEFAULT_PORT, MAIN_SESSION_KEY, OPERATOR_SCOPES,
    isLoopbackHost, normalizeGatewayUrl, connectParams, chatSendParams,
    backoffMs, chatEvent, frameError,
  };
})();

if (typeof module !== "undefined" && module.exports) module.exports = MonClawProtocol;
