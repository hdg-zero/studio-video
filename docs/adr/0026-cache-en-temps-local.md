# 0026. Cache de rendu en temps local

**Statut** : Acceptée (2026-12-23, avant la 2.0.0)

## Contexte

La clé d'un morceau contenait les temps absolus de son segment et la position de ses images dans la vidéo, comme dans la version TypeScript. Allonger une phrase au début décale tout ce qui suit : sur `studio-demo`, un mot ajouté au deuxième segment refaisait 2 927 images sur 3 180, presque toutes identiques aux précédentes. L'inverse existait aussi : ajouter un segment à la fin ne refaisait pas l'ancien dernier, qui gardait la phrase de fin.

Trois choses lient réellement l'image à la position du segment :

- les débuts de segment tombaient à la milliseconde, entre deux images : un segment déplacé était échantillonné à d'autres instants ;
- les scènes voient l'horloge de la vidéo (`f.t`, et le `t` de `setup`), dont les dérives lentes se servent presque toujours ;
- une scène peut lire toute la timeline à sa construction (`ctx.timeline`).

## Décision

- **Segments en images entières.** La respiration d'un segment s'allonge de moins d'une image pour qu'il dure un nombre entier d'images (`build_frame_timeline`). `build_timeline`, identique à la version TypeScript, reste pour les suites de parité (`CHRONOPHONE_TIMELINE=ms`).
- **Clé en temps local** (`plan::chunk_key`) : contenu du segment, durées, instant de la première image depuis le début du segment, à la microseconde. S'y ajoute ce que la position change à l'image : premier segment (carton de titre), dernier segment parlé (phrase de fin), sous-titre d'un voisin qui déborde, segment repris par le générique.
- **Début absolu dans la clé** tant que la scène suit l'horloge de la vidéo, et **timeline entière** dès qu'un module des scènes nomme `timeline`.
- **`timing.clock`** : `video` (défaut, images inchangées) ou `segment`. Avec `segment`, `f.t` et le `t` de `setup` repartent de zéro à chaque segment, et `f.seg` est rapporté à son propre début : une retouche ne refait que son segment. L'ABI des scènes passe à 3.
- **Plans couvrants** (image, vidéo, dégradé, motif) : la 3D n'est ni dessinée ni comptée dans la clé. Ces segments sont donc toujours indépendants de leur position, quel que soit le réglage.

## Conséquences

- Même retouche sur `studio-demo` (480 × 270, durées estimées) : 341 images refaites sur 3 242 avec `segment`, 2 175 avec `video`. La vidéo assemblée depuis le cache est identique, image par image, à un rendu neuf.
- Une vidéo s'allonge de moins d'une image par segment. `timeline.json` n'est plus identique à l'octet à celui de la version TypeScript ; après la mise à jour, la timeline et la musique d'un projet existant sont à recalculer (sans appel réseau).
- `segment` convient mal à une scène partagée entre plusieurs segments sans fondu (`timing.dips` à `false`) : ses dérives sautent à la coupe. D'où un défaut inchangé.
- La reconnaissance de `timeline` porte sur le nom : une scène qui emploie ce mot pour autre chose perd seulement du cache.
