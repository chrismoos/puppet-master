import { expect, test } from "./fixtures";
import { logIn } from "./support";

const API_KEY = "sk-browser-e2e-secret";

test("a model profile is configured, attached, and previewed before a spawn", async ({
  page,
  isolatedDaemon: _isolatedDaemon,
}) => {
  await logIn(page);
  await page.goto(`${process.env.PM_E2E_BASE_URL!}#/settings/models`);

  const panel = page.locator(".model-profiles");
  await expect(panel).toBeVisible();
  await expect(panel.locator(".ui-empty")).toContainText("No model profiles yet");
  await panel.getByRole("button", { name: "New profile" }).click();
  const create = panel.getByRole("form", { name: "New profile" });
  await expect(create.getByRole("button", { name: "Save profile" })).toBeDisabled();
  await create.getByLabel("Name", { exact: true }).fill("Gateway");
  await create.getByLabel("API key", { exact: true }).fill(API_KEY);
  await create.getByLabel("Endpoint").selectOption("custom");
  await create.getByLabel("Model", { exact: true }).fill("gateway/big");
  await create.getByLabel("Anthropic Messages").fill("https://gateway.invalid/v1");
  await create.getByRole("button", { name: "Save profile" }).click();

  const profile = page.locator(".model-profile").first();
  await expect(profile).toBeVisible();
  await expect(panel.locator(".ui-empty")).toHaveCount(0);
  await expect(profile).toContainText("· key set");
  await expect(profile).toContainText("Custom · gateway/big");
  await expect(profile).not.toContainText("covers");

  // The key is write-only: it is never rendered back into the page.
  await expect(page.locator("body")).not.toContainText(API_KEY);
  await profile.locator(".profile-summary").click();
  await expect(profile.getByLabel("API key set")).toBeVisible();

  await page.goto(`${process.env.PM_E2E_BASE_URL!}#/settings/projects?catalog=buckets`);
  const bucket = page.locator(".manage-bucket").first();
  await bucket.locator(".catalog-name").click();
  const drawer = page.locator(".catalog-drawer");
  await drawer.getByLabel("Default Agent").selectOption("codex");
  await drawer.getByLabel("Model Profile").selectOption({ index: 1 });
  await drawer.getByRole("button", { name: "Save changes" }).click();
  // Codex speaks a dialect this profile does not cover yet, so attaching
  // it against the bucket's resolved agent is refused.
  await expect(page.locator(".catalog-error")).toContainText("no endpoint the codex agent can use");

  // The refused save already applied the agent change, so the drawer
  // reloads from the bucket and the profile has to be picked again.
  await expect(bucket.locator('[data-label="Default Agent"]')).toHaveText("Codex");
  await expect(drawer.getByLabel("Model Profile")).toHaveValue("");
  await drawer.getByLabel("Default Agent").selectOption("claude");
  await drawer.getByLabel("Model Profile").selectOption({ index: 1 });
  await drawer.getByRole("button", { name: "Save changes" }).click();
  await expect(drawer).toBeHidden();
  await expect(page.locator(".manage-bucket").first()).toContainText("Gateway");

  const projectName = await openSpawnDialogForFirstProject(page);
  const modal = page.locator(".modal");
  await modal.getByLabel("agent").selectOption("codex");
  await expect(modal.getByTestId("profile-incompatible"))
    .toHaveText("Codex cannot use this profile");
  await page.keyboard.press("Escape");
  await expect(page.locator(".modal")).toBeHidden();

  await page.goto(`${process.env.PM_E2E_BASE_URL!}#/settings/models`);
  const saved = page.locator(".model-profile").first();
  await saved.locator(".profile-summary").click();
  await saved.getByLabel("OpenAI Responses").fill("https://gateway.invalid/openai");
  const save = saved.getByRole("button", { name: "Save profile" });
  await save.click();
  await expect(save).toBeDisabled();
  await saved.locator(".profile-summary").click();
  await expect(saved.locator(".profile-summary-sub")).toHaveText("Custom · gateway/big");

  await openSpawnDialogForFirstProject(page, projectName);
  const spawnModal = page.locator(".modal");
  await spawnModal.getByLabel("agent").selectOption("codex");
  await expect(spawnModal.getByTestId("profile-incompatible")).toHaveCount(0);
  // Gemini is offered, and the profile cannot serve it until it carries a
  // Google GenAI URL.
  await spawnModal.getByLabel("agent").selectOption("gemini");
  await expect(spawnModal.getByTestId("profile-incompatible"))
    .toHaveText("Gemini cannot use this profile");
  await page.keyboard.press("Escape");
  await expect(page.locator(".modal")).toBeHidden();

  await page.goto(`${process.env.PM_E2E_BASE_URL!}#/settings/models`);
  const withResponses = page.locator(".model-profile").first();
  await withResponses.locator(".profile-summary").click();
  await withResponses.getByLabel("Google GenAI").fill("https://gateway.invalid/genai");
  await withResponses.getByRole("button", { name: "Save profile" }).click();

  await openSpawnDialogForFirstProject(page, projectName);
  await page.locator(".modal").getByLabel("agent").selectOption("gemini");
  await expect(page.locator(".modal").getByTestId("profile-incompatible")).toHaveCount(0);
  await page.keyboard.press("Escape");
  await expect(page.locator(".modal")).toBeHidden();

  // A referenced profile cannot be deleted, and the error names the referent.
  await page.goto(`${process.env.PM_E2E_BASE_URL!}#/settings/models`);
  const referenced = page.locator(".model-profile").first();
  await referenced.locator(".profile-summary").click();
  await referenced.getByRole("button", { name: "Delete" }).click();
  await referenced.getByRole("button", { name: "Confirm delete" }).click();
  await expect(page.locator(".model-profiles .flash-error")).toContainText("is still used by bucket");
});

