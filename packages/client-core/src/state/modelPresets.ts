import { ModelDialect } from "../gen/pm/v1/pm_pb";
import { DIALECTS } from "./modelProfile";

/** A seeded host, or custom when the stored URLs match none of them. */
export type PresetId =
  | "openrouter"
  | "vercel"
  | "anthropic"
  | "openai"
  | "xai"
  | "groq"
  | "google"
  | "custom";

export type PresetGroup = "Routers" | "Providers" | "Other";

export interface PresetUrl {
  dialect: ModelDialect;
  baseUrl: string;
}

export interface ModelPreset {
  id: PresetId;
  label: string;
  group: PresetGroup;
  /** Shown under that preset's URLs. Custom and Vercel are the only ones. */
  hint?: string;
  urls: readonly PresetUrl[];
}

const OPENROUTER_MESSAGES = "https://openrouter.ai/api";
const OPENROUTER_RESPONSES = "https://openrouter.ai/api/v1";
const VERCEL_MESSAGES = "https://ai-gateway.vercel.sh/claude-code";
const VERCEL_RESPONSES = "https://ai-gateway.vercel.sh/codex/v1";
const ANTHROPIC_MESSAGES = "https://api.anthropic.com";
const OPENAI_RESPONSES = "https://api.openai.com/v1";
const XAI_RESPONSES = "https://api.x.ai/v1";
const GROQ_RESPONSES = "https://api.groq.com/openai/v1";
const GOOGLE_GENAI = "https://generativelanguage.googleapis.com";

export const MODEL_PRESETS: readonly ModelPreset[] = [
  {
    id: "openrouter",
    label: "OpenRouter",
    group: "Routers",
    urls: [
      { dialect: ModelDialect.ANTHROPIC_MESSAGES, baseUrl: OPENROUTER_MESSAGES },
      { dialect: ModelDialect.OPENAI_RESPONSES, baseUrl: OPENROUTER_RESPONSES },
    ],
  },
  {
    id: "vercel",
    label: "Vercel AI Gateway",
    group: "Routers",
    hint: "Messages is the Claude Code path. Responses is the Codex path.",
    urls: [
      { dialect: ModelDialect.ANTHROPIC_MESSAGES, baseUrl: VERCEL_MESSAGES },
      { dialect: ModelDialect.OPENAI_RESPONSES, baseUrl: VERCEL_RESPONSES },
    ],
  },
  {
    id: "anthropic",
    label: "Anthropic",
    group: "Providers",
    urls: [{ dialect: ModelDialect.ANTHROPIC_MESSAGES, baseUrl: ANTHROPIC_MESSAGES }],
  },
  {
    id: "openai",
    label: "OpenAI",
    group: "Providers",
    urls: [{ dialect: ModelDialect.OPENAI_RESPONSES, baseUrl: OPENAI_RESPONSES }],
  },
  {
    id: "xai",
    label: "xAI",
    group: "Providers",
    urls: [{ dialect: ModelDialect.OPENAI_RESPONSES, baseUrl: XAI_RESPONSES }],
  },
  {
    id: "groq",
    label: "Groq",
    group: "Providers",
    urls: [{ dialect: ModelDialect.OPENAI_RESPONSES, baseUrl: GROQ_RESPONSES }],
  },
  {
    id: "google",
    label: "Google AI Studio",
    group: "Providers",
    urls: [{ dialect: ModelDialect.GOOGLE_GENAI, baseUrl: GOOGLE_GENAI }],
  },
  {
    id: "custom",
    label: "Custom",
    group: "Other",
    hint: "If an API URL is omitted, some harnesses may not work with this model profile.",
    urls: [],
  },
];

const PRESET_GROUPS: readonly PresetGroup[] = ["Routers", "Providers", "Other"];

export function presetsByGroup(): { group: PresetGroup; presets: ModelPreset[] }[] {
  return PRESET_GROUPS.map((group) => ({
    group,
    presets: MODEL_PRESETS.filter((preset) => preset.group === group),
  }));
}

export function presetById(id: PresetId): ModelPreset {
  return MODEL_PRESETS.find((preset) => preset.id === id) ?? MODEL_PRESETS[MODEL_PRESETS.length - 1];
}

export function parsePresetId(value: string): PresetId {
  return MODEL_PRESETS.some((preset) => preset.id === value) ? (value as PresetId) : "custom";
}

