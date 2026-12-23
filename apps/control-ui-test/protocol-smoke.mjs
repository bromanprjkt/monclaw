#!/usr/bin/env node
// Smoke protokol gateway v4 TANPA browser: membuktikan bentuk frame
// yang dipakai skeleton desktop/Android/iOS (connect.challenge ->
// req connect -> hello-ok -> health -> chat.send -> event chat final)
// melawan gateway Rust sungguhan. Ini BUKAN uji klik Control UI;
// untuk itu pakai click-test.mjs (butuh Chromium).
//
//   node protocol-smoke.mjs --gateway-bin ../../target/release/monclaw
//   node protocol-smoke.mjs --url ws://127.0.0.1:18789/
import { spawn } from "node:child_process";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir, homedir } from "node:os";
import { join, resolve } from "node:path";
import net from "node:net";

const tidur = (ms) => new Promise((r) => setTimeout(r, ms));
let url = "ws://127.0.0.1:18789/";
let gatewayBin = "";
const argv = process.argv.slice(2);
for (let i = 0; i < argv.length; i++) {
  if (argv[i] === "--url") url = argv[++i];
  else if (argv[i] === "--gateway-bin") gatewayBin = resolve(argv[++i].replace(/^~(?=\/)/, homedir()));
  else throw new Error(`opsi tidak dikenal: ${argv[i]}`);
}

async function portBebas() {
  return new Promise((res, rej) => {
    const s = net.createServer();
    s.once("error", rej);
    s.listen(0, "127.0.0.1", () => { const p = s.address().port; s.close(() => res(p)); });
  });
}

let anak = null;
let dir = null;
if (gatewayBin) {
  const port = await portBebas();
  dir = mkdtempSync(join(tmpdir(), "monclaw-protocol-smoke-"));
  const configPath = join(dir, "monclaw.json");
  writeFileSync(configPath, JSON.stringify({
    agents: { model: "mock/mock" },
    gateway: { host: "127.0.0.1", port },
  }));
  anak = spawn(gatewayBin, ["gateway"], {
    env: { ...process.env, MONCLAW_CONFIG_PATH: configPath,
           MONCLAW_STATE_DIR: join(dir, "state"), MONCLAW_HOME: dir },
    stdio: ["ignore", "pipe", "pipe"],
  });
  url = `ws://127.0.0.1:${port}/`;
  for (let i = 0; i < 50; i++) {
    try {
      const r = await fetch(`http://127.0.0.1:${port}/health`);
      if (r.ok) break;
    } catch { /* belum siap */ }
    await tidur(200);
  }
}

const batas = setTimeout(() => {
  console.error("smoke timeout 20 dtk");
  process.exit(1);
}, 20000);

try {
  const ws = new WebSocket(url);
  const antre = [];
  const penunggu = [];
  ws.addEventListener("message", (ev) => {
    const frame = JSON.parse(ev.data);
    if (penunggu.length) penunggu.shift()(frame);
    else antre.push(frame);
  });
  const terima = () => antre.length
    ? Promise.resolve(antre.shift())
    : new Promise((r) => penunggu.push(r));
  await new Promise((res, rej) => {
    ws.addEventListener("open", res, { once: true });
    ws.addEventListener("error", rej, { once: true });
  });

  const challenge = await terima();
  if (challenge.event !== "connect.challenge") throw new Error(`frame pertama bukan challenge: ${JSON.stringify(challenge)}`);
  console.log("[ok] connect.challenge nonce ada:", Boolean(challenge.payload?.nonce));

  // Bentuk persis skeleton desktop/Android/iOS.
  ws.send(JSON.stringify({ type: "req", id: "req-1", method: "connect", params: {
    minProtocol: 4, maxProtocol: 4,
    client: { id: "monclaw-desktop", version: "0.1.0", platform: "linux", mode: "ui" },
    role: "operator",
    scopes: ["operator.read", "operator.write", "operator.sessions.read", "operator.sessions.write"],
    caps: [], commands: [], permissions: {},
  } }));
  let hello = null;
  while (!hello) {
    const f = await terima();
    if (f.type === "res" && f.id === "req-1") {
      if (!f.ok) throw new Error(`connect ditolak: ${JSON.stringify(f.error)}`);
      hello = f.payload;
    }
  }
  if (hello.type !== "hello-ok" || hello.protocol !== 4) throw new Error("hello-ok tidak valid");
  console.log(`[ok] hello-ok protocol=4 metode=${hello.features.methods.length}`);

  ws.send(JSON.stringify({ type: "req", id: "req-2", method: "health", params: {} }));
  ws.send(JSON.stringify({ type: "req", id: "req-3", method: "chat.send", params: {
    sessionKey: "agent:main:main", message: "halo smoke",
    idempotencyKey: `smoke-${Date.now()}`,
  } }));
  let healthOk = false;
  let chatFinal = false;
  while (!healthOk || !chatFinal) {
    const f = await terima();
    if (f.type === "res" && f.id === "req-2") healthOk = f.ok === true;
    if (f.type === "event" && f.event === "chat" && f.payload?.state === "final") chatFinal = true;
    if (f.type === "res" && f.id === "req-3" && !f.ok) {
      throw new Error(`chat.send ditolak: ${JSON.stringify(f.error)}`);
    }
  }
  console.log("[ok] health ok, chat.send sampai event chat final");
  ws.close();
  console.log("protocol-smoke LULUS (bukan uji klik)");
} finally {
  clearTimeout(batas);
  if (anak) anak.kill("SIGTERM");
  if (dir) rmSync(dir, { recursive: true, force: true });
}