async function openSpawnDialogForFirstProject(page: Parameters<typeof logIn>[0], known?: string) {
  let projectName = known;
  if (projectName === undefined) {
    await page.goto(`${process.env.PM_E2E_BASE_URL!}#/settings/projects?catalog=projects`);
    projectName = (await page.locator(".manage-project").first().locator(".catalog-name b").textContent())!;
  }
  await page.getByRole("button", { name: "Back to sessions" }).click();
  // The ＋ opens the quick popover; the full dialog stays on the bucket menu.
  await page.locator(".sb-bucket-row").first().getByTitle(/actions for /).click();
  await page.getByRole("menuitem", { name: "new session…" }).click();
  await expect(page.locator(".modal")).toBeVisible();
  return projectName;
}

test("the spawn modal stays reachable with a model profile field present", async ({
  page,
  isolatedDaemon: _isolatedDaemon,
}) => {
  await logIn(page);

  // The tallest state: a profile attached, an agent it cannot serve, and
  // the rejection warning wrapping on the narrowest supported width.
  await page.goto(`${process.env.PM_E2E_BASE_URL!}#/settings/models`);
  const panel = page.locator(".model-profiles");
  await panel.getByRole("button", { name: "New profile" }).click();
  const create = panel.getByRole("form", { name: "New profile" });
  await create.getByLabel("Name", { exact: true }).fill("A deliberately long gateway profile name");
  await create.getByLabel("API key", { exact: true }).fill(API_KEY);
  await create.getByLabel("Endpoint").selectOption("custom");
  await create.getByLabel("Model", { exact: true }).fill("gateway/big");
  await create.getByLabel("Anthropic Messages").fill("https://gateway.invalid/v1");
  await create.getByRole("button", { name: "Save profile" }).click();

  await page.goto(`${process.env.PM_E2E_BASE_URL!}#/settings/projects?catalog=buckets`);
  const bucket = page.locator(".manage-bucket").first();
  await bucket.locator(".catalog-name").click();
  const drawer = page.locator(".catalog-drawer");
  await drawer.getByLabel("Model Profile").selectOption({ index: 1 });
  await drawer.getByRole("button", { name: "Save changes" }).click();
  await expect(drawer).toBeHidden();

  await page.goto(`${process.env.PM_E2E_BASE_URL!}#/settings/projects?catalog=projects`);
  const projectName =
    (await page.locator(".manage-project").first().locator(".catalog-name b").textContent())!;
  await page.getByRole("button", { name: "Back to sessions" }).click();
  await page.locator(".sb-bucket-row").first().getByTitle(/actions for /).click();
  await page.getByRole("menuitem", { name: "new session…" }).click();

  const modal = page.locator(".modal");
  await expect(modal).toBeVisible();
  await modal.getByLabel("agent").selectOption("codex");
  await expect(modal.getByTestId("profile-incompatible")).toContainText("cannot use this profile");

  for (const viewport of [{ width: 1440, height: 1000 }, { width: 360, height: 800 }]) {
    await page.setViewportSize(viewport);
    const metrics = await modal.evaluate((element) => {
      const rect = element.getBoundingClientRect();
      return {
        top: rect.top,
        bottom: rect.bottom,
        viewportHeight: document.documentElement.clientHeight,
      };
    });
    expect(metrics.top).toBeGreaterThanOrEqual(0);
    expect(metrics.bottom).toBeLessThanOrEqual(metrics.viewportHeight);
  }

  // The actions row is the thing that went out of reach before, so click
  // it rather than merely asserting on its box.
  await modal.getByRole("button", { name: "cancel" }).click();
  await expect(modal).toBeHidden();
});
