import { describe, expect, it } from "vitest";
import { ModelDialect } from "../gen/pm/v1/pm_pb";
import {
  BASE_URL_NEEDS_KEY,
  detectPreset,
  endpointWrites,
  isProfileDirty,
  MODEL_PRESETS,
  profileSaveBlock,
  profileSummary,
  sharedModel,
  type StoredEndpoint,
} from "./modelPresets";

function endpoint(dialect: ModelDialect, baseUrl: string, model = "opus"): StoredEndpoint {
  return { dialect, baseUrl, model };
}

const openRouter = MODEL_PRESETS.find((preset) => preset.id === "openrouter")!;
const vercel = MODEL_PRESETS.find((preset) => preset.id === "vercel")!;

describe("custom endpoint hint", () => {
  it("says an omitted API URL can leave a harness unable to use the profile", () => {
    expect(MODEL_PRESETS.find((preset) => preset.id === "custom")?.hint).toBe(
      "If an API URL is omitted, some harnesses may not work with this model profile.",
    );
  });
});

describe("detectPreset", () => {
  it("matches a seeded host only when every URL is present and nothing else is", () => {
    expect(detectPreset(openRouter.urls.map((url) => endpoint(url.dialect, url.baseUrl)))).toBe("openrouter");
    expect(detectPreset(vercel.urls.map((url) => endpoint(url.dialect, url.baseUrl)))).toBe("vercel");
    expect(
      detectPreset([endpoint(ModelDialect.ANTHROPIC_MESSAGES, "https://api.anthropic.com")]),
    ).toBe("anthropic");
    expect(
      detectPreset([endpoint(ModelDialect.OPENAI_RESPONSES, "https://api.openai.com/v1")]),
    ).toBe("openai");
    expect(detectPreset([endpoint(ModelDialect.OPENAI_RESPONSES, "https://api.x.ai/v1")])).toBe("xai");
    expect(
      detectPreset([endpoint(ModelDialect.OPENAI_RESPONSES, "https://api.groq.com/openai/v1")]),
    ).toBe("groq");
    expect(
      detectPreset([
        endpoint(ModelDialect.GOOGLE_GENAI, "https://generativelanguage.googleapis.com"),
      ]),
    ).toBe("google");
  });

  it("treats a partial router, an extra URL, an empty base URL, and an unknown host as custom", () => {
    expect(
      detectPreset([endpoint(ModelDialect.ANTHROPIC_MESSAGES, "https://openrouter.ai/api")]),
    ).toBe("custom");
    expect(
      detectPreset([
        ...openRouter.urls.map((url) => endpoint(url.dialect, url.baseUrl)),
        endpoint(ModelDialect.GOOGLE_GENAI, "https://generativelanguage.googleapis.com"),
      ]),
    ).toBe("custom");
    expect(
      detectPreset([endpoint(ModelDialect.ANTHROPIC_MESSAGES, "", "pinned")]),
    ).toBe("custom");
    expect(
      detectPreset([endpoint(ModelDialect.OPENAI_RESPONSES, "https://gateway.internal/v1")]),
    ).toBe("custom");
    expect(detectPreset([])).toBe("custom");
  });
});

describe("sharedModel", () => {
  it("uses the first non-empty model in dialect order", () => {
    expect(
      sharedModel([
        endpoint(ModelDialect.OPENAI_RESPONSES, "https://api.openai.com/v1", "gpt"),
        endpoint(ModelDialect.ANTHROPIC_MESSAGES, "https://api.anthropic.com", "opus"),
      ]),
    ).toBe("opus");
    expect(sharedModel([endpoint(ModelDialect.GOOGLE_GENAI, "http://127.0.0.1:11434", "gemma")])).toBe(
      "gemma",
    );
    expect(sharedModel([])).toBe("");
  });
});

