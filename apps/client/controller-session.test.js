import assert from "node:assert/strict";
import test from "node:test";
import {
  authenticatedRequest,
  controllerBaseUrl,
  controllerRequest,
  needsSetup,
  restoreAccount,
} from "./web/controller-session.js";

const mount = new URL("http://localhost/forwards/17/");

const accessToken = async () => "test-token";

test("controllerBaseUrl strips a /next/ mount while keeping forward prefixes", () => {
  assert.equal(controllerBaseUrl("https://pm.example/").href, "https://pm.example/");
  assert.equal(controllerBaseUrl("https://pm.example/next/").href, "https://pm.example/");
  assert.equal(controllerBaseUrl("https://pm.example/next/index.html").href, "https://pm.example/");
  assert.equal(
    controllerBaseUrl("https://pm.example/forwards/17/next/").href,
    "https://pm.example/forwards/17/",
  );
  assert.equal(
    controllerBaseUrl("https://pm.example/forwards/17/").href,
    "https://pm.example/forwards/17/",
  );
});

test("restores the cookie's account using the current mount", async () => {
  const username = await restoreAccount(mount, accessToken, async (url, options) => {
    assert.equal(url.pathname, "/forwards/17/api/me");
    assert.equal(options.credentials, "include");
    assert.equal(options.headers.Authorization, "Bearer test-token");
    assert.equal(options.headers["X-Client-Access-Token"], "test-token");
    return Response.json({ username: "operator" });
  });
  assert.equal(username, "operator");
});

test("returns to sign-in for a missing session and reports controller failures", async () => {
  assert.equal(await restoreAccount(mount, async () => {
    throw Object.assign(Error("No controller session"), { status: 401 });
  }), null);
  for (const status of [401, 404]) {
    assert.equal(await restoreAccount(mount, accessToken, async () => new Response(null, { status })), null);
  }
  await assert.rejects(
    restoreAccount(mount, accessToken, async () => new Response(null, { status: 503 })),
    /503/,
  );
});

test("a rejected access token is refreshed once before retrying the same request", async () => {
  const session = { token: "expired", closed: false };
  const url = new URL("api/ws/ticket", mount);
  const calls = [];
  const response = await authenticatedRequest(
    session,
    async (session) => (session.token ||= "fresh"),
    url,
    { method: "POST", body: '{"generation":2}' },
    async (target, options) => {
      assert.equal(target, url);
      assert.equal(options.method, "POST");
      assert.equal(options.body, '{"generation":2}');
      calls.push([
        options.headers.get("Authorization"),
        options.headers.get("X-Client-Access-Token"),
      ]);
      return new Response(null, { status: calls.length === 1 ? 401 : 200 });
    },
  );
  assert.deepEqual(calls, [
    ["Bearer expired", "expired"],
    ["Bearer fresh", "fresh"],
  ]);
  assert.equal(response.status, 200);
});

test("an ambiguous network failure is not retried", async () => {
  const session = { token: "active", closed: false };
  let calls = 0;
  await assert.rejects(authenticatedRequest(
    session,
    async () => session.token,
    mount,
    { method: "POST" },
    async () => {
      calls++;
      throw Error("Connection interrupted");
    },
  ), /Connection interrupted/);
  assert.equal(calls, 1);
});

test("only an explicit controller setup response opens first-run account creation", async () => {
  assert.equal(await needsSetup(mount, async () => Response.json({ setup: true }, { status: 404 })), true);
  assert.equal(await needsSetup(mount, async () => new Response(null, { status: 401 })), false);
  assert.equal(await needsSetup(mount, async () => new Response("Not found", { status: 404 })), false);
});

test("password changes and sign-out use the cookie without attempting token mint", async () => {
  const session = { token: "", closed: false };
  for (const path of ["api/user/password", "api/logout"]) {
    const init = { method: "POST", credentials: "include" };
    const url = new URL(path, mount);
    const response = await controllerRequest(session, async () => {
      throw Error("Cookie-only endpoints should not mint a token");
    }, url, path, init, async (target, options) => {
      assert.equal(target, url);
      assert.equal(options, init);
      return new Response(null, { status: 204 });
    });
    assert.equal(response.status, 204);
  }
});
