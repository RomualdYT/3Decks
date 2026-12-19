import type { Locale } from "../../frontend/src/app/types";
import { DeckIcon } from "../../frontend/src/components/DeckIcon";
import { ConsoleConnectionPreview } from "./ConsoleConnectionPreview";
import { type Copy } from "./model";

type Props = {
  copy: Copy;
  code: string;
  connected: boolean;
  locale: Locale;
  rotateCode: () => Promise<void>;
};

export function ConnectionStep({ copy, code, connected, locale, rotateCode }: Props) {
  return (
    <div className="onboarding-columns">
      <div className="onboarding-copy">
        <div className="onboarding-title">
          <span>5</span>
          <div>
            <h1>{copy("Connectez votre console", "Connect your console")}</h1>
            <p className="onboarding-lead">
              {copy(
                "Votre Nintendo 3DS ou 2DS doit être sur le même réseau Wi‑Fi que cet ordinateur.",
                "Your Nintendo 3DS or 2DS must be on the same Wi‑Fi network as this computer.",
              )}
            </p>
          </div>
        </div>
        <ol className="onboarding-pair-steps">
          <li>
            <DeckIcon name="wifi" />
            <span>
              {copy(
                "Connectez la console au même réseau Wi‑Fi.",
                "Connect the console to the same Wi‑Fi network.",
              )}
            </span>
          </li>
          <li>
            <DeckIcon name="power" />
            <span>{copy("Ouvrez 3Decks sur la console.", "Open 3Decks on your console.")}</span>
          </li>
          <li>
            <DeckIcon name="list" />
            <span>
              {copy("Sélectionnez cet ordinateur dans la liste.", "Select this computer from the list.")}
            </span>
          </li>
          <li>
            <DeckIcon name="lock" />
            <span>{copy("Entrez le code d’appairage ci-dessous.", "Enter the pairing code below.")}</span>
          </li>
        </ol>
        <div className="onboarding-code-card">
          <div>
            <small>{copy("Code d’appairage", "Pairing code")}</small>
            <strong aria-live="polite">
              {code.slice(0, 3)} {code.slice(3, 6)}
            </strong>
          </div>
          <button type="button" onClick={() => void rotateCode()}>
            <DeckIcon name="refresh" size={16} />
            {copy("Nouveau code", "New code")}
          </button>
        </div>
        <div className={`onboarding-connection${connected ? " is-connected" : ""}`}>
          <i />
          <span>
            {connected
              ? copy("Console connectée", "Console connected")
              : copy("En attente d’une console", "Waiting for a console")}
          </span>
        </div>
      </div>
      <div className="onboarding-visual onboarding-connection-panel">
        <ConsoleConnectionPreview connected={connected} locale={locale} />
        <strong>
          {connected
            ? copy("Votre console est prête.", "Your console is ready.")
            : copy("En attente de la connexion…", "Waiting for connection…")}
        </strong>
        <p>
          {copy(
            "Vous pouvez ouvrir l’éditeur maintenant et connecter la console plus tard.",
            "You can open the editor now and connect the console later.",
          )}
        </p>
      </div>
    </div>
  );
}
