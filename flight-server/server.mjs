import { createHmac, timingSafeEqual } from "node:crypto";
import { createServer, request } from "node:http";

const PORT = 8765;
const FLIGHT_PORT = 50051;
const SVELTE_PORT = 3000;
const HOST = process.env.HOST || "127.0.0.1";
const PASSWORD = process.env.APP_PASSWORD || "";
const FLIGHT_API_KEY = process.env.FLIGHT_API_KEY || "";
const LOGIN_WINDOW_MS = 60_000;
const MAX_LOGIN_ATTEMPTS = 5;

if (PASSWORD.length < 12) {
  throw new Error("APP_PASSWORD must be set and contain at least 12 characters");
}
if (FLIGHT_API_KEY.length < 24) {
  throw new Error("FLIGHT_API_KEY must be set and contain at least 24 characters");
}

const SESSION_TOKEN = createHmac("sha256", PASSWORD)
  .update("agency-data-tools/session/v1")
  .digest("hex");
const loginAttempts = new Map();

// ── Start SvelteKit ──
await import("./dashboard/build/index.js");

function safeEqual(actual, expected) {
  if (typeof actual !== "string" || typeof expected !== "string") return false;
  const actualBytes = Buffer.from(actual);
  const expectedBytes = Buffer.from(expected);
  return actualBytes.length === expectedBytes.length && timingSafeEqual(actualBytes, expectedBytes);
}

function parseCookies(header) {
  const c = {};
  if (!header) return c;
  header.split(";").forEach((p) => {
    const eq = p.indexOf("=");
    if (eq > 0) c[p.slice(0, eq).trim()] = p.slice(eq + 1).trim();
  });
  return c;
}

function isAuthenticated(req) {
  const cookies = parseCookies(req.headers.cookie);
  return safeEqual(cookies.auth, SESSION_TOKEN);
}

function clientIp(req) {
  const forwarded = req.headers["x-forwarded-for"];
  return (Array.isArray(forwarded) ? forwarded[0] : forwarded?.split(",")[0])?.trim()
    || req.socket.remoteAddress
    || "unknown";
}

function mayAttemptLogin(ip) {
  const now = Date.now();
  const recent = (loginAttempts.get(ip) || []).filter((time) => now - time < LOGIN_WINDOW_MS);
  recent.push(now);
  loginAttempts.set(ip, recent);
  return recent.length <= MAX_LOGIN_ATTEMPTS;
}

function sameOrigin(req) {
  const origin = req.headers.origin;
  if (!origin) return true;
  try {
    return new URL(origin).host === req.headers.host;
  } catch {
    return false;
  }
}

function serveLogin(res, error) {
  const errHtml = error
    ? `<p style="color:#f44336;margin-bottom:1rem">${error}</p>`
    : "";
  res.writeHead(error ? 401 : 200, { "Content-Type": "text/html" });
  res.end(/* html */ `<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="UTF-8">
<meta name="viewport" content="width=device-width,initial-scale=1.0">
<title>Fannie Mae — Login</title>
<style>
:root{--bg:#1a1a2e;--surface:#16213e;--primary:#e94560;--text:#eaeaea;--muted:#888;--border:#333}
*{box-sizing:border-box;margin:0;padding:0}
body{font-family:system-ui,sans-serif;background:var(--bg);color:var(--text);display:flex;align-items:center;justify-content:center;min-height:100vh}
.box{background:var(--surface);padding:2.5rem;border-radius:12px;text-align:center;min-width:340px;border:1px solid var(--border)}
h1{font-size:1.5rem;margin-bottom:0.5rem}
.desc{color:var(--muted);margin-bottom:1.5rem;font-size:0.9rem}
input{width:100%;background:var(--bg);color:var(--text);border:1px solid var(--border);border-radius:6px;padding:0.75rem 1rem;font-size:1rem;margin-bottom:1rem}
input:focus{outline:none;border-color:var(--primary)}
button{width:100%;background:var(--primary);color:white;border:none;border-radius:6px;padding:0.75rem;font-size:1rem;cursor:pointer;font-weight:600}
button:hover{opacity:0.85}
</style>
</head>
<body>
<div class="box">
  <h1>🏠 Agency Mortgage Data</h1>
  <p class="desc">3.75B records &middot; Fannie Mae + Ginnie Mae &middot; Flight SQL</p>
  ${errHtml}
  <form method="POST" action="/login">
    <input type="password" name="password" placeholder="Password" autofocus>
    <button type="submit">Sign In</button>
  </form>
</div>
</body>
</html>`);
}