export function dialectTitle(dialect: ModelDialect): string {
  switch (dialect) {
    case ModelDialect.ANTHROPIC_MESSAGES:
      return "Anthropic Messages";
    case ModelDialect.OPENAI_RESPONSES:
      return "OpenAI Responses";
    case ModelDialect.GOOGLE_GENAI:
      return "Google GenAI";
    default:
      return "API";
  }
}

export interface StoredEndpoint {
  dialect: ModelDialect;
  baseUrl: string;
  model: string;
}

/** The seeded host whose URLs are exactly the stored set. Anything else is custom. */
export function detectPreset(endpoints: readonly StoredEndpoint[]): PresetId {
  const stored = endpoints
    .map((endpoint) => `${endpoint.dialect}\0${endpoint.baseUrl.trim()}`)
    .sort();
  for (const preset of MODEL_PRESETS) {
    if (preset.id === "custom") continue;
    const want = preset.urls.map((url) => `${url.dialect}\0${url.baseUrl}`).sort();
    if (stored.length === want.length && stored.every((value, index) => value === want[index])) {
      return preset.id;
    }
  }
  return "custom";
}

/** One model name: the first non-empty entry in dialect order. */
export function sharedModel(endpoints: readonly StoredEndpoint[]): string {
  for (const dialect of DIALECTS) {
    const model = endpoints.find((endpoint) => endpoint.dialect === dialect)?.model.trim();
    if (model) return model;
  }
  return "";
}

export interface EndpointWrite {
  dialect: ModelDialect;
  baseUrl: string;
  model: string;
}

/**
 * The endpoints one save writes. A seeded preset copies its URLs. A blank
 * custom URL is omitted, which deletes that dialect's stored endpoint.
 */
export function endpointWrites(
  preset: PresetId,
  model: string,
  customUrls: Readonly<Partial<Record<ModelDialect, string>>>,
): EndpointWrite[] {
  const name = model.trim();
  if (preset === "custom") {
    return DIALECTS.flatMap((dialect) => {
      const baseUrl = (customUrls[dialect] ?? "").trim();
      if (!baseUrl) return [];
      return [{ dialect, baseUrl, model: name }];
    });
  }
  return presetById(preset).urls.map((url) => ({
    dialect: url.dialect,
    baseUrl: url.baseUrl,
    model: name,
  }));
}

/** Why Save stays disabled. A missing name or model is silent. The key hint is shown. */
export function profileSaveBlock(input: {
  name: string;
  writes: readonly EndpointWrite[];
  keySet: boolean;
  pastedKey: string;
}): "name" | "model" | "key" | null {
  if (!input.name.trim()) return "name";
  if (input.writes.some((write) => !write.model.trim())) return "model";
  if (input.writes.length > 0 && !input.keySet && !input.pastedKey.trim()) return "key";
  return null;
}

export const BASE_URL_NEEDS_KEY = "A base URL needs a key.";

export function customUrlsFrom(endpoints: readonly StoredEndpoint[]): Partial<Record<ModelDialect, string>> {
  const urls: Partial<Record<ModelDialect, string>> = {};
  for (const dialect of DIALECTS) {
    urls[dialect] = endpoints.find((endpoint) => endpoint.dialect === dialect)?.baseUrl ?? "";
  }
  return urls;
}

export function profileSummary(preset: PresetId, model: string): string {
  const label = presetById(preset).label;
  const name = model.trim();
  return name ? `${label} · ${name}` : label;
}

export function isProfileDirty(input: {
  storedName: string;
  name: string;
  preset: PresetId;
  model: string;
  customUrls: Readonly<Partial<Record<ModelDialect, string>>>;
  pastedKey: string;
  endpoints: readonly StoredEndpoint[];
}): boolean {
  if (input.name.trim() !== input.storedName) return true;
  if (input.pastedKey.trim()) return true;
  if (input.preset !== detectPreset(input.endpoints)) return true;
  if (input.model.trim() !== sharedModel(input.endpoints)) return true;
  if (input.preset === "custom") {
    for (const dialect of DIALECTS) {
      const stored = input.endpoints.find((endpoint) => endpoint.dialect === dialect)?.baseUrl ?? "";
      if ((input.customUrls[dialect] ?? "").trim() !== stored.trim()) return true;
    }
  }
  return false;
}
