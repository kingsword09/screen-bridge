const TURN_API_BASE = "https://rtc.live.cloudflare.com/v1/turn/keys";
const DEFAULT_TTL = 86_400;
const MAX_TTL = 172_800;

function corsHeaders(request, env) {
  const origin = request.headers.get("Origin");
  if (env.ALLOWED_ORIGIN && origin && origin !== env.ALLOWED_ORIGIN) {
    return null;
  }
  return {
    "Access-Control-Allow-Headers": "Authorization, Content-Type",
    "Access-Control-Allow-Methods": "GET, POST, OPTIONS",
    "Access-Control-Allow-Origin": env.ALLOWED_ORIGIN || "*",
    "Cache-Control": "no-store",
    Vary: "Origin",
  };
}

function response(body, status, request, env) {
  const cors = corsHeaders(request, env);
  if (!cors) return new Response("Origin is not allowed", { status: 403 });
  return new Response(body, {
    status,
    headers: { ...cors, "Content-Type": "application/json; charset=utf-8" },
  });
}

function json(body, status, request, env) {
  return response(JSON.stringify(body), status, request, env);
}

function authorized(request, env) {
  const supplied = request.headers.get("Authorization");
  return Boolean(env.ACCESS_TOKEN && supplied === `Bearer ${env.ACCESS_TOKEN}`);
}

function validCustomIdentifier(value) {
  return typeof value === "string" && /^[\x20-\x7e]{1,32}$/.test(value);
}

function parseTtl(value) {
  if (value === undefined || value === "") return DEFAULT_TTL;
  const ttl = Number(value);
  return Number.isInteger(ttl) && ttl >= 1 && ttl <= MAX_TTL ? ttl : null;
}

async function requestOptions(request) {
  if (request.method === "GET") {
    const url = new URL(request.url);
    return {
      ttl: parseTtl(url.searchParams.get("ttl")),
      customIdentifier: url.searchParams.get("customIdentifier") || "screenbridge",
    };
  }
  try {
    const body = await request.json();
    return {
      ttl: parseTtl(body.ttl),
      customIdentifier: body.customIdentifier || "screenbridge",
    };
  } catch {
    return { ttl: null, customIdentifier: "screenbridge" };
  }
}

async function generateCredentials(request, env) {
  if (!env.TURN_KEY_ID || !env.TURN_KEY_API_TOKEN) {
    return json({ error: "TURN service is not configured" }, 500, request, env);
  }
  if (!authorized(request, env)) return json({ error: "Unauthorized" }, 401, request, env);

  const options = await requestOptions(request);
  if (options.ttl === null || !validCustomIdentifier(options.customIdentifier)) {
    return json(
      { error: "ttl must be 1..172800 and customIdentifier must be 1..32 ASCII characters" },
      400,
      request,
      env,
    );
  }

  let upstream;
  try {
    upstream = await fetch(
      `${TURN_API_BASE}/${encodeURIComponent(env.TURN_KEY_ID)}/credentials/generate-ice-servers`,
      {
        method: "POST",
        headers: {
          Authorization: `Bearer ${env.TURN_KEY_API_TOKEN}`,
          "Content-Type": "application/json",
        },
        body: JSON.stringify({ ttl: options.ttl, customIdentifier: options.customIdentifier }),
      },
    );
  } catch {
    return json({ error: "TURN credential service is unreachable" }, 502, request, env);
  }
  if (!upstream.ok) return json({ error: "TURN credential service rejected the request" }, 502, request, env);

  let body;
  try {
    body = await upstream.json();
  } catch {
    return json({ error: "TURN credential service returned invalid JSON" }, 502, request, env);
  }
  if (!body || !Array.isArray(body.iceServers)) {
    return json({ error: "TURN credential response has no iceServers" }, 502, request, env);
  }
  return json({ iceServers: body.iceServers, ttl: options.ttl }, 200, request, env);
}

export default {
  async fetch(request, env) {
    const url = new URL(request.url);
    if (url.pathname === "/healthz" && request.method === "GET") {
      return new Response("ok", { status: 200, headers: { "Cache-Control": "no-store" } });
    }
    if (url.pathname !== "/turn-credentials") return new Response("Not found", { status: 404 });
    if (request.method === "OPTIONS") {
      const cors = corsHeaders(request, env);
      return cors ? new Response(null, { status: 204, headers: cors }) : new Response("Origin is not allowed", { status: 403 });
    }
    if (request.method !== "GET" && request.method !== "POST") {
      return response(JSON.stringify({ error: "Method not allowed" }), 405, request, env);
    }
    return generateCredentials(request, env);
  },
};
