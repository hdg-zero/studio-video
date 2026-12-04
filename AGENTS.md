# Guide pour les agents (Claude et autres)

Ce dépôt est Chronophone, le studio de capsules vidéo narrées réécrit en Rust (version 2). Lire d'abord [docs/migration-rust.md](docs/migration-rust.md) (le plan, ses décisions D1 à D8 et ses phases) et [docs/parity-backlog.md](docs/parity-backlog.md) (écarts et rattrapage de la version TypeScript).

## Démarrer

```bash
cargo build                    # binaire target/debug/chronophone
cargo xtask check              # avant de livrer : format, clippy -D warnings, tests
STUDIO_ORACLE_HOME=… cargo xtask parity   # parité contre le studio TypeScript construit
```

## Règles de sortie (contrat stable, identique à la version TypeScript)

- `--json` sur n'importe quelle commande : stdout ne contient qu'un document JSON (le résultat, ou `{"error": "…"}`). Les messages pour humains vont sur stderr.
- Codes de sortie : `0` succès, `1` erreur, `130` interrompu (SIGINT/SIGTERM).
- SIGINT ou SIGTERM arrêtent proprement l'étape en cours ; le travail déjà fait reste en cache.
- Les messages d'erreur disent quoi faire ensuite.

## Règles du dépôt

- **Parité d'abord.** Une commande portée produit les mêmes sorties et les mêmes fichiers, à l'octet, que la version TypeScript de référence. Tout écart volontaire est écrit dans `docs/parity-backlog.md` avec sa raison. Un changement de la version TypeScript devient une entrée de ce registre.
- **Jamais d'API payante sans accord explicite du mainteneur** (OpenRouter, voix, assistant). Les tests utilisent des faux serveurs (`CHRONOPHONE_OPENROUTER_URL`, `CHRONOPHONE_FISH_URL`, `OPENROUTER_BASE_URL`, `BRAVE_SEARCH_URL`, `TAVILY_SEARCH_URL`) ; les clés ne se lisent que dans l'environnement et ne s'écrivent nulle part.
- **Fichiers compatibles** : tout JSON lu par la version TypeScript s'écrit avec `chronophone_core::json` (nombres et ordre des clés de JavaScript), jamais avec `serde_json::to_string`.
- Le dossier du studio TypeScript n'est jamais modifié par la migration.
- `unsafe` est interdit ; clippy pédantique sans avertissement ; éléments publics documentés.
- Commentaires en anglais dans le code, documentation en français, CHANGELOG et documentation mis à jour dans le même commit que le code.
