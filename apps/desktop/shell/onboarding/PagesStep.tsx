import { lazy, Suspense } from "react";
import type { AgentState, DeckConfig, Locale, Schema } from "../../frontend/src/app/types";
import { pageFromTemplate } from "../../frontend/src/editor/pageTemplates";
import type { Dispatch, SetStateAction } from "react";
import { type Copy } from "./model";

const PageTemplatePreview = lazy(() =>
  import("../../frontend/src/editor/PageTemplatePreview").then((module) => ({
    default: module.PageTemplatePreview,
  })),
);
const StarterPagePreferences = lazy(() =>
  import("./StarterPagePreferences").then((module) => ({ default: module.StarterPagePreferences })),
);

type Props = {
  copy: Copy;
  agent: AgentState | null;
  apps: string[];
  chosenMusicView: string;
  config: DeckConfig | null;
  favorites: string[];
  features: Record<string, boolean>;
  locale: Locale;
  previewPage: "home" | "music";
  schema: Schema | null;
  setFavorites: Dispatch<SetStateAction<string[]>>;
  setMusicView: (view: string) => void;
  setPreviewPage: (next: "home" | "music") => void;
};

export function PagesStep({
  copy,
  agent,
  apps,
  chosenMusicView,
  config,
  favorites,
  features,
  locale,
  previewPage,
  schema,
  setFavorites,
  setMusicView,
  setPreviewPage,
}: Props) {
  return (
    <div className="onboarding-columns">
      <div className="onboarding-copy">
        <div className="onboarding-title">
          <span>3</span>
          <div>
            <h1>{copy("Personnalisez vos pages", "Make your pages yours")}</h1>
            <p className="onboarding-lead">
              {copy(
                "Choisissez vos favoris et l’affichage de Musique. Vous pourrez les modifier dans l’éditeur.",
                "Choose your favorites and Music display. You can change them later in the editor.",
              )}
            </p>
          </div>
        </div>
        <Suspense fallback={null}>
          <StarterPagePreferences
            locale={locale}
            apps={apps}
            favorites={favorites}
            onFavorite={(slot, app) => {
              setPreviewPage("home");
              setFavorites((previous) => {
                const next = [...previous];
                next[slot] = app;
                return next;
              });
            }}
            musicView={chosenMusicView}
            onMusicView={(view) => {
              setMusicView(view);
              setPreviewPage("music");
            }}
            media={features.media === true}
            lyrics={features.lyrics_online === true}
            artwork={features.media_artwork === true}
          />
        </Suspense>
      </div>
      <div className="onboarding-visual onboarding-pages-panel">
        <div
          className="onboarding-preview-tabs"
          role="group"
          aria-label={copy("Page à prévisualiser", "Page to preview")}
        >
          <button type="button" aria-pressed={previewPage === "home"} onClick={() => setPreviewPage("home")}>
            {copy("Accueil", "Home")}
          </button>
          <button
            type="button"
            aria-pressed={previewPage === "music"}
            onClick={() => setPreviewPage("music")}
          >
            {copy("Musique", "Music")}
          </button>
        </div>
        {config && schema && (
          <Suspense fallback={null}>
            <PageTemplatePreview
              config={config}
              page={pageFromTemplate(config, schema, previewPage, {
                apps,
                favorites,
                variant: chosenMusicView,
                platform: agent?.platform,
              })}
              status={agent}
              locale={locale}
            />
          </Suspense>
        )}
      </div>
    </div>
  );
}
