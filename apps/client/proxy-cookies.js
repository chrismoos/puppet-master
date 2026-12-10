const CONTROLLER_COOKIE = "pm_session";
const PREVIEW_COOKIE = "client_session";

export function controllerCookie(cookies = "") {
  const values = cookies
    .split(";")
    .map((value) => value.trim())
    .filter((value) => value.startsWith(`${PREVIEW_COOKIE}=`));
  return values.length === 1
    ? `${CONTROLLER_COOKIE}=${values[0].slice(PREVIEW_COOKIE.length + 1)}`
    : undefined;
}

export function previewCookies(cookies = []) {
  return cookies.map((cookie) =>
    cookie.startsWith(`${CONTROLLER_COOKIE}=`)
      ? `${PREVIEW_COOKIE}${cookie.slice(CONTROLLER_COOKIE.length)}`
      : cookie,
  );
}

export function controllerAuthorization(token) {
  return typeof token === "string" && /^[A-Za-z0-9._~+/-]+=*$/.test(token)
    ? `Bearer ${token}`
    : undefined;
}

export function pageCookies(cookies = "") {
  return cookies
    .split(";")
    .map((value) => value.trim())
    .filter((value) => value && !value.startsWith(`${PREVIEW_COOKIE}=`))
    .join("; ");
}
