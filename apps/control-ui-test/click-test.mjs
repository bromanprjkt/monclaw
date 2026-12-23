#!/usr/bin/env node
// Harness uji klik Control UI MonClaw via Chrome DevTools Protocol.
// Tanpa dependensi npm: Node >= 22 (fetch + WebSocket global) dan
// Chromium/Chrome headless. Di VM pembuatnya TIDAK ada Chromium,
// jadi jalur klik belum pernah jalan di sana — mode
// --preflight-only (HTTP saja) yang terverifikasi; itu BUKAN uji klik.
//
// Contoh:
//   node click-test.mjs --preflight-only
//   node click-test.mjs --gateway-bin ../../target/release/monclaw \
//        --ui-dir ~/workspace/monclaw/dist/control-ui
//   node click-test.mjs --url http://127.0.0.1:18789/ --scenario saya.json
//
// Kode keluar: 0 lolos, 1 langkah klik gagal, 2 Chromium tidak ada,
// 3 gateway/UI tidak terjangkau pada preflight.
import { spawn, spawnSync } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, rmSync, writeFileSync, readFileSync } from "node:fs";
import { tmpdir, homedir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import net from "node:net";

const HERE = dirname(fileURLToPath(import.meta.url));
const tidur = (ms) => new Promise((r) => setTimeout(r, ms));

function parseArgs(argv) {
  const o = {
    url: "http://127.0.0.1:18789/",
    scenario: join(HERE, "scenario.default.json"),
    out: join(HERE, "out", "latest"),
    chrome: process.env.MONCLAW_CHROME || process.env.CHROME_BIN || "",
    gatewayBin: "",
    uiDir: "",
    gatewayPort: 0,
    preflightOnly: false,
    headed: false,
    timeoutMs: 30000,
    localStorage: [],
  };
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    const nilai = () => {
      if (i + 1 >= argv.length) throw new Error(`opsi ${a} butuh nilai`);
      return argv[++i];
    };
    switch (a) {
      case "--url": o.url = nilai(); break;
      case "--scenario": o.scenario = resolve(nilai()); break;
      case "--out": o.out = resolve(nilai()); break;
      case "--chrome": o.chrome = nilai(); break;
      case "--gateway-bin": o.gatewayBin = resolve(nilai().replace(/^~(?=\/)/, homedir())); break;
      case "--ui-dir": o.uiDir = resolve(nilai().replace(/^~(?=\/)/, homedir())); break;
      case "--gateway-port": o.gatewayPort = Number(nilai()); break;
      case "--timeout-ms": o.timeoutMs = Number(nilai()); break;
      case "--local-storage": o.localStorage.push(nilai()); break;
      case "--preflight-only": o.preflightOnly = true; break;
      case "--headed": o.headed = true; break;
      case "--help":
        console.log("Lihat kepala berkas click-test.mjs / README.md di direktori ini.");
        process.exit(0);
        break;
      default: throw new Error(`opsi tidak dikenal: ${a}`);
    }
  }
  return o;
}

function cariChrome(dipilih) {
  const kandidat = [
    dipilih,
    "chromium", "chromium-browser", "google-chrome", "google-chrome-stable", "chrome",
    "/usr/bin/chromium", "/usr/bin/chromium-browser", "/usr/bin/google-chrome",
    "/opt/google/chrome/chrome",
    "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
    "/Applications/Chromium.app/Contents/MacOS/Chromium",
  ].filter(Boolean);
  for (const k of kandidat) {
    if (k.includes("/") && existsSync(k)) return k;
    if (!k.includes("/")) {
      const r = spawnSync("which", [k], { encoding: "utf8" });
      if (r.status === 0 && r.stdout.trim()) return r.stdout.trim().split("\n")[0];
    }
  }
  return "";
}

async function portBebas() {
  return new Promise((res, rej) => {
    const s = net.createServer();
    s.once("error", rej);
    s.listen(0, "127.0.0.1", () => {
      const p = s.address().port;
      s.close(() => res(p));
    });
  });
}

