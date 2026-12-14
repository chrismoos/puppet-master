import { useEffect, useState, type FormEvent } from "react";
import type { ModelProfile } from "@puppet-master/client-core/gen/pm/v1/pm_pb";
import { ModelDialect } from "@puppet-master/client-core/gen/pm/v1/pm_pb";
import { DIALECTS } from "@puppet-master/client-core/state/modelProfile";
import {
  BASE_URL_NEEDS_KEY,
  customUrlsFrom,
  detectPreset,
  dialectTitle,
  endpointWrites,
  isProfileDirty,
  parsePresetId,
  presetById,
  presetsByGroup,
  profileSaveBlock,
  profileSummary,
  sharedModel,
  type EndpointWrite,
  type PresetId,
} from "@puppet-master/client-core/state/modelPresets";
import { useAppState, useClient } from "../state/hooks";
import { SettingsError, SettingsPageHead } from "./settingsParts";

const KEY_MASK = "••••••••••••";

export function ModelProfilesPanel() {
  const state = useAppState();
  const client = useClient();
  const profiles = [...state.modelProfiles.values()].sort((a, b) => a.name.localeCompare(b.name));

  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [openId, setOpenId] = useState<string | null>(null);
  const [creating, setCreating] = useState(false);

  const run = async (action: () => Promise<unknown>) => {
    setBusy(true);
    setError(null);
    try {
      await action();
    } catch (err: unknown) {
      setError(err instanceof Error ? err.message : String(err));
      throw err;
    } finally {
      setBusy(false);
    }
  };

  return (
    <section className="set-page model-profiles" aria-label="Model profiles">
      <SettingsPageHead
        title="Model profiles"
        description="Configure custom models hosted with a third-party provider or custom endpoints."
        actions={
          <button type="button" className="btn" onClick={() => setCreating(true)}>
            New profile
          </button>
        }
      />
      <SettingsError message={error} onDismiss={() => setError(null)} />

      {profiles.length === 0 && !creating && (
        <div className="ui-empty">
          <b>No model profiles yet</b>
          <p>
            Without one, every agent uses its own account and endpoint. Add a profile to route
            agents through a different provider, a proxy, or a local model.
          </p>
        </div>
      )}

      {(profiles.length > 0 || creating) && (
        <div className="ui-list set-profiles">
          {creating && (
            <NewProfileCard
              busy={busy}
              onCancel={() => setCreating(false)}
              onCreate={async (name, apiKey, writes) => {
                await run(async () => {
                  const outcome = await client.createModelProfile(name, apiKey);
                  const id = outcome.createdId;
                  if (writes.length > 0 && id === undefined) {
                    throw new Error("The profile was created, but its endpoints were not saved.");
                  }
                  if (id !== undefined) {
                    for (const write of writes) {
                      await client.setModelProfileEndpoint(id, write.dialect, write.model, write.baseUrl, "");
                    }
                  }
                  setCreating(false);
                });
              }}
            />
          )}
          {profiles.map((profile) => (
            <ProfileCard
              key={profile.id.toString()}
              profile={profile}
              open={openId === profile.id.toString()}
              busy={busy}
              onToggle={() => setOpenId(openId === profile.id.toString() ? null : profile.id.toString())}
              onSave={(changes) => run(() => saveProfile(client, profile, changes))}
              onDelete={() => run(() => client.deleteModelProfile(profile.id))}
            />
          ))}
        </div>
      )}
    </section>
  );
}

async function saveProfile(
  client: ReturnType<typeof useClient>,
  profile: ModelProfile,
  changes: { name: string; apiKey: string; writes: EndpointWrite[] },
) {
  const name = changes.name !== profile.name ? changes.name : undefined;
  const apiKey = changes.apiKey || undefined;
  if (name !== undefined || apiKey !== undefined) {
    await client.updateModelProfile(profile.id, { name, apiKey });
  }
  const wanted = new Map(changes.writes.map((write) => [write.dialect, write]));
  for (const dialect of DIALECTS) {
    const want = wanted.get(dialect);
    const stored = profile.endpoints.find((endpoint) => endpoint.dialect === dialect);
    if (want) {
      if (stored && stored.baseUrl === want.baseUrl && stored.model === want.model) continue;
      await client.setModelProfileEndpoint(
        profile.id,
        dialect,
        want.model,
        want.baseUrl,
        stored?.backgroundModel ?? "",
      );
    } else if (stored) {
      await client.deleteModelProfileEndpoint(profile.id, dialect);
    }
  }
}

