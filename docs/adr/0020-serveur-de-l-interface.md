# 0020. Serveur de l'interface et aperçu en images

**Statut** : Acceptée (2026-12-03, phase P7 ; met en œuvre les ADR 0005 et 0008)

## Contexte

`studio ui` sert l'API JSON, le flux d'événements, les fichiers des projets et l'aperçu ; l'interface TypeScript doit fonctionner telle quelle contre le serveur Rust jusqu'à la phase P8. L'aperçu de la version TypeScript exécutait les scènes dans la page (three.js), ce que ne peuvent pas des scènes natives.

## Décision

- **Trois crates.** `chronophone-protocol` : le contrat (étapes, options, résultats, tâches, lignes de journal, événements, erreurs) et les schémas des requêtes, validés avec les messages de zod (ADR 0012, objets stricts compris) ; sans dépendance au rendu, il servira aussi au front-end Leptos (wasm). `chronophone-pipeline` : `run_action`, les étapes en fonctions de (projet, options, annulation), utilisées par la CLI et par la file de travaux. `chronophone-server` : le serveur.
- **HTTP** : axum 0.8 (hyper), un seul gestionnaire qui reproduit l'aiguillage de `ui/server.ts` (mêmes messages « no route … », mêmes statuts) plutôt que le routeur d'axum. Le JSON sort par `chronophone_core::json::stringify` (nombres comme JavaScript, ADR 0013).
- **File de travaux** : une tâche à la fois, démarrée dès la soumission (la réponse 202 la montre déjà en cours, comme la version TypeScript) ; le journal global (`log::on_event`) alimente le flux SSE, chaque ligne marquée de la tâche en cours ; 50 tâches finies et 2 000 lignes gardées.
- **Aperçu** : la page reçoit des images, pas des scènes. Par projet, un fil de dessin garde la scène instanciée et la couche 2D (les objets GPU restent sur un fil) ; l'adaptateur est partagé par tous les aperçus du processus. La page envoie `{t}` sur un WebSocket et reçoit l'image en JPEG (qualité 85) à la taille du brouillon (720p), une requête en vol à la fois, la plus récente l'emporte. Elle parle au front-end par le même protocole `postMessage` que la page TypeScript (`seek` reçu, `ready` et `error` envoyés) ; seule, elle joue en boucle.
- **Rechargement** : une surveillance du projet (notify, 150 ms de calme) recompile la bibliothèque de scènes quand un `scenes/*.rs` ou `Cargo.toml` change, et refait la timeline (estimée là où manque un clip), la scène et la couche 2D quand `capsule.json`, `styles.css`, le manifeste des voix ou `media/` changent. Chaque rechargement envoie `ready` aux pages, qui redemandent l'instant affiché ; une erreur (capsule invalide, scène qui ne compile pas) envoie `error` et garde le dernier aperçu valide. La page est servie avant la fin de la première compilation.
- **Sécurité** : contrôle de l'hôte (rebinding DNS) et refus des requêtes inter-sites qui modifient, comme la version TypeScript ; en plus, les ouvertures de WebSocket doivent venir de la même origine (un navigateur les autorise d'un site à l'autre), et `studio preview` contrôle aussi l'hôte.
- **Jusqu'à P8** : le front-end est celui de la version TypeScript, construit (`STUDIO_UI_DIST`, défaut `<home>/ui/dist`). **Jusqu'à P9** : `/api/ai/status` répond « indisponible » et les autres routes de l'assistant 503.

## Options écartées

- Flux vidéo (H.264 ou VP8 en continu, WebRTC) : latence d'encodage et de tampon, synchronisation sur le son plus difficile ; les images à la demande suivent l'horloge du front-end (le son), qu'on joue, qu'on se déplace ou qu'on recule.
- PNG : 5 à 10 fois plus lourd que JPEG pour une image d'aperçu.
- Routeur d'axum : les messages d'erreur et l'ordre des contrôles de la version TypeScript auraient été réécrits à la main de toute façon.

## Conséquences

- Mesures (machine de développement à 4 cœurs, rendu logiciel llvmpipe, binaire optimisé, `tout-est-code`) : 58 ms par image 720p en moyenne (17 images/s) ; `ready` 280 à 340 ms après une modification de `capsule.json` (délai de calme compris) ; 0,86 à 0,92 s après une modification de `scenes/shared.rs` (compilation incrémentale de 0,6 s comprise). Sur GPU matériel : à mesurer sur la machine de référence (P0).
- L'aperçu montre l'image du rendu final, au brouillon et au JPEG près (ADR 0008) ; il occupe le GPU du serveur.
- La suite `api_parity` compare les deux serveurs requête par requête ; les écarts restants sont au registre de parité.
