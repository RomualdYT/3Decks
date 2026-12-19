import { platformLabel } from "../utils/platform";
import { lazy, useState } from "react";
import type { Locale } from "../app/types";
import { DeckIcon } from "../components/DeckIcon";
import { Decky } from "../components/Decky";
import { ConsoleConnectionIcon } from "../components/BrandIcons";
import { FeatureSettings } from "./FeatureSettings";
import { CommunityHelp } from "./CommunityHelp";
import { type SettingsProps } from "./SettingsSection";
import { ConnectionSettings } from "./ConnectionSettings";
import { AppearanceSettings } from "./AppearanceSettings";
import { ObsSettings } from "./ObsSettings";
import { AdvancedSettings } from "./AdvancedSettings";

const StreamChatSettings = lazy(() =>
  import("../stream-chat/StreamChatSettings").then(({ StreamChatSettings }) => ({ default: StreamChatSettings })),
);

type Section = "connection" | "features" | "appearance" | "streaming" | "obs" | "advanced";

const SECTIONS: Array<[Section, string]> = [
  ["connection", "link"],
  ["features", "sliders"],
  ["appearance", "language"],
  ["obs", "video"],
  ["streaming", "chat"],
  ["advanced", "gear"],
];

const SECTION_HELP: Record<Section, Record<Locale, string>> = {
  connection: {
    en: "Connect your 3DS on the same local network, find its pairing code and manage authorized consoles.",
    fr: "Connectez votre 3DS sur le même réseau local, retrouvez son code d’appairage et gérez les consoles autorisées.",
  },
  features: {
    en: "Choose the controls and information available on your console, and manage their permissions.",
    fr: "Choisissez les commandes et les informations disponibles sur votre console, et gérez leurs autorisations.",
  },
  appearance: {
    en: "Choose the interface language and customize Decky’s presence.",
    fr: "Choisissez la langue de l’interface et personnalisez la présence de Decky.",
  },
  obs: {
    en: "Connect OBS Studio to control scenes and recording from your 3DS.",
    fr: "Connectez OBS Studio pour piloter les scènes et l’enregistrement depuis votre 3DS.",
  },
  streaming: {
    en: "Read Twitch chat on your console’s top screen while using OBS controls below.",
    fr: "Lisez le chat Twitch sur l’écran supérieur et gardez les commandes OBS en bas.",
  },
  advanced: {
    en: "Adjust network settings, update timing and how 3Decks starts on your computer.",
    fr: "Ajustez les réglages réseau, la fréquence de mise à jour et le démarrage de 3Decks sur votre ordinateur.",
  },
};

export function SettingsView(props: SettingsProps) {
  const { config, schema, status, locale, t, update } = props;
  const [section, setSection] = useState<Section>("connection");
  return (
    <div className="settings-layout">
      <aside className="settings-sidebar">
        <div className="sidebar-heading">
          <div>
            <span className="eyebrow">3Decks</span>
            <h2>{t("settings")}</h2>
          </div>
        </div>
        <nav>
          {SECTIONS.map(([id, icon]) => (
            <button
              key={id}
              type="button"
              aria-label={id === "streaming" ? "Streaming" : t(id)}
              className={section === id ? "active" : ""}
              onClick={() => setSection(id)}
            >
              <span>
                {id === "connection" ? (
                  <ConsoleConnectionIcon connected={Boolean(status?.clients.length)} />
                ) : (
                  <DeckIcon name={icon} />
                )}
              </span>
              {id === "streaming" ? "Streaming" : t(id)}
              {id === "obs" && !config.integrations.obs.enabled ? <small>{t("disabled")}</small> : null}
            </button>
          ))}
        </nav>
        <div className="settings-community">
          <CommunityHelp locale={locale} />
        </div>
        <div className="settings-platform">
          <span className="connection-dot connected" />
          <div>
            <strong>{platformLabel(status?.platform)}</strong>
            <small>{status ? t("online") : t("offline")}</small>
          </div>
        </div>
      </aside>
      <main className="settings-workspace">
        {section === "streaming" && <StreamChatSettings locale={locale} />}
        {section === "features" && (
          <FeatureSettings
            config={config}
            schema={schema}
            status={status}
            locale={locale}
            t={t}
            update={update}
          />
        )}
        {section === "connection" && <ConnectionSettings {...props} />}
        {section === "appearance" && <AppearanceSettings {...props} />}
        {section === "obs" && <ObsSettings {...props} />}
        {section === "advanced" && <AdvancedSettings {...props} />}
      </main>
      <aside className="settings-context">
        <div className="context-illustration">
          <Decky mood="wave" size={92} />
          <i />
          <i />
          <i />
        </div>
        <h3>{section === "features" ? t("featureTitle") : t("settings")}</h3>
        <p>{SECTION_HELP[section][locale]}</p>
        <div className="context-tip">
          <DeckIcon name="info" />
          <span>
            {locale === "fr"
              ? "Les changements prennent effet après enregistrement, sans relancer l’agent."
              : "Changes take effect after saving, without restarting the agent."}
          </span>
        </div>
      </aside>
    </div>
  );
}