// ---------- Preflight HTTP (bukan uji klik) ----------
async function preflight(url, timeoutMs) {
  const hasil = { url, health: null, index: null, assets: [], ok: false };
  const ambil = async (u) => {
    const ctl = new AbortController();
    const t = setTimeout(() => ctl.abort(), Math.min(timeoutMs, 10000));
    try {
      const r = await fetch(u, { signal: ctl.signal, redirect: "follow" });
      return { status: r.status, text: await r.text() };
    } finally { clearTimeout(t); }
  };
  try {
    const h = await ambil(new URL("/health", url).href);
    hasil.health = { status: h.status, body: h.text.slice(0, 200) };
  } catch (e) {
    hasil.health = { error: String(e.cause?.message || e.message) };
  }
  let html = "";
  try {
    const idx = await ambil(url);
    html = idx.text;
    hasil.index = {
      status: idx.status,
      bytes: html.length,
      looksLikeControlUi: /monclaw/i.test(html),
      title: (html.match(/<title>([^<]*)<\/title>/i) || [])[1] || null,
    };
  } catch (e) {
    hasil.index = { error: String(e.cause?.message || e.message) };
  }
  const refs = [...html.matchAll(/(?:src|href)="([^"]+\.(?:js|css))"/g)]
    .map((m) => m[1]).slice(0, 12);
  for (const ref of refs) {
    try {
      const r = await fetch(new URL(ref, url).href, { method: "GET" });
      await r.arrayBuffer();
      hasil.assets.push({ ref, status: r.status });
    } catch (e) {
      hasil.assets.push({ ref, error: String(e.cause?.message || e.message) });
    }
  }
  hasil.ok = hasil.index?.status === 200 && hasil.index.looksLikeControlUi &&
    hasil.assets.every((a) => a.status === 200);
  return hasil;
}

// ---------- Gateway sementara (opsional) ----------
async function mulaiGateway(opts) {
  const port = opts.gatewayPort || (await portBebas());
  const dir = mkdtempSync(join(tmpdir(), "monclaw-click-test-"));
  const configPath = join(dir, "monclaw.json");
  writeFileSync(configPath, JSON.stringify({
    agents: { model: "mock/mock" },
    gateway: { host: "127.0.0.1", port, ...(opts.uiDir ? { ui_dir: opts.uiDir } : {}) },
  }));
  const env = {
    ...process.env,
    MONCLAW_CONFIG_PATH: configPath,
    MONCLAW_STATE_DIR: join(dir, "state"),
    MONCLAW_HOME: dir,
    ...(opts.uiDir ? { MONCLAW_UI_DIR: opts.uiDir } : {}),
  };
  // Tanpa token: loopback + state sementara, khusus uji klik lokal.
  delete env.MONCLAW_GATEWAY_TOKEN;
  const anak = spawn(opts.gatewayBin, ["gateway"], { env, stdio: ["ignore", "pipe", "pipe"] });
  let keluaran = "";
  anak.stdout.on("data", (d) => { keluaran += d; });
  anak.stderr.on("data", (d) => { keluaran += d; });
  const url = `http://127.0.0.1:${port}/`;
  const batas = Date.now() + opts.timeoutMs;
  while (Date.now() < batas) {
    if (anak.exitCode !== null) {
      throw new Error(`gateway berhenti (kode ${anak.exitCode}): ${keluaran.slice(-500)}`);
    }
    try {
      const r = await fetch(new URL("/health", url).href);
      if (r.ok) return { anak, dir, url };
    } catch { /* belum siap */ }
    await tidur(200);
  }
  anak.kill("SIGTERM");
  throw new Error(`gateway tidak siap dalam ${opts.timeoutMs} ms: ${keluaran.slice(-500)}`);
}

// ---------- Klien CDP minimal ----------
class Cdp {
  constructor(wsUrl) {
    this.ws = new WebSocket(wsUrl);
    this.nextId = 1;
    this.pending = new Map();
    this.listeners = new Map();
    this.ws.addEventListener("message", (ev) => {
      const msg = JSON.parse(ev.data);
      if (msg.id && this.pending.has(msg.id)) {
        const { resolve, reject } = this.pending.get(msg.id);
        this.pending.delete(msg.id);
        if (msg.error) reject(new Error(`${msg.error.message} (${msg.error.code})`));
        else resolve(msg.result);
      } else if (msg.method && this.listeners.has(msg.method)) {
        for (const fn of this.listeners.get(msg.method)) fn(msg.params);
      }
    });
  }
  async siap() {
    if (this.ws.readyState === WebSocket.OPEN) return;
    await new Promise((res, rej) => {
      this.ws.addEventListener("open", res, { once: true });
      this.ws.addEventListener("error", rej, { once: true });
    });
  }
  on(method, fn) {
    if (!this.listeners.has(method)) this.listeners.set(method, []);
    this.listeners.get(method).push(fn);
  }
  call(method, params = {}) {
    const id = this.nextId++;
    return new Promise((resolve, reject) => {
      this.pending.set(id, { resolve, reject });
      this.ws.send(JSON.stringify({ id, method, params }));
    });
  }
  async evaluate(expression) {
    const r = await this.call("Runtime.evaluate", {
      expression, awaitPromise: true, returnByValue: true,
    });
    if (r.exceptionDetails) {
      throw new Error("evaluate gagal: " +
        (r.exceptionDetails.exception?.description || r.exceptionDetails.text));
    }
    return r.result?.value;
  }
  tutup() { try { this.ws.close(); } catch { /* abaikan */ } }
}

