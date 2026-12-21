#!/bin/sh
# Instala as extensões do Antigravity CLI (agy).
# Uso: sh install.sh
#      sh install.sh statusline ctrl-delete
set -e
cd "$(dirname "$0")"
FALHAS=''

instala() {
  echo "== $1"
  if sh "$1/install.sh"; then :; else FALHAS="$FALHAS $1"; fi
}

if [ $# -gt 0 ]; then
  for e in "$@"; do
    [ -f "$e/install.sh" ] || { echo "Extensão desconhecida: $e"; exit 1; }
  done
  for e in "$@"; do instala "$e"; done
else
  instala statusline
  instala ctrl-apagar-direto
  if command -v tmux >/dev/null 2>&1; then
    instala ctrl-delete
    instala ctrl-backspace
  else
    echo "== ctrl-delete e ctrl-backspace: puladas, sem tmux"
  fi
fi

if [ -n "$FALHAS" ]; then
  echo
  echo "Não instaladas:$FALHAS (motivo acima)"
  exit 1
fi
