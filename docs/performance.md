# Performances

## Activer le GPU

`chronophone doctor` affiche l'adaptateur qu'un rendu utilisera. « Rasteriseur logiciel » veut dire que Vulkan et OpenGL n'ont trouvé aucun GPU : le rendu fonctionne, mais plus lentement.

Sous Arch Linux :

| Matériel        | Paquets                                                                     |
| --------------- | --------------------------------------------------------------------------- |
| AMD             | `mesa`, `vulkan-icd-loader`, `vulkan-radeon`                                |
| Intel           | `mesa`, `vulkan-icd-loader`, `vulkan-intel`                                 |
| NVIDIA          | `vulkan-icd-loader`, `nvidia-utils`                                         |
| Rendu logiciel  | `vulkan-swrast` (`--gpu cpu` et la suite de tests)                          |

`--gpu gpu` refuse de rendre sans GPU, au lieu de se rabattre sur le processeur.

## Ce que coûte une image

```bash
cargo xtask bench projects/studio-demo            # tableau par segment, ms par image
cargo xtask bench projects/studio-demo --json     # pour garder et comparer les mesures
```

Le projet doit avoir sa timeline (`chronophone timeline <projet> --estimate` suffit). Chaque étape est mesurée seule ; un rendu les fait se chevaucher sur plusieurs workers, et son débit est celui que `chronophone render` affiche.

Mesures du 2026-12-23 sur `studio-demo` en 1080p, dans un conteneur à 4 cœurs **sans GPU** (llvmpipe). Elles servent à comparer des versions, pas à prévoir le débit d'une machine équipée d'un GPU :

| Étape                                       | Avant (ms) | Après (ms) |
| ------------------------------------------- | ---------- | ---------- |
| Scène (code du projet)                      | 0,1 à 1    | inchangé   |
| Calque 2D, segment ordinaire                | 13         | 8          |
| Calque 2D, clip vidéo                       | 35         | 29         |
| Calque 2D, image fixe en mouvement          | 104        | 30         |
| Encodage x264 `medium`, temps processeur    | 62         | inchangé   |

L'encodage domine le temps processeur : `--draft` (720p, `veryfast`) pour les essais, `--codec vaapi` ou `nvenc` pour déléguer au matériel (à qualité égale, fichiers plus gros).

## Le cache

Un rendu est découpé en morceaux de 90 images au plus, qui ne franchissent jamais une limite de segment. Un morceau est refait quand change ce qui se voit dans son segment ([ADR 0026](adr/0026-cache-en-temps-local.md)).

| Changement                                           | Images refaites                                                                       |
| ---------------------------------------------------- | ------------------------------------------------------------------------------------- |
| Texte d'un segment                                   | ce segment ; ceux qui le suivent aussi si leur scène suit l'horloge de la vidéo       |
| Scène d'un segment                                   | ce segment, et le générique s'il la reprend                                           |
| Module partagé (`scenes/shared.rs`)                  | les scènes qui l'utilisent                                                            |
| `scenes/lib.rs`                                      | tous les segments où la 3D se voit                                                    |
| `styles.css`, titre, `look`, format                  | tout                                                                                  |
| Musique, `subtitles.srt` ou `track`, conteneur       | rien : seul l'assemblage est refait                                                   |
| Mise à jour de Chronophone qui touche au dessin      | tout, une fois                                                                        |

Pour que retoucher une phrase ne refasse que son segment :

- les plans qui couvrent l'image (image, vidéo, dégradé, motif) en profitent toujours ;
- pour les scènes 3D, mettre `"timing": { "clock": "segment" }` (réglage « Horloge des mouvements lents »). Les dérives lentes repartent alors de zéro à chaque segment : le fondu au noir le masque, mais une scène continue d'un segment à l'autre sans fondu préfère `video`.

`chronophone render` annonce le nombre de morceaux en cache avant de commencer. Un rendu interrompu reprend où il en était.
