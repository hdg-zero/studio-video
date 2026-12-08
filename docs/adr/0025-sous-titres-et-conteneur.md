# 0025. Sous-titres hors de l'image et conteneur MKV

**Statut** : Acceptée (2026-12-08, phase P10)

## Contexte

La version TypeScript incrustait toujours les sous-titres dans l'image et produisait un MP4. Une vidéo publiée sur une plateforme qui affiche ses propres sous-titres, ou traduite après coup, a besoin du texte à part : un fichier `.srt` ou une piste que le lecteur active ou non. Le mainteneur a demandé les trois possibilités (incrustés ou non, fichier à part, piste dans la vidéo, en MKV par exemple).

## Décision

- Trois booléens indépendants dans le bloc `subtitles` de la capsule : `burn` (incrustés, vrai par défaut : une capsule existante rend la même image), `srt` (fichier `<sortie>.srt` à côté de la vidéo), `track` (piste de sous-titres). Ils se combinent librement.
- Conteneur choisi par `format.container` : `mp4` (défaut) ou `mkv`. La piste est encodée en `mov_text` dans un MP4 (seul format de texte que le conteneur accepte et que les lecteurs courants lisent) et en SubRip dans un MKV ; sa langue (ISO 639-2) vient du champ `language` de la capsule.
- Le texte des sous-titres est celui des incrustations : mêmes coupes en lignes (`split_subtitles`), même minutage, mis bout à bout et rapporté au début de la sélection. Une seule source de vérité pour les trois sorties.
- La piste est ajoutée à l'assemblage final par ffmpeg (copie de la vidéo, pas de réencodage). Une sélection discontinue de segments n'a ni fichier ni piste : le minutage n'aurait pas de sens.
- `burn` fait partie de la clé du cache des morceaux ; `srt`, `track` et `container` n'en font pas partie (seul l'assemblage change).

## Conséquences

- Une capsule qui emploie ces champs n'est plus lisible par la version TypeScript (schéma strict) ; sans eux, rien ne change.
- `out/` contient aussi des `.mkv` et des `.srt` : le serveur les sert (types MIME), les listes de rendus les montrent.
- Pas de sous-titres ASS stylés : le style incrusté reste dans l'image ; une piste stylée pourra venir si un besoin apparaît.
