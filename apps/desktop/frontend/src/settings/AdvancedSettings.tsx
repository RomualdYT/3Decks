import { Button, Disclosure, DisclosureGroup, Switch, toast } from "@heroui/react";
import { useEffect, useState } from "react";
import type { DesktopControls } from "../app/desktopControls";
import { DeckIcon } from "../components/DeckIcon";
import { NumberControl, TextControl } from "../components/FormControls";
import { SettingsHeading, type SettingsProps } from "./SettingsSection";

export function AdvancedSettings({
  config,
  schema,
  t,
  locale,
  update,
}: Pick<SettingsProps, "config" | "schema" | "t" | "locale" | "update">) {
  const native = import.meta.env.VITE_DECKS_DESKTOP === "1";
  const [autostart, setAutostart] = useState<boolean | null>(null);
  const [changingAutostart, setChangingAutostart] = useState(false);
  const [updateCapability, setUpdateCapability] = useState<{ configured: boolean; version: string } | null>(
    null,
  );
  const [availableUpdate, setAvailableUpdate] = useState("");
  const [checkingUpdates, setCheckingUpdates] = useState(false);
  const [installingUpdate, setInstallingUpdate] = useState(false);
  useEffect(() => {
    if (!native) return;
    void window.decksDesktopControls
      ?.getAutostart()
      .then(setAutostart)
      .catch((reason: Error) => toast.danger(reason.message));
    void window.decksDesktopControls
      ?.getUpdateCapability()
      .then(setUpdateCapability)
      .catch(() => {});
  }, [native]);
  const changeAutostart = (enabled: boolean) => {
    const controls: DesktopControls | undefined = window.decksDesktopControls;
    if (!controls) return;
    setChangingAutostart(true);
    void controls
      .setAutostart(enabled)
      .then(setAutostart)
      .catch((reason: Error) => toast.danger(reason.message))
      .finally(() => setChangingAutostart(false));
  };
  const checkUpdates = () => {
    setCheckingUpdates(true);
    void window.decksDesktopControls
      ?.checkForUpdates()
      .then((result) => {
        setAvailableUpdate(result.available ? result.version : "");
        if (!result.available) toast.success(locale === "fr" ? "3Decks est à jour" : "3Decks is up to date");
      })
      .catch((reason: Error) => toast.danger(reason.message))
      .finally(() => setCheckingUpdates(false));
  };
  const installAvailableUpdate = () => {
    setInstallingUpdate(true);
    void window.decksDesktopControls
      ?.installUpdate()
      .catch((reason: Error) => toast.danger(reason.message))
      .finally(() => setInstallingUpdate(false));
  };
  const portRange = schema.limits.port as number[];
  const pollRange = schema.limits.poll_interval as number[];
  const volumeRange = schema.limits.volume_step as number[];
  return (
    <div className="settings-content">
      <SettingsHeading
        icon="gear"
        title={t("advanced")}
        help={
          locale === "fr"
            ? "Ces réglages influencent la communication entre votre ordinateur et la console."
            : "These settings affect communication between your computer and console."
        }
      />
      <DisclosureGroup
        className="advanced-settings-group"
        allowsMultipleExpanded
        defaultExpandedKeys={["network"]}
      >
        <Disclosure id="network">
          <Disclosure.Heading>
            <Disclosure.Trigger>
              <span>
                <DeckIcon name="wifi" />
                {locale === "fr" ? "Réseau de 3Decks" : "3Decks network"}
              </span>
              <Disclosure.Indicator />
            </Disclosure.Trigger>
          </Disclosure.Heading>
          <Disclosure.Content>
            <Disclosure.Body>
              <p>
                {locale === "fr"
                  ? "L’adresse d’écoute et le port utilisés par la 3DS. Les valeurs par défaut conviennent à la majorité des installations."
                  : "The listen address and port used by the 3DS. Defaults suit most setups."}
              </p>
              <div className="two-fields">
                <TextControl
                  label={t("host")}
                  value={config.server.host}
                  onChange={(value) =>
                    update((draft) => {
                      draft.server.host = value;
                    })
                  }
                />
                <NumberControl
                  label={t("port")}
                  value={config.server.port}
                  min={portRange[0]}
                  max={portRange[1]}
                  onChange={(value) =>
                    update((draft) => {
                      draft.server.port = value;
                    })
                  }
                />
              </div>
            </Disclosure.Body>
          </Disclosure.Content>
        </Disclosure>
        <Disclosure id="timing">
          <Disclosure.Heading>
            <Disclosure.Trigger>
              <span>
                <DeckIcon name="status" />
                {locale === "fr" ? "Fréquence et volume" : "Timing and volume"}
              </span>
              <Disclosure.Indicator />
            </Disclosure.Trigger>
          </Disclosure.Heading>
          <Disclosure.Content>
            <Disclosure.Body>
              <p>
                {locale === "fr"
                  ? "À modifier uniquement pour ajuster la réactivité ou l’incrément des actions de volume."
                  : "Only change these to tune responsiveness or volume action increments."}
              </p>
              <div className="two-fields">
                <NumberControl
                  label={locale === "fr" ? "Intervalle de mise à jour" : "Update interval"}
                  value={config.server.poll_interval}
                  min={pollRange[0]}
                  max={pollRange[1]}
                  step={0.1}
                  description={
                    locale === "fr"
                      ? "En secondes. Une valeur basse actualise plus souvent."
                      : "In seconds. Lower values refresh more often."
                  }
                  onChange={(value) =>
                    update((draft) => {
                      draft.server.poll_interval = value;
                    })
                  }
                />
                <NumberControl
                  label={locale === "fr" ? "Pas de volume" : "Volume step"}
                  value={config.server.volume_step}
                  min={volumeRange[0]}
                  max={volumeRange[1]}
                  description={
                    locale === "fr"
                      ? "Variation appliquée par les boutons + et −."
                      : "Change applied by + and − buttons."
                  }
                  onChange={(value) =>
                    update((draft) => {
                      draft.server.volume_step = value;
                    })
                  }
                />
              </div>
            </Disclosure.Body>
          </Disclosure.Content>
        </Disclosure>
      </DisclosureGroup>
      {native && (
        <section className="settings-card">
          <div className="setting-row">
            <div className="setting-icon">
              <DeckIcon name="sparkle" />
            </div>
            <div>
              <h3>{locale === "fr" ? "Assistant de configuration" : "Setup assistant"}</h3>
              <p>
                {locale === "fr"
                  ? "Revoir les fonctions, les autorisations et la connexion de votre console."
                  : "Review features, permissions and console pairing."}
              </p>
            </div>
            <Button
              variant="outline"
              onPress={() => window.dispatchEvent(new Event("decks-open-onboarding"))}
            >
              {locale === "fr" ? "Revoir les étapes" : "Review steps"}
              <DeckIcon name="next" size={16} />
            </Button>
          </div>
        </section>
      )}
      {native && (
        <section className="settings-card">
          <div className="setting-row">
            <div className="setting-icon">
              <DeckIcon name="power" />
            </div>
            <div>
              <h3>{locale === "fr" ? "Démarrage avec la session" : "Launch at login"}</h3>
              <p>
                {locale === "fr"
                  ? "Lance le serveur en arrière-plan, dans la barre des menus, sans ouvrir l’éditeur."
                  : "Start the server in the tray without opening the editor."}
              </p>
            </div>
            <Switch
              aria-label={locale === "fr" ? "Démarrage avec la session" : "Launch at login"}
              isSelected={autostart === true}
              isDisabled={autostart === null || changingAutostart}
              onChange={changeAutostart}
            >
              <Switch.Content>
                <Switch.Control>
                  <Switch.Thumb />
                </Switch.Control>
              </Switch.Content>
            </Switch>
          </div>
        </section>
      )}
      {native && (
        <section className="settings-card">
          <div className="setting-row">
            <div className="setting-icon">
              <DeckIcon name="refresh" />
            </div>
            <div>
              <h3>{locale === "fr" ? "Mises à jour" : "Updates"}</h3>
              <p>
                {updateCapability?.configured
                  ? locale === "fr"
                    ? `Version ${updateCapability.version} · mises à jour signées via GitHub Releases.`
                    : `Version ${updateCapability.version} · signed updates via GitHub Releases.`
                  : locale === "fr"
                    ? "La signature des mises à jour sera activée dans la distribution publique."
                    : "Signed updates will be enabled in the public release."}
              </p>
            </div>
            {availableUpdate ? (
              <Button variant="primary" isDisabled={installingUpdate} onPress={installAvailableUpdate}>
                {installingUpdate
                  ? locale === "fr"
                    ? "Installation…"
                    : "Installing…"
                  : locale === "fr"
                    ? `Installer ${availableUpdate}`
                    : `Install ${availableUpdate}`}
              </Button>
            ) : (
              <Button
                variant="outline"
                isDisabled={!updateCapability?.configured || checkingUpdates}
                onPress={checkUpdates}
              >
                {checkingUpdates
                  ? locale === "fr"
                    ? "Recherche…"
                    : "Checking…"
                  : locale === "fr"
                    ? "Vérifier"
                    : "Check"}
              </Button>
            )}
          </div>
        </section>
      )}
    </div>
  );
}
