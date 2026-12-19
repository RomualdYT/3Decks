import { invoke } from "@tauri-apps/api/core";
import { useCallback, useEffect, useState } from "react";
import type { AgentState, DeckConfig, Locale, Schema } from "../../frontend/src/app/types";
import { DeckIcon } from "../../frontend/src/components/DeckIcon";
import { DeckyLogo } from "../../frontend/src/components/Decky";
import { initialLocale, saveLocale } from "../../frontend/src/i18n/copy";
import { editorVisible, pollWhileVisible } from "../../frontend/src/utils/visibility";
import { pageFromTemplate, suggestedFavorites } from "../../frontend/src/editor/pageTemplates";
import { agentApi } from "../tauri-api";
import { WindowControls } from "../../frontend/src/components/WindowControls";
import type { OnboardingProgress } from "../DesktopRoot";
import { type FeatureKey, type PermissionStatus, featureRows } from "./model";
import { WelcomeStep } from "./WelcomeStep";
import { FeaturesStep } from "./FeaturesStep";
import { PagesStep } from "./PagesStep";
import { PermissionsStep } from "./PermissionsStep";
import { ConnectionStep } from "./ConnectionStep";

export function Onboarding({
  initialStep,
  onComplete,
}: {
  initialStep: number;
  onComplete: (value: OnboardingProgress) => void;
}) {
  const [step, setStep] = useState(Math.max(0, Math.min(4, initialStep)));
  const [locale, setLocaleState] = useState<Locale>(initialLocale);
  const setLocale = (next: Locale) => {
    setLocaleState(next);
    saveLocale(next);
  };
  const [config, setConfig] = useState<DeckConfig | null>(null);
  const [schema, setSchema] = useState<Schema | null>(null);
  const [agent, setAgent] = useState<AgentState | null>(null);
  const [permissions, setPermissions] = useState<PermissionStatus | null>(null);
  const [features, setFeatures] = useState<Record<string, boolean>>({});
  const [apps, setApps] = useState<string[]>([]);
  const [favorites, setFavorites] = useState<string[]>([]);
  const [musicView, setMusicView] = useState("media");
  const [previewPage, setPreviewPage] = useState<"home" | "music">("home");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const fr = locale === "fr";
  const copy = (french: string, english: string) => (fr ? french : english);

  const refresh = useCallback(() => {
    void Promise.all([agentApi.state(), invoke<PermissionStatus>("get_permission_status")])
      .then(([state, permissionState]) => {
        setAgent(state);
        setPermissions(permissionState);
      })
      .catch((reason) => setError(String(reason)));
  }, []);
  useEffect(() => {
    let disposed = false;
    void agentApi
      .apps()
      .then(({ apps }) => {
        if (disposed) return;
        setApps(apps);
        setFavorites((current) => (current.length ? current : suggestedFavorites(apps)));
      })
      .catch(() => {
        /* Keep the default page when app discovery is unavailable. */
      });
    void Promise.all([agentApi.config(), agentApi.schema()])
      .then(([document, catalog]) => {
        if (disposed) return;
        setConfig(document.config);
        setFeatures({ ...document.config.features });
        setSchema(catalog);
        const music = document.config.pages.find((page) => page.id === "sound");
        if (["media", "lyrics", "frame"].includes(music?.dashboard ?? "")) setMusicView(music!.dashboard!);
      })
      .catch((reason) => setError(String(reason)));
    refresh();
    return () => {
      disposed = true;
    };
  }, [refresh]);
  useEffect(() => {
    if (step < 3) return;
    const stop = pollWhileVisible(refresh, 2000, false);
    const onFocus = () => {
      if (editorVisible()) refresh();
    };
    window.addEventListener("focus", onFocus);
    return () => {
      stop();
      window.removeEventListener("focus", onFocus);
    };
  }, [refresh, step]);
  useEffect(() => {
    document.title = `3Decks — ${copy("Configuration initiale", "Setup")}`;
    document.documentElement.lang = locale;
  }, [locale, fr]);

  const chosenMusicView =
    (musicView === "lyrics" && !features.lyrics_online) || (musicView === "frame" && !features.media_artwork)
      ? "media"
      : musicView;
  const saveStep = async (next: number, completed = false) => {
    const value = await invoke<OnboardingProgress>("save_onboarding", { step: next, completed });
    if (completed) onComplete(value);
    else setStep(value.step);
  };
  const next = async () => {
    if (busy) return;
    setBusy(true);
    setError("");
    try {
      if (step === 1) {
        const latest = (await agentApi.config()).config;
        const updated = { ...latest, features: { ...latest.features } };
        for (const row of featureRows) updated.features[row.key] = features[row.key] === true;
        if (!updated.features.media) {
          updated.features.media_artwork = false;
          updated.features.lyrics_online = false;
        }
        const saved = await agentApi.save(updated);
        setConfig(saved.config);
      }
      if (step === 2) {
        const latest = (await agentApi.config()).config;
        const updated = { ...latest };
        if (!schema)
          throw new Error(
            copy("Le catalogue est encore en cours de chargement.", "The catalog is still loading."),
          );
        updated.pages = latest.pages.map((page) => {
          if (page.id === "main" && apps.length > 0) {
            const selected = pageFromTemplate(latest, schema, "home", {
              apps,
              favorites,
              platform: agent?.platform,
            });
            return {
              ...page,
              buttons: page.buttons.map(
                (button) =>
                  selected.buttons.find(
                    (candidate) => candidate.slot === button.slot && [1, 2].includes(button.slot),
                  ) ?? button,
              ),
            };
          }
          if (page.id === "sound")
            return {
              ...page,
              dashboard: chosenMusicView,
              ...(chosenMusicView === "lyrics" ? { lyrics_lines: 3 } : {}),
            };
          return page;
        });
        const saved = await agentApi.save(updated);
        setConfig(saved.config);
      }
      if (step === 4) {
        if (features.notifications && permissions?.notifications.available && schema) {
          const latest = (await agentApi.config()).config;
          if (
            !latest.pages.some((page) => page.dashboard === "notifications") &&
            latest.pages.length < schema.limits.pages
          ) {
            await agentApi.save({
              ...latest,
              pages: [
                ...latest.pages,
                pageFromTemplate(latest, schema, "notifications", { apps, platform: agent?.platform }),
              ],
            });
          }
        }
        await saveStep(4, true);
      } else await saveStep(step + 1);
    } catch (reason) {
      setError(String(reason));
    } finally {
      setBusy(false);
    }
  };
  const back = async () => {
    if (busy || step === 0) return;
    setBusy(true);
    setError("");
    try {
      await saveStep(step - 1);
    } catch (reason) {
      setError(String(reason));
    } finally {
      setBusy(false);
    }
  };
  const skip = async () => {
    if (busy) return;
    setBusy(true);
    setError("");
    try {
      await saveStep(step, true);
    } catch (reason) {
      setError(String(reason));
    } finally {
      setBusy(false);
    }
  };
  const openPermission = async (permission: string) => {
    setError("");
    try {
      await agentApi.openPermissionSettings(permission);
    } catch (reason) {
      setError(String(reason));
    }
  };
  const requestWindowsNotifications = async () => {
    setError("");
    try {
      await invoke("request_notification_access");
      refresh();
    } catch (reason) {
      setError(String(reason));
    }
  };
  const rotateCode = async () => {
    setError("");
    try {
      const pairing = await agentApi.rotatePairing();
      setAgent((previous) => (previous ? { ...previous, pairing } : previous));
    } catch (reason) {
      setError(String(reason));
    }
  };
  const platform = permissions?.platform || agent?.platform || "unknown";
  const isMac = platform === "darwin";
  const isWindows = platform === "win32";
  const available = (key: FeatureKey) => {
    const feature = schema?.features.find((item) => item.key === key);
    if (!feature) return false;
    if (key === "notifications")
      return (
        platform === "darwin" || (platform === "win32" && permissions?.notifications.access !== "Unavailable")
      );
    return (
      feature.available && (!["media_artwork", "lyrics_online"].includes(key) || features.media === true)
    );
  };
  const code = agent?.pairing.code || "······";
  const connected = (agent?.clients.length ?? 0) > 0;

  return (
    <div className="onboarding-shell">
      <header className="onboarding-header" data-tauri-drag-region="deep">
        <div className="onboarding-brand">
          <DeckyLogo />
          <strong>3Decks</strong>
        </div>
        <div className="onboarding-header-end">
          <div className="onboarding-progress">
            <span>
              {copy("Étape", "Step")} {step + 1} {copy("sur", "of")} 5
            </span>
            <div>
              {[0, 1, 2, 3, 4].map((index) => (
                <i key={index} className={index <= step ? "is-active" : ""} />
              ))}
            </div>
          </div>
          <div className="onboarding-language">
            <button type="button" className={fr ? "is-active" : ""} onClick={() => setLocale("fr")}>
              FR
            </button>
            <button type="button" className={!fr ? "is-active" : ""} onClick={() => setLocale("en")}>
              EN
            </button>
          </div>
          <WindowControls locale={locale} />
        </div>
      </header>

      <main className={`onboarding-main onboarding-step-${step}`}>
        {step === 0 && <WelcomeStep copy={copy} />}
        {step === 1 && (
          <FeaturesStep
            copy={copy}
            available={available}
            busy={busy}
            config={config}
            features={features}
            fr={fr}
            locale={locale}
            setFeatures={setFeatures}
          />
        )}
        {step === 2 && (
          <PagesStep
            copy={copy}
            agent={agent}
            apps={apps}
            chosenMusicView={chosenMusicView}
            config={config}
            favorites={favorites}
            features={features}
            locale={locale}
            previewPage={previewPage}
            schema={schema}
            setFavorites={setFavorites}
            setMusicView={setMusicView}
            setPreviewPage={setPreviewPage}
          />
        )}
        {step === 3 && (
          <PermissionsStep
            copy={copy}
            isMac={isMac}
            isWindows={isWindows}
            locale={locale}
            features={features}
            openPermission={openPermission}
            permissions={permissions}
            requestWindowsNotifications={requestWindowsNotifications}
          />
        )}
        {step === 4 && (
          <ConnectionStep
            copy={copy}
            code={code}
            connected={connected}
            locale={locale}
            rotateCode={rotateCode}
          />
        )}
      </main>
      {error && (
        <div className="onboarding-error" role="alert">
          <DeckIcon name="info" size={18} />
          {error}
        </div>
      )}
      <footer className="onboarding-footer">
        <button
          type="button"
          className="onboarding-secondary"
          disabled={busy}
          onClick={step === 0 ? () => void skip() : () => void back()}
        >
          {step === 0 ? copy("Plus tard", "Later") : copy("Retour", "Back")}
        </button>
        {step === 4 && (
          <button type="button" className="onboarding-later" disabled={busy} onClick={() => void skip()}>
            {copy("Je connecterai ma console plus tard", "I'll connect my console later")}
          </button>
        )}
        <button
          type="button"
          className="onboarding-primary"
          disabled={busy || ([1, 2].includes(step) && (!config || !schema))}
          onClick={() => void next()}
        >
          {busy
            ? copy("Un instant…", "One moment…")
            : step === 0
              ? copy("Commencer", "Get started")
              : step === 4
                ? copy("Ouvrir l’éditeur", "Open editor")
                : copy("Continuer", "Continue")}
          <DeckIcon name="next" size={19} />
        </button>
      </footer>
    </div>
  );
}
