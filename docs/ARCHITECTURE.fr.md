# Architecture de l’application

[Documentation](README.fr.md) · [English](ARCHITECTURE.md)

3Decks comprend l’application de bureau Tauri et le client C sur la 3DS. Le processus de bureau héberge le serveur réseau local, les intégrations système, la configuration et le menu système. Sa WebView affiche l’éditeur React ; fermer cette fenêtre laisse le processus et la connexion à la console actifs.

## Repères dans le code

| Dossier | Responsabilité |
|---|---|
| [`apps/desktop/frontend/src/`](../apps/desktop/frontend/src/) | Éditeur, réglages, traductions, composants et types de l’API |
| [`apps/desktop/shell/`](../apps/desktop/shell/) | Entrée Tauri, assistant initial, adaptateur de commandes et styles |
| [`apps/desktop/src-tauri/src/app/`](../apps/desktop/src-tauri/src/app/) | Configuration, appairage, progression de l’assistant, fenêtres et menu système |
| [`apps/desktop/src-tauri/src/transport/`](../apps/desktop/src-tauri/src/transport/) | Découverte UDP, sessions TCP et messages 3DS |
| [`apps/desktop/src-tauri/src/features/`](../apps/desktop/src-tauri/src/features/) | OBS, paroles, pochettes, télémétrie, notifications et extensions |
| [`apps/desktop/src-tauri/src/platform/`](../apps/desktop/src-tauri/src/platform/) | Adaptateurs audio, clavier, médias, fenêtres et système par OS |
| [`apps/console/source/`](../apps/console/source/) | Interface console, entrées, réseau et protocole |

L’éditeur utilise la frontière typée `apps/desktop/frontend/src/api/client.ts`. Dans le build de bureau, elle aboutit à `apps/desktop/shell/tauri-api.ts`, qui appelle les commandes Rust. L’adaptateur HTTP du frontend est isolé pour développer l’éditeur partagé et n’est pas inclus dans le paquet Tauri. Une nouvelle fonction de bureau doit passer par l’adaptateur Rust plutôt que par un appel HTTP ajouté au composant React.

## Connexion et état

1. Le bureau lance des tâches Tokio pour la découverte UDP sur 38122 et le serveur TCP sur 38123, indépendamment de la WebView.
2. La console découvre l’ordinateur ou utilise une adresse saisie manuellement. Chaque message TCP contient une longueur JSON sur quatre octets big-endian, puis le JSON. Le [protocole](PROTOCOL.fr.md) précise les limites et les messages.
3. Une nouvelle console saisit le code à six chiffres de l’application. Le bureau conserve une empreinte de son identifiant dans ses données locales ; une console reconnue se reconnecte avec lui.
4. Le bureau valide l’action, appelle l’adaptateur concerné et renvoie l’état ou le résultat. L’enregistrement d’une page augmente la révision et diffuse la nouvelle disposition aux consoles connectées.

Le réseau doit être de confiance : le transport n’est pas chiffré. Voir [Sécurité](SECURITY.fr.md). La configuration et la progression de l’assistant sont stockées séparément. L’assistant reprend à l’étape enregistrée après une relance.

## Activité en arrière-plan

La collecte de l’état du PC, la liste des fenêtres et les interrogations périodiques des extensions s’arrêtent quand aucune console n’est connectée et que l’éditeur est fermé ou réduit. La découverte réseau et les connexions restent disponibles. Une connexion ou la restauration de la fenêtre relance la collecte. Réduire conserve le brouillon en mémoire. Fermer libère la WebView.

Sous Windows, un thread dédié conserve les abonnements audio et multimédias pendant l’activité. Les événements Win32 déclenchent la mise à jour des fenêtres. Des lectures périodiques compensent les événements manqués. Réduire l’éditeur demande à WebView2 de suspendre la page si le moteur le permet. Après cinq minutes de réduction continue, Windows peut libérer la WebView si l’éditeur a confirmé que son état est récupérable. Une sauvegarde en cours, un dialogue ouvert ou l’absence de réponse empêchent cette libération. Rouvrez l’éditeur depuis la zone de notification pour retrouver le brouillon, la page et la sélection. Le processus Rust conserve ces données en mémoire uniquement. Quitter 3Decks supprime le brouillon.

L’éditeur Tauri visible regroupe les changements pendant 500 ms et demande les champs modifiés depuis la dernière révision reçue. Le bureau renvoie l’état complet si la révision diffère de celle qu’il attend. L’éditeur vérifie également l’état toutes les 30 secondes et à la réouverture. Le client HTTP conserve son intervalle de quatre secondes.

Une tâche indépendante écoute les notifications autorisées via `NotificationChanged` sous Windows. Elle vérifie aussi la liste toutes les 30 secondes. Si les événements sont indisponibles, elle vérifie la liste toutes les 5 secondes en activité et toutes les 30 secondes au repos. La console reçoit le dernier résultat disponible sans attendre cette lecture. L’agent envoie un état complet à la connexion, puis lors de la première mise à jour qui suit chaque période de 30 secondes. Entre deux envois complets, il omet les champs inchangés que la console sait conserver.

## Frontières des plateformes

Le flux commun se trouve dans `features/` ou `platform/system.rs` ; les appels propres aux OS restent sous `platform/macos/` et `platform/windows/`. Les opérations bloquantes utilisent le pool de tâches bloquantes de Tokio lorsque nécessaire. macOS utilise CoreAudio, Quartz et Apple Events. Windows utilise WASAPI, GSMTC, WinRT, `SendInput` et les API Win32. Les limites sont précisées dans la [matrice des plateformes](../apps/desktop/PLATFORM_STATUS.md) et le [plan d’essais Windows](../apps/desktop/docs/WINDOWS_TEST_PLAN.md). La distribution Linux viendra plus tard.

Les extensions natives sont des paquets approuvés utilisant un protocole JSON Lines borné. Leur [SDK](../apps/desktop/extension-sdk/README.md) définit le manifeste et le cycle de vie. Elles s’exécutent avec les droits de l’utilisateur.

Chaque extension possède sa tâche et sa file de commandes bornée. Le polling
publie des instantanés en cache ; les actions d'extension libèrent le verrou
global des actions avant d'attendre leur processus. Le catalogue possède sa
propre révision pour actualiser les choix sans remplacer les pages non enregistrées.
Voir le [cycle de vie du SDK](../apps/desktop/extension-sdk/README.md#protocol-and-lifecycle).

## Builds et mises à jour

Le [workflow qualité](../.github/workflows/quality.yml) vérifie l’éditeur, Rust, la documentation et la console. Un tag de version lance le [workflow de release candidate](../.github/workflows/release.yml) et crée une Release GitHub en brouillon. Le [workflow de publication](../.github/workflows/publish-release.yml), déclenché manuellement, revérifie les artefacts puis publie le brouillon ; les responsables du dépôt doivent configurer des approbateurs sur l’environnement `production`. Avec une clé publique intégrée, l’éditeur recherche une mise à jour après son ouverture ou sur demande dans les réglages. Il consulte `latest.json` sur GitHub ; l’installation déclenchée par l’utilisateur vérifie la signature et redémarre l’application. La clé publique doit être intégrée lors du build de release. Voir la [procédure de publication](RELEASE.fr.md) et ses validations restantes.
