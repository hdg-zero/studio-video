# 0016. Incrustations natives sans moteur CSS

**Statut** : Acceptée (2026-11-27)

## Contexte

La phase P4 remplace le DOM et le CSS du runtime (`overlays.ts`, `visuals.ts`, `subtitles.ts`, `styles.css`) : carton de titre, chapitres, accroches, sous-titres ligne ou mot à mot, phrase de fin, générique, fondus au noir, vignette, et les dix plans sans code (image, clip, titre, citation, chiffre, liste, étapes, barres, courbe, frise). Le plan demande les mêmes mises en page, horaires et fondus, à un écart moyen de 1 sur 255 au plus.

Deux voies : un moteur de mise en page généraliste (Blitz, Taffy et Parley, ou un navigateur embarqué), ou les gabarits du runtime reproduits un par un.

## Décisions

1. **Pas de moteur CSS.** Le runtime n'a qu'un jeu fermé de gabarits ; chacun est mis en page par du code qui applique les règles de Blink pour ce qu'il utilise : texte en ligne coupé aux espaces, `line-height` (`normal` et facteur), alignements, marges, `letter-spacing` et `word-spacing`, boîtes qui s'ajustent au contenu avec `max-width`, flex en colonne. Un moteur généraliste aurait apporté des écarts de mise en page plus difficiles à corriger qu'à éviter, et une dépendance lourde.
2. **Modèle de Blink mesuré, pas supposé.** Sondes Playwright à l'échelle 1,5 (celle des vidéos) : mise en page en pixels CSS, unités de 1/64 px (`LayoutUnit`), demi-interligne arrondi à l'entier inférieur, haut des fragments de texte arrondi au pixel CSS, glyphes calés au quart de pixel physique en x et au pixel en y, un élément transformé non trivialement calé au pixel CSS, mise en forme d'un élément de ligne entier (le crénage traverse les espaces), largeurs arrondies au `LayoutUnit` supérieur.
3. **Peinture sur tiny-skia**, en couches composées avec leur opacité : ombres de texte (écart type = flou / 2), `box-shadow` jamais visible sous une boîte translucide, `filter: blur()` dont la valeur est l'écart type, dégradés en espace prémultiplié, italique synthétique de Skia (inclinaison de 1/4) faute de face italique.
4. **Particularités de Chromium reproduites** quand elles se voient : la fonte de secours du U+202F (absent de Space Grotesk) et la perte de `letter-spacing` des chiffres tabulaires qui l'entourent quand la ligne n'a aucune lettre (« 1 234 € » mais pas « 380 000 ans ») ; le rétrécissement flex de la barre qui garde sa valeur dans la colonne ; la marge intérieure de fin d'une boîte en ligne, comptée seulement avec son dernier mot, et la ligne quittée par ce mot centrée comme si elle était plus large de cette marge ; une ligne qui déborde alignée au début.
5. **Le `styles.css` d'un projet est appliqué par une petite cascade** (`chronophone-overlay::styles`) : les règles du runtime utiles aux accroches et sous-titres y sont embarquées, celles du projet suivent ; spécificité puis ordre décident comme en CSS. Seuls les sélecteurs de classes et de balises de `.key` et `.sub` (et leurs `small`, `span`) et les propriétés que les gabarits lisent sont repris ; le reste est signalé et ignoré.
6. **Une fonte de secours embarquée** : Inter (OFL, sous-ensemble grec, cyrillique, ponctuation, flèches, signes mathématiques et symboles) dessine ce que Space Grotesk et JetBrains Mono n'ont pas, là où Chromium prenait une fonte du système. Les images ne dépendent plus des polices installées.
7. **Clips découpés par ffmpeg** (ADR 0004) en images JPEG numérotées à la cadence de la vidéo, en cache par contenu dans `.studio/frames/` ; l'image n est exactement celle de l'instant n / fps, dans n'importe quel ordre.

## Conséquences

- Chaque gabarit est vérifié contre le studio TypeScript : incrustations (paysage, portrait, avec et sans `styles.css` de projet), dix plans à 21 instants dans les deux orientations, image complète du modèle. Écarts moyens de 0,01 à 0,37 sur 255. `cargo xtask overlay-parity` compare en plus la couche 2D des 16 projets du corpus, segment par segment : c'est lui qui a révélé les particularités du point 4.
- Un gabarit ajouté au runtime TypeScript doit être porté à la main, avec son oracle (registre de parité, rattrapage).
- Une règle de `styles.css` qui sort du périmètre du point 5 n'a pas d'effet dans la version Rust ; l'avertissement le dit à chaque `stills` et rendu.