describe("endpointWrites", () => {
  it("copies one model name onto every URL a preset publishes", () => {
    expect(endpointWrites("openrouter", " anthropic/claude-opus-4.8 ", {})).toEqual([
      {
        dialect: ModelDialect.ANTHROPIC_MESSAGES,
        baseUrl: "https://openrouter.ai/api",
        model: "anthropic/claude-opus-4.8",
      },
      {
        dialect: ModelDialect.OPENAI_RESPONSES,
        baseUrl: "https://openrouter.ai/api/v1",
        model: "anthropic/claude-opus-4.8",
      },
    ]);
    expect(endpointWrites("xai", "grok-4", {})).toEqual([
      { dialect: ModelDialect.OPENAI_RESPONSES, baseUrl: "https://api.x.ai/v1", model: "grok-4" },
    ]);
  });

  it("skips a blank custom URL and keeps a typed one", () => {
    expect(
      endpointWrites("custom", "gpt-5.4", {
        [ModelDialect.ANTHROPIC_MESSAGES]: "  ",
        [ModelDialect.OPENAI_RESPONSES]: " https://gateway.internal/v1 ",
        [ModelDialect.GOOGLE_GENAI]: "",
      }),
    ).toEqual([
      {
        dialect: ModelDialect.OPENAI_RESPONSES,
        baseUrl: "https://gateway.internal/v1",
        model: "gpt-5.4",
      },
    ]);
  });
});

describe("profileSaveBlock", () => {
  const write = {
    dialect: ModelDialect.OPENAI_RESPONSES,
    baseUrl: "https://api.openai.com/v1",
    model: "gpt",
  };

  it("requires a name, a model wherever a URL would be written, and a key for any URL", () => {
    expect(profileSaveBlock({ name: " ", writes: [], keySet: false, pastedKey: "" })).toBe("name");
    expect(profileSaveBlock({ name: "team", writes: [{ ...write, model: "" }], keySet: true, pastedKey: "" })).toBe(
      "model",
    );
    expect(profileSaveBlock({ name: "team", writes: [write], keySet: false, pastedKey: "  " })).toBe("key");
    expect(profileSaveBlock({ name: "team", writes: [write], keySet: true, pastedKey: "" })).toBeNull();
    expect(profileSaveBlock({ name: "team", writes: [write], keySet: false, pastedKey: "sk-1" })).toBeNull();
    expect(profileSaveBlock({ name: "team", writes: [], keySet: false, pastedKey: "" })).toBeNull();
  });

  it("names the key hint the save bar shows", () => {
    expect(BASE_URL_NEEDS_KEY).toBe("A base URL needs a key.");
  });
});

describe("isProfileDirty", () => {
  const stored = openRouter.urls.map((url) => endpoint(url.dialect, url.baseUrl, "opus"));

  it("stays clean until the name, key, preset, model, or a custom URL changes", () => {
    const clean = {
      storedName: "team",
      name: "team",
      preset: "openrouter" as const,
      model: "opus",
      customUrls: {},
      pastedKey: "",
      endpoints: stored,
    };
    expect(isProfileDirty(clean)).toBe(false);
    expect(isProfileDirty({ ...clean, name: "other" })).toBe(true);
    expect(isProfileDirty({ ...clean, pastedKey: "sk" })).toBe(true);
    expect(isProfileDirty({ ...clean, preset: "anthropic" })).toBe(true);
    expect(isProfileDirty({ ...clean, model: "sonnet" })).toBe(true);
    expect(
      isProfileDirty({
        ...clean,
        preset: "custom",
        customUrls: { [ModelDialect.OPENAI_RESPONSES]: "https://gateway.internal/v1" },
      }),
    ).toBe(true);
  });
});

describe("profileSummary", () => {
  it("joins the preset and the model", () => {
    expect(profileSummary("openrouter", "anthropic/claude-opus-4.8")).toBe(
      "OpenRouter · anthropic/claude-opus-4.8",
    );
    expect(profileSummary("custom", "")).toBe("Custom");
  });
});
