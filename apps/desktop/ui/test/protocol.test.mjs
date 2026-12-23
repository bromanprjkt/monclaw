// node --test ui/test/  (dari apps/desktop/)
import { test } from "node:test";
import assert from "node:assert/strict";
import { createRequire } from "node:module";
const P = createRequire(import.meta.url)("../protocol.js");

test("URL ternormalisasi + peringatan plaintext", () => {
  assert.equal(P.normalizeGatewayUrl("127.0.0.1").url, "ws://127.0.0.1:18789/");
  assert.equal(P.normalizeGatewayUrl("https://gw.example").url, "wss://gw.example:18789/");
  assert.equal(P.normalizeGatewayUrl("ws://[::1]:9999").port, 9999);
  assert.equal(P.normalizeGatewayUrl("ws://192.168.1.2/").plaintextWarning, true);
  assert.equal(P.normalizeGatewayUrl("ws://127.5.0.9/").plaintextWarning, false);
  assert.throws(() => P.normalizeGatewayUrl("ws://user:pass@host/"));
  assert.throws(() => P.normalizeGatewayUrl("ws://host/?token=x"));
  assert.throws(() => P.normalizeGatewayUrl("ftp://host/"));
  assert.throws(() => P.normalizeGatewayUrl("ws://host:0/"));
});

test("connect/chat params + backoff", () => {
  const c = P.connectParams({ platform: "linux", token: "t" });
  assert.equal(c.minProtocol, 4);
  assert.equal(c.client.id, "monclaw-desktop");
  assert.equal(c.auth.token, "t");
  assert.equal("auth" in P.connectParams({ platform: "linux" }), false);
  assert.equal(P.chatSendParams("halo", "k1").sessionKey, "agent:main:main");
  assert.equal(P.backoffMs(0), 500);
  assert.equal(P.backoffMs(99, 9999), 30250);
});

test("event chat + galat frame", () => {
  assert.deepEqual(
    P.chatEvent({ state: "delta", deltaText: "ha", runId: "r1" }),
    { state: "delta", text: "ha", runId: "r1" });
  assert.equal(P.chatEvent({ state: "final", message: { content: [
    { type: "text", text: "halo " }, { type: "text", text: "dunia" }] } }).text,
    "halo dunia");
  assert.equal(P.frameError({ error: { message: "pairing required",
    details: { code: "PAIRING_REQUIRED" } } }),
    "pairing required [PAIRING_REQUIRED]");
});
