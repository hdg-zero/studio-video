# 0003. wgpu et fidélité à three.js

**Statut** : Proposée (à confirmer par le prototype S1 de la phase P0)

## Contexte

Le rendu doit rester visuellement identique à three.js 0.160 dans Chromium, sans écran, sur le GPU AMD de la machine de référence, avec un repli logiciel.

## Décision

Moteur `chronophone-gfx` sur `wgpu` (Vulkan RADV, repli GL, lavapipe en logiciel) ; ports des shaders de three.js pour les matériaux utilisés, mêmes ACES, brouillard, ordre des transparents et bloom.

## Options écartées

Un backend OpenGL dédié (glow) ; un moteur de jeu existant (Bevy), trop éloigné du modèle de three.js.

## Conséquences

Chaque point de fidélité a son test d'image de référence ; un échec de S1 fait réévaluer ce choix.
