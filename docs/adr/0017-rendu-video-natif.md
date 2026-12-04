# 0017. Rendu vidéo natif : morceaux, workers, empreintes des sources

**Statut** : Acceptée (2026-11-29)

## Contexte

La phase P5 remplace `render.ts`, `render-workers.ts` et `encoder.ts` : un navigateur par worker capturait chaque image en JPEG par CDP, un ffmpeg par morceau la réencodait. Le plan demande les mêmes vidéos (nombre d'images, métadonnées ffprobe, images échantillonnées sous les seuils), le même cache de morceaux, la reprise après Ctrl+C, et un rendu au moins trois fois plus rapide.

## Décisions

1. **Même découpage, même clé.** Les morceaux ne franchissent pas une frontière de segment, au plus `--chunk-frames` images, tailles équilibrées, ordre LPT ; la clé hache le morceau, les données du segment (et du segment rejoué sous le générique), les réglages qui changent les pixels (taille, encodage, textes, `look`, sous-titres), l'empreinte globale et celle de la scène. `PIPELINE_VERSION` passe à 3 : les morceaux de la version TypeScript ne sont pas repris.
2. **Pixels bruts vers ffmpeg** (ADR 0004) : `-f rawvideo -pix_fmt rgba`, plus de JPEG intermédiaire. La conversion en YUV 4:2:0 BT.709 limité est celle d'ffmpeg (`scale=out_color_matrix=bt709:out_range=tv`), comme avant ; les étiquettes de couleur sont les mêmes.
3. **Un worker = deux fils** : l'un construit l'image de la scène et la dessine sur le GPU, l'autre peint la couche 2D par-dessus et alimente le ffmpeg du morceau, par une file de deux images ; dessiner l'image n + 1 chevauche l'encodage de l'image n. Le périphérique `wgpu` est partagé ; chaque worker a sa propre instance de la bibliothèque de scènes et sa couche 2D. Nombre de workers et fils d'ffmpeg par défaut : ceux de la version TypeScript.
4. **Empreintes des scènes sur les jetons, pas sur les octets.** Chaque module de premier niveau de `scenes/` est une unité ; `lib.rs` est commun à toutes les images. L'empreinte d'une scène couvre son module et ceux qu'il atteint par `crate::…` (ou `super::…`), comme la fermeture des imports d'esbuild. Les sources sont comparées après analyse lexicale (`proc-macro2`) : commentaires, blancs, virgules finales, ordre des `use` et accolades d'un bras de `match` à une expression ne comptent pas. Reformater une scène, ou n'en changer qu'un commentaire, ne refait aucun morceau (la version TypeScript les refaisait).
5. **Empreinte du studio à la compilation** : `build.rs` de `chronophone-render` hache les sources qui décident des pixels (SDK, rendu GPU, canevas 2D, incrustations, polices). Un studio dont le dessin change refait tout, comme la version TypeScript quand son runtime changeait.
6. **Arrêt** : Ctrl+C arrête chaque worker entre deux images, tue les ffmpeg en cours et supprime leurs fichiers partiels ; un morceau n'existe sous son nom qu'une fois complet (renommage). La relance reprend avec les morceaux finis. Un chien de garde arrête le rendu si un worker ne finit aucune image pendant deux minutes (une scène qui boucle ne peut pas être interrompue dans son fil).
7. **`doctor`** vérifie ffmpeg et ffprobe, libx264 et les encodeurs matériels, les adaptateurs que voit `wgpu`, celui que choisirait un rendu, et `cargo` (qui compile les scènes). Node.js, Chromium et Python ne sont plus nécessaires. `--refresh-gpu` est accepté sans effet : les adaptateurs sont énumérés à chaque fois, en quelques dizaines de millisecondes.

## Conséquences

- `cargo xtask render-parity <projet|template> [--draft] [--cache] [--resume]` compare les vidéos des deux studios (métadonnées, images échantillonnées), rejoue les scénarios de cache sur les deux copies et vérifie la reprise.
- La lecture des pixels reste synchrone dans le fil de dessin ; le double tampon du plan (section 5.3) n'est utile que si la mesure sur GPU matériel le montre, l'encodage x264 étant le facteur limitant.
- Une modification qui n'atteint une scène que par une macro ou un chemin non qualifié (`use` relatif dans un sous-module) est rattachée à son module de premier niveau, pas au-delà ; la fermeture est au pire trop large.
