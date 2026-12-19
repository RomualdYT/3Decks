import { Button, Card, Switch, toast } from "@heroui/react";
import { useEffect, useState } from "react";
import { agentApi } from "../api/client";
import type { AgentState, Locale } from "../app/types";
import { DeckIcon } from "../components/DeckIcon";
import { ConsoleConnectionIcon } from "../components/BrandIcons";
import { formatDeviceName } from "../utils/devices";
import { SettingsHeading, type SettingsProps } from "./SettingsSection";

export function ConnectionSettings({
  config,
  status,
  locale,
  t,
  update,
}: Pick<SettingsProps, "config" | "status" | "locale" | "t" | "update">) {
  const native = import.meta.env.VITE_DECKS_DESKTOP === "1";
  const [copied, setCopied] = useState(false);
  const [pairing, setPairing] = useState(status?.pairing ?? null);
  const [rotatingPairing, setRotatingPairing] = useState(false);
  useEffect(() => {
    setPairing(status?.pairing ?? null);
  }, [status?.pairing]);
  const address = status?.hints[0] ?? `127.0.0.1:${config.server.port}`;
  return (
    <div className="settings-content">
      <SettingsHeading icon="link" title={t("connectionTitle")} help={t("connectionHelp")} />
      <section className="pairing-card">
        <div className="pairing-card-head">
          <span>
            <DeckIcon name="wifi" size={21} />
          </span>
          <div>
            <h3>{locale === "fr" ? "Détection automatique active" : "Automatic discovery is on"}</h3>
            <p>
              {locale === "fr"
                ? "Ouvrez 3Decks sur la console : cet ordinateur apparaîtra avec son nom, sans adresse à recopier."
                : "Open 3Decks on the console: this computer will appear by name, with no address to type."}
            </p>
          </div>
          <i className="pairing-live">{locale === "fr" ? "VISIBLE" : "VISIBLE"}</i>
        </div>
        <div className={`pairing-code ${pairing?.required ? "required" : "open"}`}>
          <div>
            <small>{locale === "fr" ? "Code d’appairage" : "Pairing code"}</small>
            {pairing?.required ? (
              <strong>
                {pairing.code.slice(0, 3)} <span>{pairing.code.slice(3)}</span>
              </strong>
            ) : (
              <strong className="pairing-open-label">
                {locale === "fr" ? "Aucun code nécessaire" : "No code needed"}
              </strong>
            )}
            <p>
              {pairing?.required
                ? locale === "fr"
                  ? "Saisissez ce code une seule fois sur la 3DS. Il sera remplacé après utilisation."
                  : "Enter this code once on the 3DS. It changes after use."
                : locale === "fr"
                  ? "Activez la sécurité ci-dessous si vous souhaitez autoriser chaque nouvelle console."
                  : "Enable security below to approve each new console."}
            </p>
          </div>
          {pairing?.required ? (
            <Button
              size="sm"
              variant="outline"
              isDisabled={rotatingPairing}
              onPress={() => {
                setRotatingPairing(true);
                void agentApi
                  .rotatePairing()
                  .then((next) => {
                    setPairing(next);
                    toast.success(locale === "fr" ? "Nouveau code généré" : "New code generated");
                  })
                  .catch((error: Error) => toast.danger(error.message))
                  .finally(() => setRotatingPairing(false));
              }}
            >
              <DeckIcon name="refresh" size={15} />
              {rotatingPairing
                ? locale === "fr"
                  ? "Génération…"
                  : "Generating…"
                : locale === "fr"
                  ? "Nouveau code"
                  : "New code"}
            </Button>
          ) : null}
        </div>
      </section>
      <PairedDevices devices={status?.paired_devices ?? []} locale={locale} />
      <Card className="address-card manual-address-card" variant="secondary">
        <Card.Content>
          <div>
            <span className="field-label">{locale === "fr" ? "Configuration manuelle" : "Manual setup"}</span>
            <code>{address}</code>
            <small>
              {locale === "fr"
                ? "Adresse de secours si la découverte locale est bloquée par le réseau."
                : "Fallback address if local discovery is blocked by the network."}
            </small>
          </div>
          <Button
            variant="outline"
            onPress={() => {
              void navigator.clipboard.writeText(address);
              setCopied(true);
              toast.success(locale === "fr" ? "Adresse copiée" : "Address copied");
              window.setTimeout(() => setCopied(false), 1600);
            }}
          >
            <DeckIcon name="copy" size={16} />
            {copied ? t("copied") : t("copy")}
          </Button>
        </Card.Content>
      </Card>
      <section className="settings-card">
        <div className="setting-row">
          <div className="setting-icon">
            <DeckIcon name="lock" />
          </div>
          <div>
            <h3>{t("security")}</h3>
            <p>
              {native
                ? locale === "fr"
                  ? "Chaque console utilise un jeton individuel après l’appairage par code."
                  : "Each console receives an individual token after code pairing."
                : t("tokenHelp")}
            </p>
          </div>
          {native ? (
            <span className="pairing-live">{locale === "fr" ? "ACTIF" : "ACTIVE"}</span>
          ) : (
            <Switch
              aria-label={t("security")}
              isSelected={Boolean(config.server.token)}
              onChange={(enabled) =>
                update((draft) => {
                  draft.server.token = enabled ? tokenValue() : "";
                })
              }
            >
              <Switch.Content>
                <Switch.Control>
                  <Switch.Thumb />
                </Switch.Control>
              </Switch.Content>
            </Switch>
          )}
        </div>
        {native ? (
          <div className="token-panel">
            <div>
              <small>{locale === "fr" ? "Protection" : "Protection"}</small>
              <p>
                {locale === "fr"
                  ? "Le code est obligatoire pour une nouvelle console ; révoquez chaque accès séparément ci-dessus."
                  : "A code is required for a new console; revoke each access separately above."}
              </p>
            </div>
          </div>
        ) : (
          <div className={`token-panel ${config.server.token ? "" : "token-empty"}`}>
            <div>
              <small>{locale === "fr" ? "Secret d’appairage" : "Pairing bootstrap secret"}</small>
              {config.server.token ? (
                <code aria-label={locale === "fr" ? "Secret masqué" : "Secret hidden"}>••••••••••••</code>
              ) : (
                <p>
                  {locale === "fr"
                    ? "Appairage ouvert. Activez la protection pour exiger le code affiché ci-dessus."
                    : "Pairing is open. Enable protection to require the code shown above."}
                </p>
              )}
            </div>
            <div>
              {config.server.token ? (
                <Button
                  size="sm"
                  variant="ghost"
                  onPress={() =>
                    update((draft) => {
                      draft.server.token = tokenValue();
                    })
                  }
                >
                  {locale === "fr" ? "Régénérer" : "Regenerate"}
                </Button>
              ) : (
                <Button
                  size="sm"
                  variant="outline"
                  onPress={() =>
                    update((draft) => {
                      draft.server.token = tokenValue();
                    })
                  }
                >
                  <DeckIcon name="lock" size={15} />
                  {locale === "fr" ? "Activer et générer" : "Enable and generate"}
                </Button>
              )}
            </div>
          </div>
        )}
      </section>
    </div>
  );
}

