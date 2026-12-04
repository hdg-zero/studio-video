# 0019. Texte des canevas : masques de glyphes corrigés comme dans Chromium

**Statut** : Acceptée (2026-11-29) ; précise le point 2 de l'ADR 0015 pour le texte.

## Contexte

Le canevas 2D remplissait les glyphes comme des tracés ordinaires (anticrénelage suréchantillonné de tiny-skia). Chromium, sous Linux, ne fait pas ainsi pour un texte non tourné : FreeType calcule l'aire exacte de chaque pixel couverte par le contour, puis Skia passe ce masque dans une table de correction qui dépend de la luminance du texte (`SkTMaskGamma`, gamma 1,2 et contraste 0,2 dans la configuration de Chromium). Sur 30 px de JetBrains Mono, nos glyphes avaient environ 15 % de pixels de moins au-delà d'une demi-couverture. `sample_points` ne garde que ces pixels et s'arrête après `30 × n` essais : dans la scène `miroir` de `tout-est-code` (5 000 points tirés sur le code affiché), 800 points restaient à l'origine et formaient une tache lumineuse absente de la version TypeScript (écart moyen 4,1 à mi-morphose).

## Décisions

1. **Texte non tourné, rempli, d'au plus 256 px** : masque à aire exacte (algorithme de FreeType et de font-rs, contour aplati à 0,02 px près, règle non nulle), corrigé par la table de Skia pour la luminance de la peinture (une couleur : sa luminance ; un dégradé : gris moyen, comme `SkPaintPriv::ComputeLuminanceColor`), puis composé par tiny-skia avec la peinture, l'opacité et le mode de composition du contexte.
2. **Les autres cas restent des tracés** : texte tourné ou mis à l'échelle, contour (`strokeText`), corps de plus de 256 px (Skia les dessine lui-même en tracés, sans correction).
3. Les incrustations (`chronophone-overlay`) gardent leur rendu : elles imitent la composition de Blink, mesurée sous les seuils en P4 ; y appliquer les masques est une piste si la revue visuelle le demande.

## Conséquences

- Mesure contre Chromium sur 9 lignes de code (1280 × 468) : pixels au-delà de 128, 19 410 contre 19 456 (16 660 avant) ; écart moyen sur l'encre 5,4 sur 255 (7,6 avant), pour un texte blanc, gris-bleu (#6c7a90) ou orange (#ffb36b).
- Les textes des scènes (`text_sprite`, panneaux de code, chiffres) changent légèrement : les empreintes du studio changent, et les morceaux en cache sont refaits une fois.
- Le reste de l'écart tient au calage vertical de FreeType et à l'arrondi de ses couvertures ; il n'est pas porté.
