import assert from "node:assert/strict";
import test from "node:test";
import {
  controllerAuthorization,
  controllerCookie,
  previewCookies,
  pageCookies,
} from "./proxy-cookies.js";

test("the preview translates only its own session cookie in both directions", () => {
  assert.deepEqual(
    previewCookies(["pm_session=fixture; Path=/; HttpOnly; SameSite=Lax"]),
    ["client_session=fixture; Path=/; HttpOnly; SameSite=Lax"],
  );
  assert.equal(
    controllerCookie(
      "pm_forward_1=outer; client_session=fixture; unrelated=other",
    ),
    "pm_session=fixture",
  );
  assert.equal(
    controllerCookie("pm_session=dashboard; unrelated=other"),
    undefined,
  );
  assert.equal(
    controllerCookie("client_session=one; client_session=two"),
    undefined,
  );
});

test("app access tokens survive forwarding without a standard authorization header", () => {
  assert.equal(
    controllerAuthorization("fixture.token-value"),
    "Bearer fixture.token-value",
  );
  assert.equal(controllerAuthorization(undefined), undefined);
  assert.equal(controllerAuthorization("token\r\ninjected: value"), undefined);
});

test("the page route preserves app cookies without sending preview credentials", () => {
  assert.equal(pageCookies("client_session=secret; app_session=app"), "app_session=app");
  assert.equal(pageCookies("client_session=secret"), "");
});
