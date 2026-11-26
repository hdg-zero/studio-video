# 0006. Générateur aléatoire de numpy reproduit au bit près

**Statut** : Proposée (à confirmer par le prototype S4)

## Contexte

La musique est synthétisée en Python avec numpy ; ses tirages aléatoires (graine `music.seed`) fixent le résultat.

## Décision

Port bit pour bit de `SeedSequence`, PCG64 et des tirages utilisés (ziggurat compris) dans `studio-audio`.

## Options écartées

Un autre générateur : la musique de chaque projet changerait et le mix en cache serait invalide.

## Conséquences

La musique d'un projet reste identique à la version TypeScript ; 10⁶ tirages comparés à numpy pour 5 graines.
