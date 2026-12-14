import test from "node:test";
import assert from "node:assert/strict";
import worker from "../src/index.js";

const env = {
  ACCESS_TOKEN: "app-token",
  TURN_KEY_API_TOKEN: "turn-secret",
  TURN_KEY_ID: "turn-key-id",
};

test("requires the application access token", async () => {
  const result = await worker.fetch(new Request("https://example.test/turn-credentials"), env);
  assert.equal(result.status, 401);
});

test("returns short-lived Cloudflare ICE credentials", async () => {
  const originalFetch = globalThis.fetch;
  let upstreamRequest;
  globalThis.fetch = async (input, init) => {
    upstreamRequest = { input, init };
    return Response.json({ iceServers: [{ urls: ["turn:turn.cloudflare.com:443?transport=udp"] }] }, { status: 201 });
  };

  try {
    const request = new Request("https://example.test/turn-credentials", {
      method: "POST",
      headers: { Authorization: "Bearer app-token", "Content-Type": "application/json" },
      body: JSON.stringify({ ttl: 600, customIdentifier: "test" }),
    });
    const result = await worker.fetch(request, env);
    assert.equal(result.status, 200);
    assert.deepEqual(await result.json(), {
      iceServers: [{ urls: ["turn:turn.cloudflare.com:443?transport=udp"] }],
      ttl: 600,
    });
    assert.equal(upstreamRequest.input, "https://rtc.live.cloudflare.com/v1/turn/keys/turn-key-id/credentials/generate-ice-servers");
    assert.equal(upstreamRequest.init.method, "POST");
    assert.equal(upstreamRequest.init.headers.Authorization, "Bearer turn-secret");
    assert.deepEqual(JSON.parse(upstreamRequest.init.body), { ttl: 600, customIdentifier: "test" });
  } finally {
    globalThis.fetch = originalFetch;
  }
});

test("rejects invalid TTL before calling Cloudflare", async () => {
  const request = new Request("https://example.test/turn-credentials?ttl=172801", {
    headers: { Authorization: "Bearer app-token" },
  });
  const result = await worker.fetch(request, env);
  assert.equal(result.status, 400);
});
