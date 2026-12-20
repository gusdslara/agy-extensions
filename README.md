# agy-extensions

Extensões para o **Antigravity CLI (`agy`)**, inspiradas no `claudecode-extensions` e com integração dinâmica à barra inferior do **tmux**.

| Extensão | O que faz |
| --- | --- |
| [`statusline`](statusline/) | Barra de status com modelo, uso do plano (`5h`/`7d` via `agy usage`), outras sessões esperando, e repos/branches/PRs da sessão ativa |
| [`ctrl-delete`](ctrl-delete/) | `Ctrl+Delete` apaga a palavra à frente no `agy` (via tmux) |
| [`ctrl-backspace`](ctrl-backspace/) | `Ctrl+Backspace` apaga a palavra atrás no `agy` (via tmux) |

## Destaques da `statusline`

- **Dinâmica por sessão/janela no `tmux`**: ao tocar ou alternar entre janelas/sessões no `tmux`, a barra inferior (`status-right`) lê o `pane_title` e `pane_current_path` da janela ativa e atualiza automaticamente para mostrar o modelo, título, uso, branches e PRs daquela sessão específica.
- **Uso do plano (`5h` / `7d`)**: consulta `agy usage` em background com cache de 60s (execução instantânea ~10 ms).
- **Outras sessões esperando (`⏳`)**: lê `~/.gemini/antigravity-cli/conversation_summaries.db` e `transcript.jsonl` para avisar quando outra sessão aberta parou esperando você, fez uma pergunta ou concluiu.
- **Branches & PRs da sessão**: analisa incrementalmente o `transcript.jsonl` da sessão para mostrar apenas os repositórios, branches e PRs trabalhados nela (via `gh`).

## Instalação rápida

```bash
git clone https://github.com/gusdslara/agy-extensions.git
cd agy-extensions
sh install.sh
```

Requisitos: `rust` (`cargo`), `git`, `sqlite3`, `gh` (opcional, para PRs) e `tmux` (para a barra inferior dinâmica e atalhos).

## Uso manual da `agy-statusline`

```bash
agy-statusline            # imprime uma vez no terminal (ANSI)
agy-statusline --watch    # painel ao vivo no terminal (atualiza a cada 5s)
agy-statusline --tmux     # saída formatada para status-right do tmux
agy-statusline --install  # configura ~/.tmux.conf e recarrega o tmux
```
