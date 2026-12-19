import { Decky } from "../../frontend/src/components/Decky";
import { type Copy } from "./model";

type Props = {
  copy: Copy;
};

export function WelcomeStep({ copy }: Props) {
  return (
    <div className="onboarding-columns">
      <div className="onboarding-copy onboarding-welcome">
        <h1>{copy("Bienvenue dans 3Decks", "Welcome to 3Decks")}</h1>
        <p className="onboarding-lead">
          {copy(
            "Transformez votre console en surface de contrôle pour votre ordinateur.",
            "Turn your console into a control surface for your computer.",
          )}
        </p>
        <ol className="onboarding-timeline">
          <li>
            <span>1</span>
            <div>
              <strong>{copy("Choisir les fonctions", "Choose your features")}</strong>
              <p>
                {copy(
                  "Sélectionnez les informations et contrôles utiles.",
                  "Select the information and controls you need.",
                )}
              </p>
            </div>
          </li>
          <li>
            <span>2</span>
            <div>
              <strong>{copy("Personnaliser les pages", "Personalize your pages")}</strong>
              <p>
                {copy(
                  "Choisissez vos favoris et l’affichage de votre musique.",
                  "Choose your favorites and music display.",
                )}
              </p>
            </div>
          </li>
          <li>
            <span>3</span>
            <div>
              <strong>{copy("Autoriser les accès", "Allow access")}</strong>
              <p>
                {copy(
                  "Accordez uniquement les autorisations nécessaires.",
                  "Grant only the permissions your choices need.",
                )}
              </p>
            </div>
          </li>
          <li>
            <span>4</span>
            <div>
              <strong>{copy("Connecter la console", "Connect your console")}</strong>
              <p>
                {copy(
                  "Reliez votre Nintendo 3DS ou 2DS à cet ordinateur.",
                  "Link your Nintendo 3DS or 2DS to this computer.",
                )}
              </p>
            </div>
          </li>
        </ol>
      </div>
      <div className="onboarding-visual onboarding-decky-panel">
        <div className="onboarding-decky-glow" />
        <Decky mood="wave" size={310} />
      </div>
    </div>
  );
}
