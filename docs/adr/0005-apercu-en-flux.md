# 0005. Aperçu en flux

**Statut** : Proposée (à confirmer par le prototype S6)

## Contexte

L'aperçu du studio TypeScript exécute les scènes dans le navigateur. Les scènes Rust natives ne tournent pas dans une page.

## Décision

L'aperçu est rendu par le moteur Rust côté serveur et envoyé à la page en images sur WebSocket, calées sur un élément `<audio>`.

## Options écartées

Compiler les scènes en wasm pour la page : deux cibles à maintenir pour chaque scène.

## Conséquences

Latence visée < 50 ms et 30 images/s en 720p ; l'aperçu consomme le GPU du serveur.
