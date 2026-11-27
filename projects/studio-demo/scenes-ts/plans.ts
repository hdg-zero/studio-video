// The eight ready-made shots orbit the number: their names come out with the voice.
import { defineScene, smooth, textSprite } from '@studio/runtime';

const NAMES = ['Image', 'Vidéo', 'Titre', 'Citation', 'Chiffre', 'Liste', 'Graphique', 'Frise'];

export default defineScene('plans', ({ group, camera, bloom }) => {
  const labels = NAMES.map((name) => {
    const sprite = textSprite(name, { color: '#ffd9a0', font: '500 60px "Space Grotesk"', scale: 1.15 });
    group.add(sprite);
    return sprite;
  });
  return ({ u, voiceAt }) => {
    labels.forEach((sprite, i) => {
      const a = (i / NAMES.length) * Math.PI * 2 + u * 0.16;
      sprite.position.set(Math.cos(a) * 11.5, 0.6 + Math.sin(a) * 4.8, Math.sin(a) * 2);
      sprite.material.opacity = smooth(voiceAt + i * 0.28, voiceAt + i * 0.28 + 0.4, u);
    });
    camera.position.set(0, 0, 18);
    camera.lookAt(0, 0, 0);
    bloom.strength = 0.25;
  };
});
