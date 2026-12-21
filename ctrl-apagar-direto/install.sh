#!/bin/sh
# Ctrl+Backspace apaga a palavra no agy aberto direto no terminal, sem tmux. (Ctrl+Delete o agy já faz sozinho.)
# Uso: ./install.sh            instala ou atualiza
#      ./install.sh --uninstall  remove
set -e
cd "$(dirname "$0")"
MARK='agy-extensions: ctrl-apagar-direto'
BIN="$HOME/.local/bin/agy-teclas"
bloco() {
  cat <<'FIM'
# >>> agy-extensions: ctrl-apagar-direto >>>
# Fora do tmux, o agy abre pelo agy-teclas, que faz o Ctrl+Backspace apagar a palavra
agy() {
  if [ -z "$TMUX" ] && [ -x "$HOME/.local/bin/agy-teclas" ]; then "$HOME/.local/bin/agy-teclas" agy "$@"
  else command agy "$@"; fi
}
# <<< agy-extensions: ctrl-apagar-direto <<<
FIM
}
tirar() {
  TMP=$(mktemp)
  sed "/>>> $MARK >>>/,/<<< $MARK <<</d" "$1" > "$TMP"
  cat "$TMP" > "$1"   # preserva symlink e permissões
  rm -f "$TMP"
}

if [ "$1" = "--uninstall" ]; then
  for RC in "$HOME/.bashrc" "$HOME/.zshrc"; do
    if grep -qF "$MARK" "$RC" 2>/dev/null; then tirar "$RC"; echo "Removido de $RC."; fi
  done
  rm -f "$BIN"
  exit 0
fi

PRONTO=../statusline/target/release/agy-teclas
if command -v cargo >/dev/null 2>&1; then (cd ../statusline && cargo build --release); fi
[ -f "$PRONTO" ] || { echo "Falta o Rust (cargo) para compilar o agy-teclas."; exit 1; }
mkdir -p "$HOME/.local/bin"
install -m 755 "$PRONTO" "$BIN"

ACHOU=''
for RC in "$HOME/.bashrc" "$HOME/.zshrc"; do
  [ -e "$RC" ] || continue
  ACHOU=1
  ATUAL=$(sed -n "/>>> $MARK >>>/,/<<< $MARK <<</p" "$RC")
  if [ "$ATUAL" = "$(bloco)" ]; then echo "Já instalado em $RC."; continue; fi
  if [ -n "$ATUAL" ]; then tirar "$RC"
  elif grep -qE '^[[:space:]]*(alias agy=|(function[[:space:]]+)?agy[[:space:]]*\(\))' "$RC"; then
    echo "$RC já tem um alias ou função agy. Nada foi alterado nele."; continue
  fi
  { echo; bloco; } >> "$RC"
  echo "Instalado em $RC."
done
[ -n "$ACHOU" ] || { echo "Não achei ~/.bashrc nem ~/.zshrc. Abra com: agy-teclas agy"; exit 0; }
echo "Vale nos próximos terminais abertos."