function ProfileCard({
  profile,
  open,
  busy,
  onToggle,
  onSave,
  onDelete,
}: {
  profile: ModelProfile;
  open: boolean;
  busy: boolean;
  onToggle: () => void;
  onSave: (changes: { name: string; apiKey: string; writes: EndpointWrite[] }) => Promise<void>;
  onDelete: () => Promise<void>;
}) {
  const detected = detectPreset(profile.endpoints);
  const storedModel = sharedModel(profile.endpoints);
  const [name, setName] = useState(profile.name);
  const [replacing, setReplacing] = useState(false);
  const [key, setKey] = useState("");
  const [preset, setPreset] = useState<PresetId>(detected);
  const [model, setModel] = useState(storedModel);
  const [urls, setUrls] = useState(() => customUrlsFrom(profile.endpoints));
  const [confirmDelete, setConfirmDelete] = useState(false);

  const signature = [
    profile.name,
    profile.keySet,
    ...profile.endpoints.map((endpoint) => `${endpoint.dialect}|${endpoint.baseUrl}|${endpoint.model}|${endpoint.backgroundModel}`),
  ].join("\n");

  useEffect(() => {
    setName(profile.name);
    setReplacing(false);
    setKey("");
    setPreset(detectPreset(profile.endpoints));
    setModel(sharedModel(profile.endpoints));
    setUrls(customUrlsFrom(profile.endpoints));
    setConfirmDelete(false);
  }, [signature]);

  const pastedKey = profile.keySet && !replacing ? "" : key;
  const writes = endpointWrites(preset, model, urls);
  const block = profileSaveBlock({
    name,
    writes,
    keySet: profile.keySet,
    pastedKey,
  });
  const dirty = isProfileDirty({
    storedName: profile.name,
    name,
    preset,
    model,
    customUrls: urls,
    pastedKey,
    endpoints: profile.endpoints,
  });

  return (
    <div className="model-profile" data-profile-id={profile.id.toString()}>
      <button type="button" className="profile-summary" aria-expanded={open} onClick={onToggle}>
        <span className="profile-summary-name">
          {profile.name}
          <span className="profile-key-state">{profile.keySet ? " · key set" : " · no key"}</span>
        </span>
        {!open && <span className="profile-summary-sub">{profileSummary(detected, storedModel)}</span>}
      </button>
      {open && (
        <form
          className="model-profile-body"
          onSubmit={(event: FormEvent) => {
            event.preventDefault();
            if (busy || !dirty || block) return;
            void onSave({ name: name.trim(), apiKey: pastedKey.trim(), writes });
          }}
        >
          <div className="profile-pair">
            <label className="field">
              <span className="field-label">Name</span>
              <input value={name} onChange={(event) => setName(event.target.value)} />
            </label>
            <KeyField
              keySet={profile.keySet}
              replacing={replacing}
              value={key}
              onChange={setKey}
              onToggle={() => {
                setReplacing((current) => !current);
                setKey("");
              }}
            />
          </div>
          <EndpointFields
            preset={preset}
            model={model}
            urls={urls}
            onPreset={setPreset}
            onModel={setModel}
            onUrl={(dialect, value) => setUrls((current) => ({ ...current, [dialect]: value }))}
          />
          <div className="profile-savebar">
            {block === "key" && <span className="ui-hint">{BASE_URL_NEEDS_KEY}</span>}
            <div className="profile-save-end">
              <button type="submit" className="btn btn-primary" disabled={busy || !dirty || block !== null}>
                Save profile
              </button>
              {confirmDelete ? (
                <button
                  type="button"
                  className="btn btn-quiet btn-quiet-danger"
                  disabled={busy}
                  onClick={() => void onDelete()}
                >
                  Confirm delete
                </button>
              ) : (
                <button
                  type="button"
                  className="btn btn-quiet btn-quiet-danger"
                  disabled={busy}
                  onClick={() => setConfirmDelete(true)}
                >
                  Delete
                </button>
              )}
            </div>
          </div>
        </form>
      )}
    </div>
  );
}

