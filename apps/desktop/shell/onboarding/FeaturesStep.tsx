import type { DeckConfig, Locale } from "../../frontend/src/app/types";
import { DeckIcon } from "../../frontend/src/components/DeckIcon";
import { ConsoleFeaturePreview } from "./ConsoleFeaturePreview";
import type { Dispatch, SetStateAction } from "react";
import { type Copy, type FeatureKey, featureRows } from "./model";

type Props = {
  copy: Copy;
  available: (key: FeatureKey) => boolean;
  busy: boolean;
  config: DeckConfig | null;
  features: Record<string, boolean>;
  fr: boolean;
  locale: Locale;
  setFeatures: Dispatch<SetStateAction<Record<string, boolean>>>;
};

export function FeaturesStep({ copy, available, busy, config, features, fr, locale, setFeatures }: Props) {
  return (
    <div className="onboarding-columns">
      <div className="onboarding-copy">
        <div className="onboarding-title">
          <span>2</span>
          <div>
            <h1>{copy("Choisissez vos fonctions", "Choose your features")}</h1>
            <p className="onboarding-lead">
              {copy(
                "Sélectionnez les informations et contrôles à afficher sur votre console.",
                "Choose what your console displays and controls.",
              )}
            </p>
          </div>
        </div>
        <div className="onboarding-feature-list">
          {featureRows.map((row) => {
            const enabled =
              features[row.key] === true &&
              (!["media_artwork", "lyrics_online"].includes(row.key) || features.media === true);
            const supported = available(row.key);
            return (
              <button
                type="button"
                role="switch"
                aria-checked={enabled}
                aria-label={fr ? row.fr : row.en}
                disabled={!supported || !config || busy}
                className={`onboarding-feature${enabled ? " is-selected" : ""}`}
                key={row.key}
                onClick={() =>
                  setFeatures((previous) => ({
                    ...previous,
                    [row.key]: !enabled,
                    ...(row.key === "media" && enabled ? { media_artwork: false, lyrics_online: false } : {}),
                  }))
                }
              >
                <span className="onboarding-feature-icon">
                  <DeckIcon name={row.icon} size={22} />
                </span>
                <span className="onboarding-feature-text">
                  <strong>{fr ? row.fr : row.en}</strong>
                  <small>
                    {supported
                      ? fr
                        ? row.descriptionFr
                        : row.descriptionEn
                      : copy("Indisponible sur cette plateforme", "Unavailable on this platform")}
                  </small>
                </span>
                <span className="onboarding-switch" aria-hidden="true">
                  <i />
                </span>
              </button>
            );
          })}
        </div>
      </div>
      <div className="onboarding-visual onboarding-preview-panel">
        <ConsoleFeaturePreview
          features={featureRows.filter((row) => features[row.key] && available(row.key))}
          locale={locale}
        />
        <p>{copy("Vous pourrez modifier ces choix plus tard.", "You can change these choices later.")}</p>
      </div>
    </div>
  );
}
