import { readFileSync, writeFileSync } from "node:fs";
import { resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { build } from "vite";

const root = fileURLToPath(new URL("../../../", import.meta.url));
const themeDir = resolve(root, "packages/client-core/src/theme");
const result = await build({
  configFile: false,
  logLevel: "silent",
  build: {
    write: false,
    minify: false,
    lib: { entry: resolve(themeDir, "codeSurface.ts"), formats: ["es"] },
  },
});
const output = Array.isArray(result) ? result[0] : result;
const chunk = output.output.find((entry) => entry.type === "chunk" && entry.isEntry);
const { codeSurface } = await import(`data:text/javascript;base64,${Buffer.from(chunk.code).toString("base64")}`);
const themes = JSON.parse(readFileSync(resolve(themeDir, "builtinTerminalThemes.json"), "utf8"));
const values = themes.map((theme) => ({ name: theme.name, ...codeSurface(theme) }));
writeFileSync(resolve(root, "apps/client/tests/fixtures/code-surface.json"), `${JSON.stringify(values, null, 2)}\n`);