// JS yang dijalankan di halaman; mengembalikan {ok, detail, x, y}.
const JS_CARI = `
(sel, teks) => {
  const terlihat = (el) => {
    const r = el.getBoundingClientRect();
    const s = getComputedStyle(el);
    return r.width > 0 && r.height > 0 && s.visibility !== "hidden" && s.display !== "none";
  };
  let el = null;
  if (sel) el = document.querySelector(sel);
  if (!el && teks) {
    const calon = document.querySelectorAll(
      "button, a, [role=button], [role=tab], [role=menuitem], input[type=submit]");
    el = [...calon].find((c) => terlihat(c) &&
      (c.innerText || c.value || c.getAttribute("aria-label") || "")
        .trim().toLowerCase().includes(teks.toLowerCase())) || null;
  }
  if (!el) return { ok: false, detail: "elemen tidak ditemukan" };
  el.scrollIntoView({ block: "center" });
  const r = el.getBoundingClientRect();
  return { ok: true, detail: (el.innerText || el.tagName).trim().slice(0, 80),
           x: r.left + r.width / 2, y: r.top + r.height / 2,
           visible: terlihat(el) };
}`;

async function tunggu(cdp, ekspresi, timeoutMs, label) {
  const batas = Date.now() + timeoutMs;
  let terakhir = "";
  while (Date.now() < batas) {
    const v = await cdp.evaluate(ekspresi);
    if (v?.ok) return v;
    terakhir = v?.detail || "";
    await tidur(250);
  }
  throw new Error(`timeout menunggu ${label}${terakhir ? ` (${terakhir})` : ""}`);
}

