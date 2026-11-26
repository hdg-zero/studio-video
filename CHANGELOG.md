# Historique

Le format suit celui du studio TypeScript : ce qui change pour l'utilisateur d'abord. Chaque préversion a une section « Migration Rust » : périmètre, écarts acceptés, mesures, état du portage des scènes.

## 2.0.0-alpha.1 — 2026-11-26

Première préversion : fondations et commandes sans rendu (phase P1 du [plan](docs/migration-rust.md)). Oracle : studio TypeScript 1.8.1.

- **Commandes portées** : `new`, `short`, `projects`, `status`, `timeline`, `tts`, `voices`, `clean`, `schema`, `help`, avec `--json`, `--verbose`, Ctrl+C (arrêt propre, second Ctrl+C immédiat, code 130). Mêmes textes, mêmes messages d'erreur, mêmes fichiers que la version TypeScript.
- **Binaire `studio-rs`**, qui cohabite avec `studio` ; `studio-rs --version` affiche la version et le commit.
- **Validation de `capsule.json`** identique à celle de zod 4 : mêmes messages en français, même ordre, mêmes valeurs par défaut ; `studio-rs schema` écrit le même `schemas/capsule.schema.json` à l'octet.
- **Fichiers compatibles** : `timeline.json`, `voice/manifest.json` et les capsules écrites par `new` et `short` sont identiques à ceux de la version TypeScript (format des nombres de JavaScript, ordre des clés, empreintes sha256). Un projet passe d'un outil à l'autre sans rien régénérer ni payer.
- **Voix** : après un échec, aucune nouvelle requête n'est lancée et les clips en cours de génération sont attendus et gardés en cache (la version TypeScript pouvait payer des clips sans les inscrire au manifeste).

### Migration Rust

- **Crates** : `studio-core` (capsule, validation, timeline, état, projets courts, modèle), `studio-tts` (OpenRouter, Fish Audio), `studio-cli` (binaire), `xtask` (`check`, `parity`, `schema`).
- **Parité vérifiée** contre l'oracle : 122 cas de validation (erreurs et capsules normalisées) ; 3 000 capsules aléatoires (erreurs, capsule normalisée, `timeline.json`) ; 63 lignes de commande rejouées dans un même dossier par les deux outils (sorties, code de sortie, fichiers écrits) ; `status`, `timeline` et `short` sur les 15 projets de la version TypeScript (75 exécutions). Aucun écart.
- **Voix** : testées uniquement contre de faux serveurs locaux (requête, clé, cache, reprise après erreur 503, erreurs 4xx définitives, rééchantillonnage, manifeste) ; sur un projet en cache, `tts` n'émet aucune requête.
- **Écarts acceptés** (détail dans [docs/parity-backlog.md](docs/parity-backlog.md)) : texte de la cause des erreurs de lecture JSON et d'entrées-sorties ; `tts --check` refusé avant toute requête jusqu'à la phase P2 ; `STUDIO_OPENROUTER_URL` et `STUDIO_FISH_URL` pour les tests.
- **Pas encore fait** : mesures de référence et prototypes S1 à S6 de la phase P0, qui demandent la machine de référence (GPU) ; le modèle de projet copie encore les scènes TypeScript (scènes Rust en P3).
- **Scènes portées** : aucune (P3 et P6).
