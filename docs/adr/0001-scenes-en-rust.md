# 0001. Scènes en Rust

**Statut** : Acceptée (2026-11-26, décision D1 du plan)

## Contexte

Le studio TypeScript écrit ses scènes en TypeScript avec three.js et les rend dans Chromium. La migration vise un outil natif de bout en bout.

## Décision

Les scènes sont réécrites en Rust, avec un SDK `chronophone-scene` qui reprend l'API de three.js utilisée par les projets (graphe de scène, géométries, matériaux, dessin 2D).

## Options écartées

Garder les scènes TypeScript dans un moteur V8 embarqué (deno_core) : moins de portage, mais un moteur JavaScript et une couche WebGL à émuler restent dans le binaire.

## Conséquences

Les scènes existantes sont à porter (seulement celles des projets conservés, ADR 0010). Le format des scènes change : version majeure 2.0.0 et un rendu complet unique de chaque projet.
