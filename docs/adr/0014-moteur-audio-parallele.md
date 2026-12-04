# 0014. Moteur audio : tirages dans l'ordre, rendu en parallèle

**Statut** : Acceptée (2026-11-26, phase P2)

## Contexte

`studio music` doit donner la même musique que le moteur numpy (plan, section 8.2 : `music.wav` à 1 LSB près) et être au moins 3 fois plus rapide (section 9). Le moteur numpy est séquentiel : chaque instrument tire ses nombres aléatoires, calcule son signal (souvent un filtre par FFT de longueur quelconque) puis l'ajoute au tampon. Les sommes en virgule flottante dépendent de l'ordre des ajouts.

## Décision

- Chaque instrument tire ses nombres **au moment où il joue**, dans l'ordre du code Python, puis met en file une fermeture qui calcule son signal.
- Les signaux en file sont calculés en parallèle (rayon, plans FFT propres à chaque fil), puis **ajoutés au tampon dans l'ordre où ils ont été joués** : les sommes sont celles du moteur séquentiel. La file est vidée tous les 64 sons ou 8 millions d'échantillons (mémoire bornée), et avant toute lecture du tampon.
- Un son qui tomberait hors du tampon n'est pas calculé (ses tirages sont faits).
- La réverbération convolue par blocs (_overlap-add_, FFT de 2¹⁸) au lieu d'une FFT unique de la puissance de deux supérieure à la durée ; les deux canaux et les blocs sont calculés en parallèle.
- Les expressions gardent l'ordre des opérations de numpy (division d'un complexe par un réel comme produit par l'inverse, `x % 1` comme partie fractionnaire, `np.arange`, `np.linspace`, `np.percentile` reproduits exactement).

## Options écartées

- Moteur séquentiel : 2,4 s de synthèse sur `studio-demo` (103 s), deux fois moins que numpy seulement.
- Sommer les signaux en parallèle dans des tampons partiels : l'ordre des additions changerait, donc les derniers bits.
- Remplacer la normalisation d'ffmpeg (`loudnorm`) par une mesure EBU R128 en Rust : ce ne serait pas la même normalisation (ADR 0004).

## Conséquences

- Sur le corpus, `music.wav`, `mix.wav` et `mix_norm.wav` sont identiques à l'échantillon près à ceux du moteur numpy (test `crates/chronophone-audio/tests/oracle_parity.rs`) ; les écarts de `sin`, `exp` et des FFT restent sous le pas de quantification de 16 bits.
- La durée de `music` est désormais dominée par `loudnorm` d'ffmpeg, identique dans les deux versions ; c'est la limite du gain total (voir le CHANGELOG pour les mesures).