async function jalankanLangkah(cdp, langkah, opts, laporan) {
  const nama = langkah.name || langkah.action;
  const timeout = langkah.timeoutMs || 10000;
  const mulai = Date.now();
  try {
    let detail = "";
    switch (langkah.action) {
      case "goto": {
        await cdp.call("Page.navigate", { url: langkah.url || opts.url });
        await tidur(langkah.settleMs ?? 1500);
        detail = langkah.url || opts.url;
        break;
      }
      case "waitForSelector":
      case "waitForText": {
        const sel = langkah.selector || "";
        const teks = langkah.text || "";
        const v = await tunggu(cdp,
          `(${JS_CARI})(${JSON.stringify(sel)}, ${JSON.stringify(teks)})`,
          timeout, nama);
        detail = v.detail;
        break;
      }
      case "assertText":
      case "assertNoText": {
        const ada = await cdp.evaluate(
          `document.body.innerText.toLowerCase().includes(${JSON.stringify((langkah.text || "").toLowerCase())})`);
        const mau = langkah.action === "assertText";
        if (ada !== mau) throw new Error(`teks "${langkah.text}" ${ada ? "ada" : "tidak ada"}`);
        detail = langkah.text;
        break;
      }
      case "clickSelector":
      case "clickText": {
        const sel = langkah.selector || "";
        const teks = langkah.text || "";
        const v = await tunggu(cdp,
          `(${JS_CARI})(${JSON.stringify(sel)}, ${JSON.stringify(teks)})`,
          timeout, nama);
        // Klik mouse sungguhan lewat CDP Input, bukan el.click().
        await cdp.call("Input.dispatchMouseEvent",
          { type: "mousePressed", x: v.x, y: v.y, button: "left", clickCount: 1 });
        await cdp.call("Input.dispatchMouseEvent",
          { type: "mouseReleased", x: v.x, y: v.y, button: "left", clickCount: 1 });
        await tidur(langkah.settleMs ?? 800);
        detail = `klik "${v.detail}" di (${Math.round(v.x)},${Math.round(v.y)})`;
        break;
      }
      case "fillSelector": {
        const v = await tunggu(cdp,
          `(${JS_CARI})(${JSON.stringify(langkah.selector || "")}, "")`,
          timeout, nama);
        await cdp.call("Input.dispatchMouseEvent",
          { type: "mousePressed", x: v.x, y: v.y, button: "left", clickCount: 1 });
        await cdp.call("Input.dispatchMouseEvent",
          { type: "mouseReleased", x: v.x, y: v.y, button: "left", clickCount: 1 });
        await cdp.call("Input.insertText", { text: langkah.value || "" });
        detail = langkah.selector;
        break;
      }
      case "screenshot": {
        const berkas = await tangkap(cdp, opts.out, langkah.name || "screenshot");
        detail = berkas;
        break;
      }
      case "sleep":
        await tidur(langkah.ms || 500);
        detail = `${langkah.ms || 500} ms`;
        break;
      default:
        throw new Error(`action tidak dikenal: ${langkah.action}`);
    }
    laporan.steps.push({ name: nama, action: langkah.action, ok: true,
      optional: !!langkah.optional, detail, ms: Date.now() - mulai });
    console.log(`  [ok] ${nama} — ${detail}`);
    return true;
  } catch (e) {
    const ok = !!langkah.optional;
    laporan.steps.push({ name: nama, action: langkah.action, ok,
      optional: ok, skipped: ok, detail: String(e.message), ms: Date.now() - mulai });
    console.log(`  [${ok ? "lewat-opsional" : "GAGAL"}] ${nama} — ${e.message}`);
    return ok;
  }
}

async function tangkap(cdp, outDir, nama) {
  const aman = nama.replace(/[^a-z0-9-_]+/gi, "-").toLowerCase();
  const r = await cdp.call("Page.captureScreenshot", { format: "png" });
  const berkas = join(outDir, `${aman}.png`);
  writeFileSync(berkas, Buffer.from(r.data, "base64"));
  return berkas;
}

async function ujiKlik(opts, skenario, laporan) {
  const chrome = cariChrome(opts.chrome);
  laporan.chrome = chrome || null;
  if (!chrome) return 2;
  const debugPort = await portBebas();
  const profil = mkdtempSync(join(tmpdir(), "monclaw-chrome-"));
  const args = [
    ...(opts.headed ? [] : ["--headless=new"]),
    `--remote-debugging-port=${debugPort}`,
    `--user-data-dir=${profil}`,
    "--no-first-run", "--disable-gpu", "--window-size=1280,900",
    ...(process.getuid?.() === 0 ? ["--no-sandbox"] : []),
    "about:blank",
  ];
  const anak = spawn(chrome, args, { stdio: ["ignore", "pipe", "pipe"] });
  let stderr = "";
  anak.stderr.on("data", (d) => { stderr += d; });
  try {
    let wsUrl = "";
    const batas = Date.now() + opts.timeoutMs;
    while (Date.now() < batas && !wsUrl) {
      if (anak.exitCode !== null) {
        throw new Error(`Chromium berhenti (kode ${anak.exitCode}): ${stderr.slice(-500)}`);
      }
      try {
        const daftar = await (await fetch(`http://127.0.0.1:${debugPort}/json/list`)).json();
        wsUrl = daftar.find((t) => t.type === "page")?.webSocketDebuggerUrl || "";
      } catch { /* belum siap */ }
      if (!wsUrl) await tidur(200);
    }
    if (!wsUrl) throw new Error("target CDP Chromium tidak muncul");
    const cdp = new Cdp(wsUrl);
    await cdp.siap();
    cdp.on("Runtime.consoleAPICalled", (p) => {
      if (p.type === "error" || p.type === "warning") {
        laporan.console.push({ type: p.type,
          text: (p.args || []).map((a) => a.value ?? a.description ?? "").join(" ").slice(0, 500) });
      }
    });
    cdp.on("Runtime.exceptionThrown", (p) => {
      laporan.console.push({ type: "exception",
        text: String(p.exceptionDetails?.exception?.description || p.exceptionDetails?.text || "").slice(0, 500) });
    });
    await cdp.call("Page.enable");
    await cdp.call("Runtime.enable");
    await cdp.call("Log.enable").catch(() => {});
    if (opts.localStorage.length) {
      // Pasang sebelum navigasi pertama agar UI membacanya saat boot.
      const isi = opts.localStorage.map((kv) => {
        const i = kv.indexOf("=");
        return `localStorage.setItem(${JSON.stringify(kv.slice(0, i))}, ${JSON.stringify(kv.slice(i + 1))});`;
      }).join("\n");
      await cdp.call("Page.addScriptToEvaluateOnNewDocument", { source: isi });
    }
    let semuaOk = true;
    for (const langkah of skenario.steps || []) {
      if (!(await jalankanLangkah(cdp, langkah, opts, laporan))) semuaOk = false;
    }
    laporan.finalUrl = await cdp.evaluate("location.href").catch(() => null);
    laporan.title = await cdp.evaluate("document.title").catch(() => null);
    laporan.screenshot = await tangkap(cdp, opts.out, "final").catch(() => null);
    cdp.tutup();
    const galatKonsol = laporan.console.filter((c) => c.type === "error" || c.type === "exception");
    if (skenario.failOnConsoleError && galatKonsol.length) {
      console.log(`  [GAGAL] ${galatKonsol.length} galat konsol (failOnConsoleError)`);
      semuaOk = false;
    }
    laporan.clickTest = semuaOk ? "passed" : "failed";
    return semuaOk ? 0 : 1;
  } finally {
    anak.kill("SIGTERM");
    await tidur(300);
    if (anak.exitCode === null) anak.kill("SIGKILL");
    rmSync(profil, { recursive: true, force: true });
  }
}

