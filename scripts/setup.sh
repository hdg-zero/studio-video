#!/usr/bin/env bash
# Installs everything Chronophone needs, from the repository root. Safe to run again.
#   bash scripts/setup.sh            (then `chronophone` from anywhere, via ~/.local/bin)
# Arch Linux packages it relies on: rustup ffmpeg mesa vulkan-icd-loader (and your GPU's Vulkan
# driver: vulkan-radeon, vulkan-intel or nvidia-utils; vulkan-swrast for `--gpu cpu` and the full
# test suite). It never asks for an API key: the voice and
# the assistant read OPENROUTER_API_KEY from the environment when they run.
set -euo pipefail
cd "$(dirname "$0")/.."

need() { command -v "$1" >/dev/null || { echo "✗ $1 introuvable. Arch : sudo pacman -S --needed $2" >&2; exit 1; }; }
need cargo rustup
need ffmpeg ffmpeg
need ffprobe ffmpeg

echo "▸ chaîne Rust (rust-toolchain.toml : version stable et cible wasm32 de l'interface)"
rustup show active-toolchain >/dev/null
rustup target add wasm32-unknown-unknown >/dev/null

echo "▸ wasm-bindgen (construction de l'interface web)"
want=$(sed -n 's/^wasm-bindgen = "=\(.*\)"/\1/p' crates/chronophone-ui/Cargo.toml)
if [ "$(wasm-bindgen --version 2>/dev/null | cut -d' ' -f2)" != "$want" ]; then
  cargo install wasm-bindgen-cli --version "$want" --locked
fi

echo "▸ compilation de chronophone (release)"
cargo build --release --locked -p chronophone-cli

echo "▸ interface web"
cargo xtask ui

echo "▸ SDK des scènes, compilé une fois dans le cache (les projets le réutilisent)"
tmp=$(mktemp -d)
CHRONOPHONE_PROJECTS="$tmp" ./target/release/chronophone new essai >/dev/null 2>&1 \
  && ./target/release/chronophone build "$tmp/essai" >/dev/null 2>&1 || echo "  (compilation d'essai échouée : voir chronophone doctor)"
rm -rf "$tmp"

echo "▸ commande chronophone"
mkdir -p "$HOME/.local/bin"
ln -sf "$(pwd)/target/release/chronophone" "$HOME/.local/bin/chronophone"
# the former name, when it is a link to this checkout (versions before the renaming)
old="$HOME/.local/bin/studio"
if [ -L "$old" ] && [ "$(readlink "$old")" = "$(pwd)/target/release/studio" ]; then rm "$old"; fi
case ":$PATH:" in
  *":$HOME/.local/bin:"*) ;;
  *) echo "  ajoutez ~/.local/bin à votre PATH (export PATH=\"\$HOME/.local/bin:\$PATH\")" ;;
esac

echo "▸ diagnostic"
./target/release/chronophone doctor || true
cat <<'MSG'

Prêt : `chronophone help`. Projets : ./projects, ou le dossier désigné par CHRONOPHONE_PROJECTS.
MSG