function NewProfileCard({
  busy,
  onCancel,
  onCreate,
}: {
  busy: boolean;
  onCancel: () => void;
  onCreate: (name: string, apiKey: string | undefined, writes: EndpointWrite[]) => Promise<void>;
}) {
  const [name, setName] = useState("");
  const [key, setKey] = useState("");
  const [preset, setPreset] = useState<PresetId>("openrouter");
  const [model, setModel] = useState("");
  const [urls, setUrls] = useState(() => customUrlsFrom([]));
  const writes = endpointWrites(preset, model, urls);
  const block = profileSaveBlock({ name, writes, keySet: false, pastedKey: key });

  return (
    <form
      className="model-profile"
      aria-label="New profile"
      onSubmit={(event: FormEvent) => {
        event.preventDefault();
        if (busy || block) return;
        void onCreate(name.trim(), key.trim() || undefined, writes);
      }}
    >
      <div className="model-profile-body">
        <div className="profile-pair">
          <label className="field">
            <span className="field-label">Name</span>
            <input value={name} onChange={(event) => setName(event.target.value)} placeholder="team-anthropic" />
          </label>
          <label className="field">
            <span className="field-label">API key</span>
            <input
              type="password"
              autoComplete="off"
              value={key}
              onChange={(event) => setKey(event.target.value)}
              placeholder="Paste API key"
            />
          </label>
        </div>
        <EndpointFields
          preset={preset}
          model={model}
          urls={urls}
          onPreset={setPreset}
          onModel={setModel}
          onUrl={(dialect, value) => setUrls((current) => ({ ...current, [dialect]: value }))}
        />
        <div className="profile-savebar">
          {block === "key" && <span className="ui-hint">{BASE_URL_NEEDS_KEY}</span>}
          <div className="profile-save-end">
            <button type="submit" className="btn btn-primary" disabled={busy || block !== null}>
              Save profile
            </button>
            <button type="button" className="btn" disabled={busy} onClick={onCancel}>
              Cancel
            </button>
          </div>
        </div>
      </div>
    </form>
  );
}

function EndpointFields({
  preset,
  model,
  urls,
  onPreset,
  onModel,
  onUrl,
}: {
  preset: PresetId;
  model: string;
  urls: Partial<Record<ModelDialect, string>>;
  onPreset: (preset: PresetId) => void;
  onModel: (model: string) => void;
  onUrl: (dialect: ModelDialect, value: string) => void;
}) {
  const selected = presetById(preset);
  return (
    <div className="profile-endpoint">
      <div className="profile-pair">
        <label className="field">
          <span className="field-label">Endpoint</span>
          <select value={preset} onChange={(event) => onPreset(parsePresetId(event.target.value))}>
            {presetsByGroup().map((group) => (
              <optgroup key={group.group} label={group.group}>
                {group.presets.map((item) => (
                  <option key={item.id} value={item.id}>
                    {item.label}
                  </option>
                ))}
              </optgroup>
            ))}
          </select>
        </label>
        <label className="field">
          <span className="field-label">Model</span>
          <input value={model} onChange={(event) => onModel(event.target.value)} />
        </label>
      </div>
      {preset === "custom" ? (
        <div className="profile-urls">
          {DIALECTS.map((dialect) => (
            <label className="field" key={dialect}>
              <span className="field-label">{dialectTitle(dialect)}</span>
              <input
                value={urls[dialect] ?? ""}
                onChange={(event) => onUrl(dialect, event.target.value)}
                spellCheck={false}
              />
            </label>
          ))}
          {selected.hint && <span className="ui-hint">{selected.hint}</span>}
        </div>
      ) : (
        <div className="profile-urls">
          {selected.urls.map((url) => (
            <p className="profile-url" key={url.dialect}>
              <span>{dialectTitle(url.dialect)}</span>
              <code>{url.baseUrl}</code>
            </p>
          ))}
          {selected.hint && <span className="ui-hint">{selected.hint}</span>}
        </div>
      )}
    </div>
  );
}

function KeyField({
  keySet,
  replacing,
  value,
  onChange,
  onToggle,
}: {
  keySet: boolean;
  replacing: boolean;
  value: string;
  onChange: (value: string) => void;
  onToggle: () => void;
}) {
  if (keySet && !replacing) {
    return (
      <label className="field">
        <span className="field-label">API key</span>
        <span className="profile-keybox">
          <span className="profile-key-mask" aria-label="API key set">{KEY_MASK}</span>
          <button type="button" onClick={onToggle}>Replace</button>
        </span>
      </label>
    );
  }
  return (
    <label className="field">
      <span className="field-label">API key</span>
      <span className="profile-keybox">
        <input
          type="password"
          autoComplete="off"
          value={value}
          onChange={(event) => onChange(event.target.value)}
          placeholder={keySet ? "Paste a new key" : "Paste API key"}
        />
        {keySet && (
          <button type="button" onClick={onToggle}>
            Cancel
          </button>
        )}
      </span>
    </label>
  );
}
