#!/bin/sh
# Ctrl+Backspace apaga a palavra atrás no Claude Code e no agy, via tmux.
# Uso: ./install.sh            instala ou atualiza
#      ./install.sh --uninstall  remove
set -e
cd "$(dirname "$0")"
SNIPPET=ctrl-backspace.tmux.conf
MARK='agy-extensions: ctrl-backspace'
OUTRO='claudecode-extensions: ctrl-backspace'   # o mesmo atalho no pacote vizinho; os dois blocos valem para o Claude Code e o agy

command -v tmux >/dev/null || { echo "tmux não encontrado. Sem tmux, configure o atalho no terminal."; exit 1; }

if [ -e "$HOME/.tmux.conf" ]; then CONF="$HOME/.tmux.conf"
elif [ -e "$HOME/.config/tmux/tmux.conf" ]; then CONF="$HOME/.config/tmux/tmux.conf"
else CONF="$HOME/.tmux.conf"; fi

# há um servidor tmux rodando?
running() { tmux list-sessions >/dev/null 2>&1; }
bloco() { sed -n "/>>> $1 >>>/,/<<< $1 <<</p" "$CONF" 2>/dev/null || true; }
tirar_bloco() {
  TMP=$(mktemp)
  sed "/>>> $MARK >>>/,/<<< $MARK <<</d" "$CONF" > "$TMP"
  cat "$TMP" > "$CONF"   # preserva symlink e permissões
  rm -f "$TMP"
}

if [ "$1" = "--uninstall" ]; then
  if ! grep -qF "$MARK" "$CONF" 2>/dev/null; then echo "Nada para remover em $CONF."; exit 0; fi
  tirar_bloco
  if running; then
    tmux unbind-key -n C-h; tmux unbind-key -n C-BSpace
    # o pacote vizinho continua instalado: o atalho dele volta a valer
    VIZINHO=$(bloco "$OUTRO")
    if [ -n "$VIZINHO" ]; then TMP=$(mktemp); printf '%s\n' "$VIZINHO" > "$TMP"; tmux source-file "$TMP"; rm -f "$TMP"; fi
  fi
  echo "Removido de $CONF."
  exit 0
fi

# atalho direto (sem prefixo) já existente para a tecla, no arquivo ou criado por plugin; os destes pacotes não contam
ocupada() {
  { grep -E '^[[:space:]]*bind(-key)?[[:space:]]+(-r[[:space:]]+)?(-[a-z]*n|-T[[:space:]]*root)[[:space:]]' "$CONF" 2>/dev/null || true
    if running; then tmux list-keys -T root 2>/dev/null || true; fi
  } | grep -v 'send-keys M-BSpace' | grep -qE '^[[:space:]]*bind(-key)?[[:space:]]+(-[a-zA-Z]+[[:space:]]+|root[[:space:]]+)*(C-h|C-BSpace)[[:space:]]'
}

ATUAL=$(bloco "$MARK")
if [ "$ATUAL" = "$(cat "$SNIPPET")" ]; then
  echo "Já instalado em $CONF."
elif [ -n "$ATUAL" ]; then
  tirar_bloco
  cat "$SNIPPET" >> "$CONF"
  echo "Atualizado em $CONF."
elif ocupada; then
  echo "Você já tem um atalho do tmux para Ctrl+H ou Ctrl+Backspace. Nada foi alterado."
  exit 0
else
  { [ ! -s "$CONF" ] || echo; cat "$SNIPPET"; } >> "$CONF"
  echo "Instalado em $CONF."
fi
if running; then tmux source-file "$PWD/$SNIPPET"; echo "Já vale no tmux aberto."; fi
