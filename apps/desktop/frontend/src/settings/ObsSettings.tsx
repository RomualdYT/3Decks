import { Button, Switch } from "@heroui/react";
import { useState } from "react";
import { agentApi } from "../api/client";
import { DeckIcon } from "../components/DeckIcon";
import { NumberControl, TextControl } from "../components/FormControls";
import { ObsSetupHelp } from "./ObsSetupHelp";
import { SettingsHeading, type SettingsProps } from "./SettingsSection";

export function ObsSettings({
  config,
  schema,
  t,
  locale,
  scenes,
  onScenes,
  update,
}: Pick<SettingsProps, "config" | "schema" | "t" | "locale" | "scenes" | "onScenes" | "update">) {
  const [testing, setTesting] = useState(false);
  const [obsResult, setObsResult] = useState("");
  const portRange = schema.limits.port as number[];
  const obsTimeoutRange = schema.limits.obs_timeout as number[];
  return (
    <div className="settings-content">
      <div className="obs-settings-heading">
        <SettingsHeading icon="video" title={t("obsTitle")} help={t("obsHelp")} />
        <ObsSetupHelp locale={locale} />
      </div>
      <section className="settings-card">
        <div className="setting-row">
          <div className="setting-icon">
            <DeckIcon name="video" />
          </div>
          <div>
            <h3>{t("obs")}</h3>
            <p>
              OBS WebSocket 5.x · {config.integrations.obs.host}:{config.integrations.obs.port}
            </p>
          </div>
          <Switch
            aria-label={t("obs")}
            isSelected={config.integrations.obs.enabled}
            onChange={(enabled) =>
              update((draft) => {
                draft.integrations.obs.enabled = enabled;
              })
            }
          >
            <Switch.Content>
              <Switch.Control>
                <Switch.Thumb />
              </Switch.Control>
            </Switch.Content>
          </Switch>
        </div>
      </section>
      <form className="settings-card form-card" onSubmit={(event) => event.preventDefault()}>
        <div className="two-fields">
          <TextControl
            label={t("host")}
            value={config.integrations.obs.host}
            description={
              locale === "fr"
                ? "Laissez localhost si OBS tourne sur cet ordinateur."
                : "Keep localhost when OBS runs on this computer."
            }
            onChange={(value) =>
              update((draft) => {
                draft.integrations.obs.host = value;
              })
            }
          />
          <NumberControl
            label={t("port")}
            value={config.integrations.obs.port}
            min={portRange[0]}
            max={portRange[1]}
            onChange={(value) =>
              update((draft) => {
                draft.integrations.obs.port = value;
              })
            }
          />
        </div>
        <TextControl
          label={t("password")}
          type="password"
          autoComplete="current-password"
          value={config.integrations.obs.password}
          description={
            locale === "fr"
              ? "Défini dans OBS → Outils → Paramètres du serveur WebSocket."
              : "Set in OBS → Tools → WebSocket Server Settings."
          }
          onChange={(value) =>
            update((draft) => {
              draft.integrations.obs.password = value;
            })
          }
        />
        <NumberControl
          label={t("timeout")}
          value={config.integrations.obs.timeout}
          min={obsTimeoutRange[0]}
          max={obsTimeoutRange[1]}
          step={0.1}
          description={
            locale === "fr"
              ? "Durée maximale d’attente lors d’une action OBS."
              : "Maximum wait time for an OBS action."
          }
          onChange={(value) =>
            update((draft) => {
              draft.integrations.obs.timeout = value;
            })
          }
        />
        <div className="obs-actions">
          <Button
            variant="primary"
            isDisabled={testing}
            onPress={() => {
              setTesting(true);
              setObsResult("");
              void agentApi
                .testObs(config.integrations.obs)
                .then((result) => {
                  const nextScenes = result.scenes ?? [];
                  onScenes(nextScenes);
                  setObsResult(`${t("connected")} · ${nextScenes.length} ${t("scenes")}`);
                })
                .catch((error: Error) => setObsResult(error.message))
                .finally(() => setTesting(false));
            }}
          >
            {testing ? t("testing") : t("test")}
          </Button>
          {obsResult && <span className={scenes.length ? "success-text" : "error-text"}>{obsResult}</span>}
        </div>
        {scenes.length > 0 && (
          <div className="scene-pills">
            {scenes.map((scene) => (
              <span key={scene}>{scene}</span>
            ))}
          </div>
        )}
      </form>
    </div>
  );
}