async function main() {
  const opts = parseArgs(process.argv.slice(2));
  mkdirSync(opts.out, { recursive: true });
  const skenario = JSON.parse(readFileSync(opts.scenario, "utf8"));
  const laporan = {
    startedAt: new Date().toISOString(),
    url: opts.url,
    scenario: opts.scenario,
    preflight: null,
    clickTest: "not-run",
    chrome: null,
    steps: [],
    console: [],
  };
  let gateway = null;
  let kode = 0;
  try {
    if (opts.gatewayBin) {
      gateway = await mulaiGateway(opts);
      opts.url = gateway.url;
      laporan.url = opts.url;
      laporan.gatewaySpawned = true;
    }
    laporan.preflight = await preflight(opts.url, opts.timeoutMs);
    console.log(`preflight ${opts.url}: health=${laporan.preflight.health?.status ?? laporan.preflight.health?.error}` +
      ` index=${laporan.preflight.index?.status ?? laporan.preflight.index?.error}` +
      ` assets=${laporan.preflight.assets.filter((a) => a.status === 200).length}/${laporan.preflight.assets.length} ok`);
    if (!laporan.preflight.ok) {
      console.error("preflight GAGAL: gateway/UI tidak terjangkau atau bukan Control UI.");
      kode = 3;
    } else if (opts.preflightOnly) {
      console.log("mode --preflight-only: uji klik TIDAK dijalankan (ini bukan bukti klik).");
      laporan.clickTest = "not-run-preflight-only";
      kode = 0;
    } else {
      kode = await ujiKlik(opts, skenario, laporan);
      if (kode === 2) {
        laporan.clickTest = "not-run-no-chromium";
        console.error("Chromium/Chrome TIDAK ditemukan: uji klik tidak dijalankan. " +
          "Pasang Chromium atau beri --chrome <path> / env MONCLAW_CHROME. " +
          "Preflight di atas bukan pengganti uji klik.");
      }
    }
  } catch (e) {
    console.error(`galat harness: ${e.message}`);
    laporan.error = String(e.message);
    kode = kode || 1;
  } finally {
    if (gateway) {
      gateway.anak.kill("SIGTERM");
      rmSync(gateway.dir, { recursive: true, force: true });
    }
    laporan.finishedAt = new Date().toISOString();
    laporan.exitCode = kode;
    writeFileSync(join(opts.out, "report.json"), JSON.stringify(laporan, null, 2) + "\n");
    console.log(`laporan: ${join(opts.out, "report.json")} (clickTest=${laporan.clickTest}, keluar ${kode})`);
  }
  process.exit(kode);
}

main();
