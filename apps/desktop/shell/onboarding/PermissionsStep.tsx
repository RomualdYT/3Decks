import type { Locale } from "../../frontend/src/app/types";
import { DeckIcon } from "../../frontend/src/components/DeckIcon";
import { notificationPermissionError } from "../../frontend/src/utils/notificationPermission";
import { type Copy, type PermissionStatus } from "./model";

type Props = {
  copy: Copy;
  isMac: boolean;
  isWindows: boolean;
  locale: Locale;
  features: Record<string, boolean>;
  openPermission: (permission: string) => Promise<void>;
  permissions: PermissionStatus | null;
  requestWindowsNotifications: () => Promise<void>;
};

export function PermissionsStep({
  copy,
  isMac,
  isWindows,
  locale,
  features,
  openPermission,
  permissions,
  requestWindowsNotifications,
}: Props) {
  return (
    <div className="onboarding-columns">
      <div className="onboarding-copy">
        <div className="onboarding-title">
          <span>4</span>
          <div>
            <h1>
              {isMac
                ? copy("Autorisations macOS", "macOS permissions")
                : isWindows
                  ? copy("Accès Windows", "Windows access")
                  : copy("Autorisations système", "System permissions")}
            </h1>
            <p className="onboarding-lead">
              {copy(
                "3Decks demande seulement les accès nécessaires aux fonctions choisies.",
                "3Decks only asks for access needed by your selected features.",
              )}
            </p>
          </div>
        </div>
        <div className="onboarding-permission-list">
          <PermissionRow
            icon="wifi"
            title={copy("Réseau local", "Local network")}
            description={copy(
              "Connexion à la console sur votre Wi‑Fi.",
              "Connect to your console over Wi‑Fi.",
            )}
            status={
              permissions?.local_network
                ? copy("Serveur actif", "Server active")
                : copy("En attente", "Waiting")
            }
            tone={permissions?.local_network ? "good" : "quiet"}
          />
          {isMac && (
            <>
              <PermissionRow
                icon="keyboard"
                title={copy("Accessibilité", "Accessibility")}
                description={copy("Raccourcis et sélection de fenêtres.", "Shortcuts and window selection.")}
                status={
                  permissions?.accessibility
                    ? copy("Autorisé", "Allowed")
                    : copy("À autoriser", "Needs access")
                }
                tone={permissions?.accessibility ? "good" : "warning"}
                action={
                  !permissions?.accessibility ? copy("Ouvrir les réglages", "Open settings") : undefined
                }
                onAction={() => void openPermission("accessibility")}
              />
              <PermissionRow
                icon="gear"
                title={copy("Automatisation", "Automation")}
                description={copy("Contrôle de Spotify et Apple Music.", "Control Spotify and Apple Music.")}
                status={copy("Au premier usage", "On first use")}
                tone="quiet"
              />
              {features.notifications && (
                <PermissionRow
                  icon="lock"
                  title={copy("Accès complet au disque", "Full Disk Access")}
                  description={copy("Lecture des notifications macOS.", "Read macOS notifications.")}
                  status={
                    permissions?.notifications.available
                      ? copy("Disponible", "Available")
                      : copy("À vérifier", "Check access")
                  }
                  tone={permissions?.notifications.available ? "good" : "warning"}
                  action={copy("Ouvrir les réglages", "Open settings")}
                  onAction={() => void openPermission("notifications")}
                />
              )}
            </>
          )}
          {isWindows && features.notifications && (
            <PermissionRow
              icon="bell"
              title={copy("Accès aux notifications", "Notification access")}
              description={
                notificationPermissionError(
                  permissions?.notifications.access,
                  permissions?.notifications.error,
                  locale,
                ) ||
                copy(
                  "Autorisez 3Decks à lire les notifications conservées dans le centre Windows.",
                  "Allow 3Decks to read notifications retained in Windows Notification Center.",
                )
              }
              status={
                permissions?.notifications.access === "Allowed"
                  ? copy("Autorisé", "Allowed")
                  : permissions?.notifications.access === "Denied"
                    ? copy("Refusé", "Denied")
                    : permissions?.notifications.access === "Unavailable"
                      ? copy("Nécessite un paquet compatible", "Requires a compatible package")
                      : copy("À autoriser", "Needs access")
              }
              tone={
                permissions?.notifications.access === "Allowed"
                  ? "good"
                  : permissions?.notifications.access === "Unavailable"
                    ? "quiet"
                    : "warning"
              }
              action={
                permissions?.notifications.access === "Unspecified"
                  ? copy("Autoriser", "Allow")
                  : permissions?.notifications.access === "Denied"
                    ? copy("Ouvrir les réglages", "Open settings")
                    : undefined
              }
              onAction={
                permissions?.notifications.access === "Denied"
                  ? () => void openPermission("notifications")
                  : () => void requestWindowsNotifications()
              }
            />
          )}
          {isWindows && (
            <PermissionRow
              icon="keyboard"
              title={copy("Contrôles Windows", "Windows controls")}
              description={copy(
                "Audio, médias et raccourcis utilisent les API Windows. Certaines applications peuvent limiter la focalisation ou les touches simulées.",
                "Audio, media and shortcuts use Windows APIs. Some applications may limit focus or simulated keys.",
              )}
              status={copy("Aucun accès à accorder", "No extra permission")}
              tone="quiet"
            />
          )}
        </div>
      </div>
      <div className="onboarding-visual onboarding-permission-panel">
        <div className="onboarding-settings-symbol">
          <DeckIcon name="gear" size={94} />
          <span>
            <DeckIcon name="check" size={38} />
          </span>
        </div>
        <strong>
          {isMac
            ? copy("Un redémarrage peut être nécessaire.", "A restart may be required.")
            : copy("Vous gardez le contrôle.", "You stay in control.")}
        </strong>
        <p>
          {isMac
            ? copy(
                "macOS peut demander de quitter puis rouvrir 3Decks. Votre progression sera conservée.",
                "macOS may ask you to quit and reopen 3Decks. Your progress will be saved.",
              )
            : isWindows
              ? copy(
                  "Windows peut demander l’accès au réseau local. Si vous changez une autorisation, revenez ici pour vérifier son état.",
                  "Windows may ask for local network access. If you change a permission, return here to check its status.",
                )
              : copy(
                  "Vous pourrez revoir les fonctions et les accès dans les réglages.",
                  "You can review features and access in Settings.",
                )}
        </p>
      </div>
    </div>
  );
}

function PermissionRow({
  icon,
  title,
  description,
  status,
  tone,
  action,
  onAction,
}: {
  icon: string;
  title: string;
  description: string;
  status: string;
  tone: "good" | "warning" | "quiet";
  action?: string;
  onAction?: () => void;
}) {
  return (
    <div className="onboarding-permission">
      <span className="onboarding-permission-icon">
        <DeckIcon name={icon} size={25} />
      </span>
      <div>
        <strong>{title}</strong>
        <small>{description}</small>
      </div>
      <div className="onboarding-permission-actions">
        <span className={`onboarding-permission-status is-${tone}`}>{status}</span>
        {action && (
          <button type="button" onClick={onAction}>
            {action}
          </button>
        )}
      </div>
    </div>
  );
}
