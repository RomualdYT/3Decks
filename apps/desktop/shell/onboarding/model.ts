export type Copy = (french: string, english: string) => string;
export type FeatureKey =
  | "lyrics_online"
  | "media"
  | "windows"
  | "system_stats"
  | "notifications"
  | "media_artwork";
export type PermissionStatus = {
  platform: string;
  local_network: boolean;
  accessibility: boolean;
  notifications: { access?: string; available?: boolean; enabled?: boolean; error?: string };
  automation: string;
};

export const featureRows: {
  key: FeatureKey;
  icon: string;
  fr: string;
  en: string;
  descriptionFr: string;
  descriptionEn: string;
}[] = [
  {
    key: "media",
    icon: "play",
    fr: "Contrôles multimédias",
    en: "Media controls",
    descriptionFr: "Lecture et volume de votre musique.",
    descriptionEn: "Playback and volume for your music.",
  },
  {
    key: "lyrics_online",
    icon: "music",
    fr: "Paroles synchronisées",
    en: "Synced lyrics",
    descriptionFr:
      "Paroles synchronisées. Envoie le titre, l’artiste, l’album et la durée à LRCLIB pour les rechercher.",
    descriptionEn: "Synced lyrics. Sends the title, artist, album and duration to LRCLIB to find them.",
  },
  {
    key: "windows",
    icon: "app",
    fr: "Applications ouvertes",
    en: "Open applications",
    descriptionFr: "Affichez et sélectionnez vos fenêtres.",
    descriptionEn: "View and select your windows.",
  },
  {
    key: "system_stats",
    icon: "status",
    fr: "Statistiques système",
    en: "System statistics",
    descriptionFr: "CPU, mémoire et stockage sur la console.",
    descriptionEn: "CPU, memory and storage on the console.",
  },
  {
    key: "notifications",
    icon: "bell",
    fr: "Notifications",
    en: "Notifications",
    descriptionFr: "Consultez les alertes récentes du système.",
    descriptionEn: "See recent system alerts.",
  },
  {
    key: "media_artwork",
    icon: "artwork",
    fr: "Pochettes d’album",
    en: "Album artwork",
    descriptionFr: "Affichez la pochette du morceau en cours.",
    descriptionEn: "Show artwork for the current track.",
  },
];
