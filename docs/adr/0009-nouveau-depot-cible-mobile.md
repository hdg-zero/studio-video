# 0009. Nouveau dépôt, cible de parité mobile

**Statut** : Acceptée (2026-11-26, décisions D5 et D6)

## Contexte

La version TypeScript continue d'évoluer pendant la migration.

## Décision

La migration se fait dans ce dépôt séparé ; la version TypeScript n'est pas gelée. Chaque version TS publiée devient une entrée du registre de rattrapage (`docs/parity-backlog.md`) ; une phase vise la version TS publiée à son début.

## Options écartées

Geler la version TypeScript : cible nette, mais le studio s'arrête pendant la migration. Migrer dans le même dépôt : historique mélangé, deux chaînes d'outils.

## Conséquences

Le dossier du studio TypeScript n'est jamais modifié par la migration ; les deux outils lisent les mêmes projets jusqu'à la bascule.