function proxyToTarget(targetPort, req, res, extraHeaders = {}) {
  const opts = {
    hostname: "127.0.0.1",
    port: targetPort,
    path: req.url,
    method: req.method,
    headers: {
      ...req.headers,
      ...extraHeaders,
      host: `127.0.0.1:${targetPort}`,
    },
  };
  const proxy = request(opts, (targetRes) => {
    res.writeHead(targetRes.statusCode, targetRes.headers);
    targetRes.pipe(res);
  });
  proxy.on("error", () => {
    res.writeHead(502);
    res.end("Backend unreachable");
  });
  req.pipe(proxy);
}

function isGrpc(req) {
  const ct = req.headers["content-type"] || "";
  return (
    ct.includes("grpc-web") ||
    ct.includes("application/proto") ||
    (req.url || "").startsWith("/arrow.flight.")
  );
}

// ── Main proxy server ──
createServer(async (req, res) => {
  // Same-origin preflight only. The public app does not expose a cross-origin API.
  if (req.method === "OPTIONS") {
    if (!sameOrigin(req)) {
      res.writeHead(403);
      res.end("Cross-origin requests are not allowed");
      return;
    }
    res.writeHead(204);
    res.end();
    return;
  }

  // Login
  if (req.method === "POST" && req.url === "/login") {
    const ip = clientIp(req);
    if (!mayAttemptLogin(ip)) {
      res.writeHead(429, { "Retry-After": "60" });
      res.end("Too many login attempts");
      return;
    }
    let body = "";
    req.on("data", (chunk) => {
      body += chunk;
      if (body.length > 4096) req.destroy();
    });
    req.on("end", () => {
      const params = new URLSearchParams(body);
      if (safeEqual(params.get("password"), PASSWORD)) {
        loginAttempts.delete(ip);
        const isHttps = req.headers["x-forwarded-proto"] === "https";
        res.writeHead(302, {
          Location: "/",
          "Set-Cookie": `auth=${SESSION_TOKEN}; Path=/; HttpOnly; SameSite=Strict; Max-Age=28800${isHttps ? "; Secure" : ""}`,
        });
        res.end();
      } else {
        serveLogin(res, "Wrong password");
      }
    });
    return;
  }

  // Auth gate
  if (!isAuthenticated(req)) {
    const url = req.url || "/";
    if (url === "/" || url.startsWith("/?")) {
      serveLogin(res);
    } else {
      res.writeHead(401);
      res.end("Unauthorized");
    }
    return;
  }

  // gRPC-web → Flight SQL
  if (isGrpc(req)) {
    // Log the query
    const ts = new Date().toISOString();
    const ip = clientIp(req);
    console.log(`[${ts}] query from ${ip}`);
    proxyToTarget(FLIGHT_PORT, req, res, {
      authorization: `Bearer ${FLIGHT_API_KEY}`,
    });
    return;
  }

  // Everything else → SvelteKit
  proxyToTarget(SVELTE_PORT, req, res);
}).listen(PORT, HOST, () => {
  console.log(`Serving authenticated app on http://${HOST}:${PORT}`);
  console.log(`SvelteKit → :${SVELTE_PORT}  |  Flight SQL → :${FLIGHT_PORT}`);
});
