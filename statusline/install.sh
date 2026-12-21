#!/bin/sh
# Compila e instala a agy-statusline e configura o agy e, se houver, o tmux
set -e
cd "$(dirname "$0")"
mkdir -p "$HOME/.local/bin"

if ! command -v cargo >/dev/null 2>&1; then
  echo "Falta o Rust (cargo). Instale com: pkg install rust (Termux) ou https://rustup.rs"
  exit 1
fi

cargo build --release
install -m 755 target/release/agy-statusline "$HOME/.local/bin/agy-statusline"
"$HOME/.local/bin/agy-statusline" --install
"$HOME/.local/bin/agy-statusline" --refresh-usage || true
echo "Pronto! agy-statusline instalada em ~/.local/bin/agy-statusline."
