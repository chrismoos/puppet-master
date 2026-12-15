import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import type { BuildInfo } from "../api/auth";
import { AboutBuild } from "./AboutPanel";

function build(overrides: Partial<BuildInfo> = {}): BuildInfo {
  return {
    version: "0.11.3",
    gitRev: "3b94ad9",
    channel: "stable",
    updateCheckEnabled: true,
    latestVersion: "0.11.4",
    latestPublishedAt: "2026-12-14T18:00:00Z",
    updateAvailable: "0.11.4",
    updateNotes: [{ version: "0.11.4", publishedAt: "2026-12-14T18:00:00Z", notes: "- Curated" }],
    latestCheckedAtUnixMs: null,
    hostPlanePort: null,
    publicUrl: null,
    installCommand: "",
    platform: "linux",
    forwardMount: null,
    ...overrides,
  };
}

describe("AboutBuild", () => {
  it("renders an Automatic checks switch that reflects updateCheckEnabled", () => {
    const enabledHtml = renderToStaticMarkup(
      <AboutBuild
        build={build()}
        savingCheck={false}
        checkError={null}
        onToggleUpdateChecks={() => {}}
      />,
    );
    expect(enabledHtml).toContain("Automatic checks");
    expect(enabledHtml).toContain('aria-label="Automatic controller update checks"');
    expect(enabledHtml).toContain("checked");

    const disabledHtml = renderToStaticMarkup(
      <AboutBuild
        build={build({ updateCheckEnabled: false, updateAvailable: null, latestVersion: null, updateNotes: [] })}
        savingCheck={false}
        checkError={null}
        onToggleUpdateChecks={() => {}}
      />,
    );
    expect(disabledHtml).toContain("checks disabled");
    expect(disabledHtml).toContain("turned off");
  });
});