function tokenValue(): string {
  const bytes = crypto.getRandomValues(new Uint8Array(24));
  return Array.from(bytes, (value) => value.toString(16).padStart(2, "0")).join("");
}

function PairedDevices({ devices, locale }: { devices: AgentState["paired_devices"]; locale: Locale }) {
  const [revoking, setRevoking] = useState<string | null>(null);
  const [revoked, setRevoked] = useState<Set<string>>(() => new Set());
  const visible = devices.filter((device) => !revoked.has(device.id));
  const revoke = (device: AgentState["paired_devices"][number]) => {
    setRevoking(device.id);
    void agentApi
      .revokePairedDevice(device.id)
      .then(() => {
        setRevoked((current) => new Set(current).add(device.id));
        toast.success(locale === "fr" ? "Accès de la console révoqué" : "Console access revoked");
      })
      .catch((error: Error) => toast.danger(error.message))
      .finally(() => setRevoking(null));
  };
  return (
    <section className="settings-card">
      <div className="setting-row">
        <div className="setting-icon">
          <DeckIcon name="lock" />
        </div>
        <div>
          <h3>{locale === "fr" ? "Consoles autorisées" : "Authorized consoles"}</h3>
          <p>
            {locale === "fr"
              ? "Chaque console utilise désormais un secret distinct, révocable sans déconnecter les autres."
              : "Each console now uses a separate credential that can be revoked independently."}
          </p>
        </div>
      </div>
      {visible.length === 0 ? (
        <p className="paired-device-empty">
          {locale === "fr"
            ? "Aucune console appairée individuellement."
            : "No individually paired console yet."}
        </p>
      ) : (
        <div className="paired-device-list">
          {visible.map((device) => (
            <div className="paired-device-row" key={device.id}>
              <div style={{ display: "flex", alignItems: "center", gap: "12px" }}>
                <ConsoleConnectionIcon connected size={24} />
                <div>
                  <strong>{formatDeviceName(device.name)}</strong>
                  {device.last_seen && (
                    <small>
                      {locale === "fr"
                        ? `Dernière connexion : ${new Date(device.last_seen).toLocaleString("fr-FR")}`
                        : `Last seen: ${new Date(device.last_seen).toLocaleString("en-US")}`}
                    </small>
                  )}
                </div>
              </div>
              <Button
                size="sm"
                variant="outline"
                isDisabled={revoking === device.id}
                onPress={() => revoke(device)}
              >
                {revoking === device.id
                  ? locale === "fr"
                    ? "Révocation…"
                    : "Revoking…"
                  : locale === "fr"
                    ? "Révoquer"
                    : "Revoke"}
              </Button>
            </div>
          ))}
        </div>
      )}
    </section>
  );
}
