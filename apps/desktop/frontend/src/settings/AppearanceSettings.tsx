import { DeckIcon } from "../components/DeckIcon";
import { DeckySettings } from "../components/DeckySettings";
import { SettingsHeading, type SettingsProps } from "./SettingsSection";

export function AppearanceSettings({
  locale,
  t,
  onLocale,
}: Pick<SettingsProps, "locale" | "t" | "onLocale">) {
  return (
    <div className="settings-content">
      <SettingsHeading icon="language" title={t("appearance")} help={t("appearanceHelp")} />
      <DeckySettings locale={locale} />
      <section className="settings-card">
        <h3>{t("language")}</h3>
        <div className="language-cards">
          <button type="button" className={locale === "fr" ? "active" : ""} onClick={() => onLocale("fr")}>
            <span>FR</span>
            <strong>{t("french")}</strong>
            {locale === "fr" && <DeckIcon name="sparkle" />}
          </button>
          <button type="button" className={locale === "en" ? "active" : ""} onClick={() => onLocale("en")}>
            <span>EN</span>
            <strong>{t("english")}</strong>
            {locale === "en" && <DeckIcon name="sparkle" />}
          </button>
        </div>
      </section>
    </div>
  );
}
