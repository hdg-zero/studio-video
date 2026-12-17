# Contribuer à Chronophone

Rapports de bogues, idées, documentation et code sont les bienvenus.

## Signaler un bogue ou proposer une idée

Ouvrez une _issue_ en précisant ce que vous avez lancé (commande complète), ce que vous attendiez, et `chronophone --version`. Pour un écart avec la version TypeScript, donnez la même commande lancée avec les deux outils.

**Ne collez jamais de clé d'API** (OpenRouter, Brave, Tavily) dans une _issue_, un journal ou une capture. Une faille de sécurité se signale en privé : voir [SECURITY.md](SECURITY.md).

## Préparer l'environnement

Prérequis : Linux, [rustup](https://rustup.rs), ffmpeg. Pour la suite de parité : le studio TypeScript 1.8.1 construit (`npm run build`), avec ses `node_modules`.

```bash
cargo xtask check                                    # format, clippy -D warnings, tests, cargo deny s'il est installé
STUDIO_ORACLE_HOME=/chemin/du/studio cargo xtask parity    # parité et tests différentiels contre la version TypeScript
```

Aucune clé n'est nécessaire : les tests n'appellent aucune API, ils utilisent des faux serveurs locaux.

## Proposer une modification

1. Partez de `main` à jour et créez une branche par sujet (une par phase du plan de migration).
2. Respectez [docs/development.md](docs/development.md) : pas d'`unsafe`, clippy pédantique propre, éléments publics documentés, commentaires en anglais, documentation en français.
3. Ajoutez ou adaptez les tests. Une commande portée a son cas dans la suite de parité.
4. Mettez à jour la documentation et `CHANGELOG.md` dans le même changement ; un écart volontaire avec la version TypeScript va dans `docs/parity-backlog.md`.
5. Vérifiez que `cargo xtask check` passe (et `cargo xtask parity` pour une commande portée), puis ouvrez une _pull request_ qui explique le _pourquoi_ et comment vous l'avez vérifié. La CI (GitHub Actions, [`.github/workflows/ci.yml`](.github/workflows/ci.yml)) relance `cargo xtask check` sur chaque _pull request_ ; les suites de parité, qui demandent le studio TypeScript, restent à lancer en local.

## Points d'attention

- **Compatibilité des fichiers** : `timeline.json`, `voice/manifest.json`, `mix.json` et les capsules sont lus par les deux outils et entrent dans des empreintes de cache. Écrivez-les avec `chronophone_core::json`, qui reproduit `JSON.stringify`.
- **Fichiers générés** : ne versionnez ni voix (`voice/`), ni cache (`.studio/`), ni rendus (`out/`, `*.mp4`).

## Licence des contributions

Le projet est sous [licence Apache 2.0](LICENSE). En proposant une contribution, vous acceptez qu'elle soit distribuée sous cette même licence (section 5 de la licence).
