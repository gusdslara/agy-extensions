#!/bin/sh
set -e
cd "$(dirname "$0")"
SNIPPET=ctrl-backspace.tmux.conf
MARK='agy-extensions: ctrl-backspace'
command -v tmux >/dev/null || { echo "tmux não encontrado."; exit 1; }
CONF="$HOME/.tmux.conf"
running() { tmux list-sessions >/dev/null 2>&1; }

if [ "$1" = "--uninstall" ]; then
  if ! grep -qF "$MARK" "$CONF" 2>/dev/null; then echo "Nada para remover em $CONF."; exit 0; fi
  TMP=$(mktemp)
  sed "/>>> $MARK >>>/,/<<< $MARK <<</d" "$CONF" > "$TMP"
  cat "$TMP" > "$CONF"
  rm -f "$TMP"
  if running; then tmux unbind-key -n C-h; tmux unbind-key -n C-BSpace; fi
  echo "Removido de $CONF."
  exit 0
fi

if grep -qF "$MARK" "$CONF" 2>/dev/null; then
  echo "Já instalado em $CONF."
elif grep -v '^[[:space:]]*#' "$CONF" 2>/dev/null | grep -q 'C-BSpace'; then
  echo "$CONF já tem um atalho para C-BSpace. Nada foi alterado."
  exit 0
else
  { [ ! -s "$CONF" ] || echo; cat "$SNIPPET"; } >> "$CONF"
  echo "Instalado em $CONF."
fi
if running; then tmux source-file "$PWD/$SNIPPET"; fi
