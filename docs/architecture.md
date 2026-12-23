# Architecture

Chronophone transforme un dossier de projet (`capsule.json`, `scenes/`, `media/`) en vidéo. Chaque étape lit et écrit des fichiers ; les interfaces ne font que lancer ces étapes. Le rôle de chaque crate est dans [development.md](development.md#organisation), les raisons des choix dans les [ADR](adr/README.md).

## De la capsule à la vidéo

```mermaid
flowchart LR
  capsule[capsule.json] --> tts[tts : voix]
  tts --> timeline[timeline]
  capsule --> timeline
  timeline --> music[music : musique et mixage]
  tts --> music
  timeline --> render[render]
  scenes[scenes/*.rs] --> build[build : bibliothèque native]
  build --> render
  media[media/, styles.css] --> render
  render --> chunks[morceaux en cache]
  chunks --> mux[assemblage ffmpeg]
  music --> mux
  mux --> video[out/Titre.mp4]
```

| Étape      | Produit                               | Crate                                   |
| ---------- | ------------------------------------- | --------------------------------------- |
| `tts`      | `voice/<id>.pcm`, `manifest.json`     | `chronophone-tts` (seul appel payant)   |
| `timeline` | `.studio/timeline.json`               | `chronophone-core`                      |
| `music`    | `.studio/audio/`                      | `chronophone-audio`                     |
| `build`    | `.studio/scenes/<empreinte>.so`       | `chronophone-scenes`                    |
| `render`   | `.studio/chunks/`, `out/`             | `chronophone-render`                    |

La voix pilote la timeline : un segment dure amorce + voix + respiration, arrondi à l'image supérieure.

## Le rendu d'une image

1. **Scène** : la bibliothèque du projet, chargée derrière une ABI C versionnée, pose le monde à l'instant `t` et rend une liste de dessin (`chronophone-scene`, `chronophone-scene-abi`).
2. **Image 3D** : `chronophone-gfx` (wgpu) la dessine sur le GPU, puis relit les pixels. Étape sautée quand un plan sans code couvre l'image.
3. **Calque 2D** : `chronophone-overlay` (tiny-skia, sur le processeur) peint les plans sans code, la vignette, les titres, les sous-titres et les fondus.
4. **Encodage** : les pixels RGBA vont à un processus ffmpeg par morceau.

Une image est une fonction pure de `t` : les workers se partagent les morceaux dans n'importe quel ordre. Chaque worker a deux fils, l'un pour les étapes 1 et 2, l'autre pour 3 et 4. Le GPU est partagé.

Le cache des morceaux est décrit dans [performance.md](performance.md#le-cache) et l'[ADR 0026](adr/0026-cache-en-temps-local.md).

## Les interfaces

`chronophone-pipeline` expose les étapes à trois appelants : la ligne de commande (`chronophone-cli`), l'application de bureau (`chronophone-app`, egui) et le serveur (`chronophone-server`, axum) avec son interface web (`chronophone-ui`, Leptos). `chronophone-studio` porte ce qu'elles partagent hors HTTP : file de travaux, surveillance des fichiers, aperçu. L'assistant (`chronophone-ai`) propose des modifications, vérifiées par le schéma et par `cargo check` avant d'être montrées.

## Limites de confiance

- Les scènes sont du code natif exécuté dans le processus, avec les droits de l'utilisateur. N'ouvrir que des projets de confiance et relire les scènes que l'assistant propose. L'interdiction d'`unsafe` protège des erreurs, pas d'un code malveillant.
- `chronophone ui` n'a pas d'authentification : il écoute sur `127.0.0.1` et vérifie l'hôte et l'origine des requêtes.
- Les clés d'API se lisent dans l'environnement et ne s'écrivent nulle part.
