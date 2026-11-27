# Studio vidéo (Rust)

Réécriture native, en Rust de bout en bout, du studio de capsules vidéo narrées (version TypeScript 1.8.1). Une capsule est écrite dans `capsule.json` ; le studio produit la voix off, la timeline, la musique et la vidéo.

**État : `2.0.0-alpha.3`, phase P3 du [plan de migration](docs/migration-rust.md).** Les commandes qui ne rendent pas d'image sont portées : mêmes fichiers, au même octet, que la version TypeScript, et la même musique, échantillon pour échantillon, sans Python. Les scènes s'écrivent en Rust et `stills` rend leur couche 3D sans navigateur. Incrustations, vidéo et interface web arrivent dans les phases suivantes ; en attendant, les deux outils s'utilisent sur les mêmes projets.

## Prérequis

- Linux, [rustup](https://rustup.rs) (la chaîne est épinglée par `rust-toolchain.toml`) ;
- ffmpeg, pour rééchantillonner les voix qui n'arrivent pas en 44,1 kHz et normaliser le mixage (EBU R128) ;
- `OPENROUTER_API_KEY` dans l'environnement, seulement pour générer des voix (jamais dans un fichier).

## Installation

```bash
cargo install --locked --path crates/studio-cli   # installe `studio-rs` dans ~/.cargo/bin
studio-rs --version
```

Jusqu'à la bascule (phase P10), le binaire s'appelle `studio-rs` pour cohabiter avec `studio` (TypeScript). `STUDIO_HOME` désigne ce dépôt quand le binaire est installé ailleurs (modèle de projet, schéma) ; `STUDIO_PROJECTS` désigne le dossier des projets.

## Commandes portées

| Commande                                                     | Rôle                                                    |
| ------------------------------------------------------------ | ------------------------------------------------------- |
| `new <nom> [--title] [--dir] [--vertical]`                   | crée un projet depuis `templates/capsule`               |
| `short <projet> [--segments a,b] [--name] [--title] [--dir]` | tire une vidéo verticale courte de quelques segments    |
| `projects`, `status <projet>`                                | liste les projets ; état et prochaine étape d'un projet |
| `tts <projet> [--only] [--force] [--check]`                  | voix off, en parallèle, avec cache par contenu          |
| `voicecheck <projet>`                                        | détecte un clip prononcé par une autre voix             |
| `voices [--lang] [--query] [--n]`                            | cherche une voix fixe dans la bibliothèque Fish Audio   |
| `timeline <projet> [--estimate]`                             | calcule la timeline (la voix pilote les durées)         |
| `music <projet> [--no-voice]`                                | synthétise la musique et la mixe sous la voix           |
| `clean <projet>`, `schema`, `help [commande]`                | cache, schéma JSON de `capsule.json`, aide              |

Toutes acceptent `--json` (stdout ne contient alors qu'un document JSON, le résultat ou `{"error": …}`) et `--verbose`. Codes de sortie : `0`, `1` en erreur, `130` interrompu. Le contrat est celui de la version TypeScript, décrit dans [AGENTS.md](AGENTS.md).

Les autres commandes (`stills`, `render`, `make`, `check`, `doctor`, `preview`, `ui`) répondent qu'elles ne sont pas encore portées et nomment leur phase.

## Développement

```bash
cargo xtask check                                   # format, clippy, tests (et cargo deny s'il est installé)
STUDIO_ORACLE_HOME=/chemin/du/studio cargo xtask parity   # parité contre la version TypeScript
```

Voir [docs/development.md](docs/development.md) et [CONTRIBUTING.md](CONTRIBUTING.md). Documentation : [docs/README.md](docs/README.md). Historique : [CHANGELOG.md](CHANGELOG.md).

## Licence

[Apache 2.0](LICENSE).
