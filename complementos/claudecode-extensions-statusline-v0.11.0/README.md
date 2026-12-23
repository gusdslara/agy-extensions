# claudecode-extensions statusline v0.11.0 (complemento)

Cópia dos arquivos da release [`statusline-v0.11.0`](https://github.com/Chatpolos/claudecode-extensions/releases/tag/statusline-v0.11.0) do `claudecode-extensions`: a barra de status do Claude Code que convive com a do `agy` (no tmux, cada barra só aparece com o próprio programa em foco; a linha da máquina aparece em qualquer programa, menos no `agy`).

| Arquivo | Para |
| --- | --- |
| `claude-statusline-linux-x86_64` | Linux x86_64 (binário estático) |
| `claude-statusline-linux-aarch64` | Linux ARM64 / Termux (binário estático) |
| `*.sha256` | checksums da release |

Conferir e instalar:

```bash
cd complementos/claudecode-extensions-statusline-v0.11.0
sha256sum -c claude-statusline-linux-$(uname -m).sha256
install -m 755 claude-statusline-linux-$(uname -m) ~/.local/bin/claude-statusline
~/.local/bin/claude-statusline --install   # liga a statusLine no ~/.claude/settings.json
```

O `agy-extensions` não depende deste complemento.
