# 0007. Front-end en Rust (Leptos)

**Statut** : Acceptée (2026-11-26, décision D2)

## Contexte

L'interface web est en TypeScript. L'objectif est un outil en Rust de bout en bout.

## Décision

Front-end Leptos (rendu côté client, wasm32), types de l'API partagés avec le serveur (`chronophone-protocol`), servi par le binaire.

## Options écartées

Garder le front-end TypeScript : une chaîne Node resterait nécessaire pour construire le studio.

## Conséquences

Une cible wasm32 dans la chaîne d'outils ; les styles CSS sont repris.
