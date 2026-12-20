# agy-extensions

Extensões para o **Antigravity CLI (`agy`)**, inspiradas no `claudecode-extensions` e projetadas para o fluxo em terminal e **tmux** (inclusive telas verticais/estreitas).

| Extensão | O que faz |
| --- | --- |
| [`statusline`](statusline/) | Barra de status com uso completo (`✦ Gem` e `✻ Ant`, janelas `5h` e `7d`), ícones circulares de progresso, sessões aguardando, e repos/branches/PRs da sessão ativa |
| [`ctrl-delete`](ctrl-delete/) | `Ctrl+Delete` apaga a palavra à frente no `agy` (via tmux) |
| [`ctrl-backspace`](ctrl-backspace/) | `Ctrl+Backspace` apaga a palavra atrás no `agy` (via tmux) |

## Destaques da `statusline`

- **Uso completo do AGY (`5h` e `7d`)**: exibe simultaneamente **Gemini (`✦ Gem` / `✦ Gemini`)** e **Anthropic (`✻ Ant` / `✻ Anthropic`)** com ícones circulares de progresso (`○ ◔ ◑ ◕ ●`), cores por faixa (`< 50%` verde, `< 80%` amarelo, `>= 80%` vermelho) e atualização em background com cache de 60s via `agy usage`.
- **Modo 2 rows no `tmux` (`set -g status 2`)**:
  - **Row 0**: barra padrão do `tmux` (`[sessão] janelas %H:%M`).
  - **Row 1**: `agy-statusline --tmux` ocupando 100% da largura com fundo escuro adaptativo (`#161b22`), mantendo alto contraste mesmo quando o tema do `tmux` usa fundo colorido, e alternando dinamicamente conforme a sessão/janela ativa.
- **Suporte a telas verticais/estreitas**: adapta automaticamente o nível de detalhe para caber em terminais de ~50 colunas (`✦ Gem 5h ○11% 7d ○4% · ✻ Ant 5h ○0% 7d ○0%`).
- **Outras sessões esperando (`⏳`)**: lê `~/.gemini/antigravity-cli/conversation_summaries.db`, `presence/*.lock` e o fim do `transcript.jsonl` para avisar quando outra sessão aberta aguarda resposta, fez uma pergunta/pedido ou concluiu.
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
agy-statusline --tmux     # saída formatada para a 2ª row do tmux
agy-statusline --install  # configura ~/.tmux.conf (status 2) e recarrega o tmux
```
