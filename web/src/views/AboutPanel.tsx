import { useCallback, useEffect, useRef, useState } from "react";
import { checkVersion, fetchVersion, type BuildInfo } from "../api/auth";
import { updateSetting } from "../api/settings";
import { checkedAgo, releaseStateNote, UpdateInstructions, UpdateNotes } from "../components/UpdateNotice";
import { SettingsPageHead } from "./settingsParts";

const UPDATE_CHECK_SETTING = "updates.check_enabled";
const REENABLE_REFRESH_MS = 800;

/** The build this controller runs, and the published build it is behind. */
export function AboutPanel() {
  // Undefined until the daemon answers: an unanswered read is not the
  // same as a refusal, and the refusal is what the page says out loud.
  const [build, setBuild] = useState<BuildInfo | null | undefined>(undefined);
  const [savingCheck, setSavingCheck] = useState(false);
  const [checkingNow, setCheckingNow] = useState(false);
  const [checkError, setCheckError] = useState<string | null>(null);
  const liveRef = useRef(true);
  const refreshTimerRef = useRef<number | null>(null);

  const reloadBuild = useCallback(() => {
    void fetchVersion().then((info) => {
      if (liveRef.current) setBuild(info);
    });
  }, []);

  useEffect(() => {
    liveRef.current = true;
    reloadBuild();
    return () => {
      liveRef.current = false;
      if (refreshTimerRef.current !== null) {
        window.clearTimeout(refreshTimerRef.current);
      }
    };
  }, [reloadBuild]);

  const toggleUpdateChecks = useCallback(
    async (enabled: boolean) => {
      setSavingCheck(true);
      setCheckError(null);
      try {
        await updateSetting(UPDATE_CHECK_SETTING, enabled ? "true" : "false");
        reloadBuild();
        if (enabled) {
          if (refreshTimerRef.current !== null) {
            window.clearTimeout(refreshTimerRef.current);
          }
          refreshTimerRef.current = window.setTimeout(reloadBuild, REENABLE_REFRESH_MS);
        }
      } catch (err) {
        if (liveRef.current) {
          setCheckError(err instanceof Error ? err.message : String(err));
        }
      } finally {
        if (liveRef.current) setSavingCheck(false);
      }
    },
    [reloadBuild],
  );

  const runCheckNow = useCallback(async () => {
    setCheckingNow(true);
    setCheckError(null);
    try {
      const info = await checkVersion();
      if (liveRef.current) setBuild(info);
    } catch (err) {
      if (liveRef.current) {
        setCheckError(err instanceof Error ? err.message : String(err));
      }
    } finally {
      if (liveRef.current) setCheckingNow(false);
    }
  }, []);

  return (
    <section className="set-page" aria-label="About this controller">
      <SettingsPageHead
        title="About"
        description={<>
          The build this controller runs, and the newest one published on the channel it follows.
        </>}
        actions={
          <button
            type="button"
            className="btn"
            disabled={checkingNow || build === undefined}
            onClick={() => void runCheckNow()}
          >
            {checkingNow ? "Checking…" : "Check now"}
          </button>
        }
      />
      {build === null && (
        <div className="ui-empty">
          <b>The controller did not answer</b>
          <p>Its build is read from <code>/api/version</code>, which this page could not reach.</p>
        </div>
      )}
      {build && (
        <AboutBuild
          build={build}
          savingCheck={savingCheck}
          checkError={checkError}
          onToggleUpdateChecks={(enabled) => void toggleUpdateChecks(enabled)}
        />
      )}
    </section>
  );
}

export function AboutBuild({
  build,
  savingCheck,
  checkError,
  onToggleUpdateChecks,
}: {
  build: BuildInfo;
  savingCheck: boolean;
  checkError: string | null;
  onToggleUpdateChecks: (enabled: boolean) => void;
}) {
  const checked = checkedAgo(build, Date.now());
  const behind = build.updateAvailable !== null;

  return (
    <div className="ui-sect about-build">
      <div className="ui-sect-head">
        <h3>Build</h3>
        {behind && <span className="badge update-badge">update available</span>}
      </div>
      <dl className="about-facts">
        <dt>Running</dt>
        <dd>{build.gitRev ? `${build.version} · ${build.gitRev}` : build.version}</dd>
        <dt>Automatic checks</dt>
        <dd>
          <label className="ui-switch" title="Toggle automatic controller update checks">
            <input
              type="checkbox"
              aria-label="Automatic controller update checks"
              checked={build.updateCheckEnabled}
              disabled={savingCheck}
              onChange={(e) => onToggleUpdateChecks(e.target.checked)}
            />
            <span />
          </label>
        </dd>
        <dt>Channel</dt>
        <dd>{build.channel}</dd>
        <dt>Newest published</dt>
        <dd className={behind ? "behind" : undefined}>
          {build.latestVersion ?? (!build.updateCheckEnabled ? "checks disabled" : "not read yet")}
        </dd>
        {checked && (
          <>
            <dt>Last checked</dt>
            <dd>{checked}</dd>
          </>
        )}
      </dl>
      {checkError && <p className="form-error">{checkError}</p>}
      {behind ? (
        <>
          <UpdateNotes notes={build.updateNotes} />
          <UpdateInstructions />
        </>
      ) : (
        <p className="update-after">{releaseStateNote(build)}</p>
      )}
    </div>
  );
}
