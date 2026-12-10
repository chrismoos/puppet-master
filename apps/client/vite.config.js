import { statSync } from "node:fs";
import { defineConfig } from "vite";
import {
  controllerAuthorization,
  controllerCookie,
  previewCookies,
  pageCookies,
} from "./proxy-cookies.js";

const pageRoute = "^/pane-pages/[A-Za-z0-9_-]+/";
// The page's progress bar counts against this, since a compressed download
// reports no usable length.
const wasmBytes = (() => {
  try {
    return statSync(new URL("./web/pkg/pm_client_bg.wasm", import.meta.url)).size;
  } catch {
    return 0;
  }
})();
const controller = process.env.PM_CLIENT_CONTROLLER;
const proxy = controller
  ? Object.fromEntries(
      ["/api", "/ws", pageRoute].map((path) => [
        path,
        {
          target: controller,
          changeOrigin: true,
          ws: true,
          configure(server) {
            for (const event of ["proxyReq", "proxyReqWs"]) {
              server.on(event, (request, incoming) => {
                request.setHeader("Origin", new URL(controller).origin);
                request.removeHeader("x-client-access-token");
                request.removeHeader("Authorization");
                if (path === pageRoute) {
                  const cookie = pageCookies(incoming.headers.cookie);
                  if (cookie) request.setHeader("Cookie", cookie);
                  else request.removeHeader("Cookie");
                  return;
                }
                const authorization = controllerAuthorization(
                  incoming.headers["x-client-access-token"],
                );
                if (authorization)
                  request.setHeader("Authorization", authorization);
                const cookie = controllerCookie(incoming.headers.cookie);
                if (cookie) request.setHeader("Cookie", cookie);
                else request.removeHeader("Cookie");
              });
            }
            server.on("proxyRes", (response) => {
              if (path !== pageRoute && response.headers["set-cookie"])
                response.headers["set-cookie"] = previewCookies(
                  response.headers["set-cookie"],
                );
            });
          },
        },
      ]),
    )
  : undefined;

export default defineConfig({
  root: "web",
  define: { __WASM_BYTES__: JSON.stringify(wasmBytes) },
  base: "./",
  build: { outDir: "../web-dist", emptyOutDir: true, assetsInlineLimit: 0 },
  server: { proxy, host: "127.0.0.1" },
  preview: { proxy, host: "127.0.0.1", allowedHosts: true },
});
