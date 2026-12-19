import type { EditorResume } from "../frontend/src/app/desktopControls";
import { listen } from "@tauri-apps/api/event";
import { setEditorVisible } from "../frontend/src/utils/visibility";
import { invoke } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { lazy, Suspense, useCallback, useEffect, useState } from "react";
import { App as EditorApp } from "../frontend/src/app/App";
import { Decky } from "../frontend/src/components/Decky";
import { WindowControls } from "../frontend/src/components/WindowControls";
import "./onboarding/onboarding.css";

const Onboarding = lazy(() =>
  import("./onboarding/Onboarding").then(({ Onboarding }) => ({ default: Onboarding })),
);
let checkpoint: (() => EditorResume | null) | undefined;

if (navigator.userAgent.includes("Macintosh")) {
  document.documentElement.classList.add("desktop-macos");
}
const windowsDesktop = navigator.userAgent.includes("Windows");
if (windowsDesktop) document.documentElement.classList.add("desktop-windows");

window.decksDesktopControls = {
  registerCheckpoint(provider) {
    checkpoint = provider;
    return () => {
      if (checkpoint === provider) checkpoint = undefined;
    };
  },
  ...(windowsDesktop
    ? {
        windowFrame: {
          minimize: () => getCurrentWindow().minimize(),
          toggleMaximize: () => getCurrentWindow().toggleMaximize(),
          isMaximized: () => getCurrentWindow().isMaximized(),
          close: () => getCurrentWindow().close(),
        },
      }
    : {}),
  getStreamChat: () => invoke("get_stream_chat"),
  configureStreamChat: (settings) => invoke("configure_stream_chat", { settings }),
  authorizeStreamChat: () => invoke("authorize_stream_chat"),
  disconnectStreamChat: () => invoke("disconnect_stream_chat"),
  openStreamChatAuthorization: () => invoke("open_stream_chat_authorization"),
  openCommunity: () => invoke<void>("open_community"),
  getAutostart: () => invoke<boolean>("get_autostart"),
  setAutostart: (enabled) => invoke<boolean>("set_autostart", { enabled }),
  getUpdateCapability: () => invoke<{ configured: boolean; version: string }>("get_update_capability"),
  checkForUpdates: () => invoke<{ available: boolean; version: string; notes?: string }>("check_for_updates"),
  installUpdate: () => invoke<void>("install_update"),
  getAudioOutputs: () => invoke("get_audio_outputs"),
  selectAudioOutput: (id) => invoke<string>("select_audio_output", { id }),
  openAudioSettings: () => invoke<void>("open_audio_settings"),
  requestNotificationAccess: () => invoke("request_notification_access"),
};

export type OnboardingProgress = { step: number; completed: boolean };

export function App() {
  const [resume, setResume] = useState<EditorResume | null>(null);
  const [progress, setProgress] = useState<OnboardingProgress | null>(null);
  const [error, setError] = useState("");
  const load = useCallback(() => {
    void Promise.all([
      invoke<OnboardingProgress>("get_onboarding"),
      invoke<EditorResume | null>("editor_resume"),
    ])
      .then(([value, saved]) => {
        setResume(saved);
        setProgress(value);
        setError("");
      })
      .catch((reason) => setError(String(reason)));
  }, []);
  const acknowledgeResume = useCallback(() => {
    setResume(null);
    void invoke("editor_resumed").catch(() => {});
  }, []);
  useEffect(load, [load]);
  useEffect(() => {
    let disposed = false;
    let received = false;
    const changed = listen("editor-changed", () => {
      if (!disposed) window.dispatchEvent(new Event("decks-editor-changed"));
    });
    const prepare = listen<number>("editor-prepare-sleep", ({ payload }) => {
      if (disposed) return;
      const session = checkpoint?.();
      if (session) void invoke("editor_checkpoint", { generation: payload, session }).catch(() => {});
    });
    const subscription = listen<boolean>("editor-visible", ({ payload }) => {
      received = true;
      if (!disposed) setEditorVisible(payload);
    });
    // The window can be minimized before the webview finishes loading.
    void subscription
      .then(() => getCurrentWindow().isMinimized())
      .then((minimized) => {
        if (!disposed && !received) setEditorVisible(!minimized);
      })
      .catch(() => {
        /* Keep browser visibility as a fallback. */
      });
    return () => {
      disposed = true;
      for (const listener of [subscription, changed, prepare])
        void listener.then((unlisten) => unlisten()).catch(() => {});
    };
  }, []);
  useEffect(() => {
    const restart = () => {
      setResume(null);
      void invoke<OnboardingProgress>("save_onboarding", { step: 0, completed: false })
        .then((value) => {
          setProgress(value);
          setError("");
        })
        .catch((reason) => setError(String(reason)));
    };
    window.addEventListener("decks-open-onboarding", restart);
    return () => window.removeEventListener("decks-open-onboarding", restart);
  }, []);
  if (error)
    return (
      <div className="onboarding-load">
        <div className="bootstrap-titlebar" data-tauri-drag-region="deep">
          <WindowControls locale="fr" />
        </div>
        <Decky mood="confused" size={96} />
        <strong>3Decks</strong>
        <p>{error}</p>
        <button type="button" onClick={load}>
          Réessayer
        </button>
      </div>
    );
  if (!progress)
    return (
      <div className="onboarding-load">
        <div className="bootstrap-titlebar" data-tauri-drag-region="deep">
          <WindowControls locale="fr" />
        </div>
        <Decky mood="search" size={96} />
        <strong>3Decks</strong>
        <p>Préparation de 3Decks…</p>
      </div>
    );
  return progress.completed ? (
    <>
      <EditorApp resume={resume} onResumed={acknowledgeResume} />
      <UpdateNotice />
    </>
  ) : (
    <Suspense fallback={<Decky mood="search" size={96} />}>
      <Onboarding initialStep={progress.step} onComplete={setProgress} />
    </Suspense>
  );
}

function UpdateNotice() {
  const [version, setVersion] = useState("");
  const [installing, setInstalling] = useState(false);
  const [error, setError] = useState("");
  useEffect(() => {
    let active = true;
    const timer = window.setTimeout(() => {
      void window.decksDesktopControls
        ?.getUpdateCapability()
        .then((capability) => (capability.configured ? window.decksDesktopControls?.checkForUpdates() : null))
        .then((update) => {
          if (active && update?.available) setVersion(update.version);
        })
        .catch(() => {});
    }, 12000);
    return () => {
      active = false;
      window.clearTimeout(timer);
    };
  }, []);
  if (!version) return null;
  return (
    <div className="desktop-update-notice" role="status">
      <div>
        <strong>3Decks {version} est disponible</strong>
        <p>{error || "Une mise à jour signée est prête à être installée."}</p>
      </div>
      <button
        type="button"
        disabled={installing}
        onClick={() => {
          setInstalling(true);
          setError("");
          void window.decksDesktopControls?.installUpdate().catch((reason) => {
            setError(String(reason));
            setInstalling(false);
          });
        }}
      >
        {installing ? "Installation…" : "Installer"}
      </button>
      <button type="button" aria-label="Plus tard" onClick={() => setVersion("")}>
        ×
      </button>
    </div>
  );
}
