# 0008. Aperçu rendu par le moteur Rust

**Statut** : Acceptée (2026-11-26, décision D4)

## Contexte

L'aperçu doit montrer exactement ce que le rendu final produira.

## Décision

L'aperçu utilise le même moteur que le rendu (ADR 0003), côté serveur (ADR 0005).

## Options écartées

Un moteur d'aperçu séparé dans la page : deux moteurs à garder identiques.

## Conséquences

Ce que montre l'aperçu est ce que produit le rendu, au codec près.
