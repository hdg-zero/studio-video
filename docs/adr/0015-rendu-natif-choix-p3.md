# 0015. Rendu natif : choix de mise en œuvre de la phase P3

**Statut** : Acceptée (2026-11-27)

## Contexte

La phase P3 remplace Chromium, three.js et le canevas 2D du navigateur par `chronophone-gfx` (wgpu), `chronophone-canvas2d` et le SDK `chronophone-scene`. Le plan fixe le but (couche 3D sous les seuils, ADR 0003) mais pas plusieurs choix de détail, tranchés ici parce qu'ils expliquent des écarts mesurés.

## Décisions

1. **Canevas 2D sur tiny-skia et rustybuzz** (harfrust et skrifa depuis P10 : rustybuzz et ttf-parser ne sont plus maintenus ; rendu inchangé aux seuils des comparaisons d'images). Les textes sont mis en forme mot par mot (une espace est mise en forme seule, sans crénage à travers elle) et les glyphes calés au quart de pixel horizontalement, au pixel verticalement, comme Blink. `vello_cpu` a été écarté : API encore mouvante, et rien à gagner sur des canevas de quelques centaines de pixels.
2. **Anticrénelage des remplissages : celui de tiny-skia** (suréchantillonnage 4 × 4). Skia, dans Chromium, utilise l'anticrénelage analytique : les couvertures diffèrent de quelques niveaux sur les bords en biais (au plus 13 sur 255). Visuellement nul, l'écart change pourtant le tirage de `sample_points` dès qu'un pixel de bord passe le seuil de 128 d'un côté et pas de l'autre : le nuage obtenu est un autre tirage de la même forme. Porter l'algorithme analytique de Skia (`SkScan_AAAPath`) est inscrit au registre de parité.
3. **`setup` renvoie la fonction appelée à chaque image** (au lieu d'un `everyFrame` séparé) : l'état partagé entre les deux vit dans la fermeture, sans variable globale ni `unsafe`.
4. **Le manifeste du crate de scènes est engendré dans le cache** (`~/.cache/studio-video/scenes/<projet>-<empreinte>/`), avec le SDK en dépendance de chemin et le `Cargo.lock` du studio ; un projet ne contient que ses fichiers `.rs`. Cible de compilation partagée par tous les projets (`~/.cache/studio-video/target`), profil `opt-level = 2`, `panic = "unwind"` (une scène qui panique donne une erreur, pas un arrêt du studio).
5. **Profondeur 24 bits même sans MSAA**, taille des points bornée à [1, 8192] px, pas de filtrage anisotrope : les écarts correspondants sont sous le seuil sur tout le corpus.
6. **Hors périmètre de P3** : matériau à shader personnalisé (P6, `tout-est-code`), empreintes par scène pour le cache de rendu (P5), incrustations y compris la vignette (P4). La comparaison de P3 masque donc `#ui`, `#fade`, `#visual` et `#vig` côté TypeScript.

## Conséquences

- `cargo xtask scene-parity <projet>` compare chaque scène portée aux trois instants du plan et écrit le rapport ; seul l'instant à mi-morphose de l'ouverture de `studio-demo` dépasse les seuils, pour la raison du point 2.
- Une scène qui a besoin d'une fonction de three.js absente l'obtient dans le SDK, avec un test ; jamais par un contournement dans la scène.
