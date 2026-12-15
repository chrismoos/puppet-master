const NEXT_MOUNT_SUFFIX = "/next/";

export function controllerBaseUrl(href) {
  const base = new URL(".", href);
  if (base.pathname.endsWith(NEXT_MOUNT_SUFFIX)) {
    base.pathname = base.pathname.slice(0, -NEXT_MOUNT_SUFFIX.length + 1);
  }
  return base;
}

export async function restoreAccount(origin, accessToken, request = fetch) {
  let token;
  try {
    token = await accessToken();
  } catch (error) {
    if (error.status === 401) return null;
    throw error;
  }
  const response = await request(new URL("api/me", origin), {
    credentials: "include",
    cache: "no-store",
    headers: {
      Authorization: `Bearer ${token}`,
      "X-Client-Access-Token": token,
    },
  });
  if (response.status === 401 || response.status === 404) return null;
  if (!response.ok) throw Error(`Could not restore controller session (${response.status})`);
  const { username } = await response.json();
  if (typeof username !== "string" || username.length === 0)
    throw Error("Controller session has no username");
  return username;
}

export async function authenticatedRequest(session, accessToken, url, init, request = fetch) {
  async function send(token) {
    if (session.closed) throw Error("Disconnected");
    const headers = new Headers(init.headers);
    headers.set("Authorization", `Bearer ${token}`);
    headers.set("X-Client-Access-Token", token);
    return request(url, { ...init, headers });
  }

  const token = await accessToken(session);
  const response = await send(token);
  if (response.status !== 401) return response;
  if (session.token === token) session.token = "";
  return send(await accessToken(session));
}

export async function needsSetup(origin, request = fetch) {
  const response = await request(new URL("api/me", origin), { cache: "no-store" });
  return response.status === 404 && (await response.json().catch(() => null))?.setup === true;
}

export function controllerRequest(session, accessToken, url, path, init, request = fetch) {
  if (init.method === "POST" && (path === "api/logout" || path === "api/user/password"))
    return request(url, init);
  return authenticatedRequest(session, accessToken, url, init, request);
}
