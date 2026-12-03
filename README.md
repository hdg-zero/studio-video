# Studio vidéo (Rust)

Réécriture native, en Rust de bout en bout, du studio de capsules vidéo narrées (version TypeScript 1.8.1). Une capsule est écrite dans `capsule.json` ; le studio produit la voix off, la timeline, la musique et la vidéo.

**État : `2.0.0-alpha.7`, phase P7 du [plan de migration](docs/migration-rust.md).** Toutes les commandes sont portées, sans navigateur ni Python : mêmes fichiers, au même octet, que la version TypeScript pour les étapes sans image, même musique échantillon pour échantillon, scènes écrites en Rust et rendues sur le GPU, incrustations et vidéo natives, serveur de l'interface et aperçu rendu par le serveur. Restent le front-end en Rust (P8 ; d'ici là, celui de la version TypeScript) et l'assistant (P9) ; les deux outils s'utilisent sur les mêmes projets.

## Prérequis

- Linux, [rustup](https://rustup.rs) (la chaîne est épinglée par `rust-toolchain.toml`) ;
- ffmpeg et ffprobe : encodage des vidéos, rééchantillonnage des voix, normalisation du mixage (EBU R128) ;
- un GPU Vulkan ou OpenGL (sinon rendu logiciel, plus lent) ;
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
| `build <projet>`                                             | compile les scènes Rust du projet                       |
| `stills <projet> [t…] [--layer 3d\|ui\|all]`                 | quelques images et une planche contact                  |
| `render <projet> [--draft] [--only] [-j] [--gpu] [--codec]`  | vidéo MP4, en parallèle, avec cache par morceaux        |
| `make <projet> [options de render]`                          | voix (avec une clé), timeline, musique, rendu           |
| `check <vidéo> t…`, `doctor`                                 | images de la vidéo finale ; vérification de l'installation |
| `preview <projet> [--port 8124]`                             | aperçu dans le navigateur, rechargé à chaque modification |
| `ui [--port 8123] [--host 127.0.0.1]`                        | interface web                                           |
| `clean <projet>`, `schema`, `help [commande]`                | cache, schéma JSON de `capsule.json`, aide              |

Toutes acceptent `--json` (stdout ne contient alors qu'un document JSON, le résultat ou `{"error": …}`) et `--verbose`. Codes de sortie : `0`, `1` en erreur, `130` interrompu. Le contrat est celui de la version TypeScript, décrit dans [AGENTS.md](AGENTS.md).

`ui` sert, jusqu'à la phase P8, le front-end de la version TypeScript : construire `packages/ui` du studio TypeScript (`npm run build`) et désigner `packages/ui/dist` par `STUDIO_UI_DIST`. L'assistant de l'interface répond qu'il n'est pas encore porté (phase P9).

## Développement

```bash
cargo xtask check                                   # format, clippy, tests (et cargo deny s'il est installé)
STUDIO_ORACLE_HOME=/chemin/du/studio cargo xtask parity   # parité contre la version TypeScript
```

Voir [docs/development.md](docs/development.md) et [CONTRIBUTING.md](CONTRIBUTING.md). Documentation : [docs/README.md](docs/README.md). Historique : [CHANGELOG.md](CHANGELOG.md).

## Licence

[Apache 2.0](LICENSE).
