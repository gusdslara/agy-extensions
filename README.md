# agy-extensions

Extensões para o **Antigravity CLI (`agy`)**, inspiradas no `claudecode-extensions` e projetadas para o fluxo em terminal e **tmux** (inclusive telas verticais/estreitas).

| Extensão | O que faz |
| --- | --- |
| [`statusline`](statusline/) | Barra de status com uso completo (`✦ Gem` e `✻ Ant`, janelas `5h` e `7d`), ícones circulares de progresso, sessões aguardando, e repos/branches/PRs da sessão ativa. Funciona com e sem tmux |
| [`ctrl-delete`](ctrl-delete/) | `Ctrl+Delete` apaga a palavra à frente no `agy` (via tmux) |
| [`ctrl-backspace`](ctrl-backspace/) | `Ctrl+Backspace` apaga a palavra atrás no `agy` (via tmux) |
| [`ctrl-apagar-direto`](ctrl-apagar-direto/) | `Ctrl+Backspace` apaga a palavra atrás no `agy` aberto direto no terminal, sem tmux (`Ctrl+Delete` o `agy` já faz sozinho) |

**Complemento:** [`complementos/claudecode-extensions-statusline-v0.8.0`](complementos/claudecode-extensions-statusline-v0.8.0/) traz os binários da última release da statusline do [`claudecode-extensions`](https://github.com/Chatpolos/claudecode-extensions), para usar o Claude Code ao lado do `agy`.

## Destaques da `statusline`

- **Uso completo do AGY (`5h` e `7d`)**: exibe simultaneamente **Gemini (`✦ Gem` / `✦ Gemini`)** e **Anthropic (`✻ Ant` / `✻ Anthropic`)** com ícones circulares de progresso (`○ ◔ ◑ ◕ ●`), cores por faixa (`< 50%` verde, `< 80%` amarelo, `>= 80%` vermelho) e atualização em background com cache de 60s via `agy usage`.
- **Sem `tmux`**: a linha aparece dentro do próprio `agy`, abaixo da linha padrão dele (`statusLine` do `settings.json`), com a cota que o `agy` informa.
- **Modo 2 rows no `tmux` (`set -g status 2`)**, só com um painel do `agy` em foco:
  - **Row 0**: barra padrão do `tmux` (`[sessão] janelas %H:%M`).
  - **Row 1**: `agy-statusline --tmux` ocupando 100% da largura com fundo escuro adaptativo (`#161b22`), mantendo alto contraste mesmo quando o tema do `tmux` usa fundo colorido, e alternando conforme o painel ativo. Com vários `agy` na mesma pasta, cada painel mostra a própria conversa. Em outros programas a linha fica vazia.
  - Dentro do `agy` a linha não se repete. Se a barra for desligada, ela volta na próxima mudança de estado do `agy`.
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

## Atalhos sem tmux

A maioria dos terminais envia `^H` no `Ctrl+Backspace`, e o `agy` lê como Backspace comum. O `ctrl-apagar-direto` instala o `agy-teclas`, que fica entre o terminal e o `agy` e troca só essa tecla.

- Ele entra por uma função `agy` no `~/.bashrc` e no `~/.zshrc` (os que existirem). Dentro do `tmux`, ou sem terminal, ele só executa o `agy`.
- Para abrir uma vez sem ele: `command agy`. Para remover: `sh ctrl-apagar-direto/install.sh --uninstall`.
- `Ctrl+H` também passa a apagar a palavra, porque o terminal envia o mesmo código.

## Junto com o Claude Code

Pode ser usado com o [claudecode-extensions](https://github.com/Chatpolos/claudecode-extensions) (statusline 0.7.0 ou mais nova), em qualquer ordem de instalação:

- **No `tmux`**, o Claude usa a primeira linha da barra e o `agy` a segunda, cada um só com o próprio painel em foco.
- **Sem `tmux`**, cada um mostra a linha dentro do próprio programa.
- No `tmux`, `Ctrl+Delete` e `Ctrl+Backspace` de qualquer um dos pacotes valem para os dois programas. Remover um não quebra o outro.

## Uso manual da `agy-statusline`

```bash
agy-statusline            # imprime uma vez no terminal (ANSI)
agy-statusline --watch    # painel ao vivo no terminal (atualiza a cada 5s)
agy-statusline --tmux     # saída formatada para a 2ª row do tmux
agy-statusline --install  # configura o settings.json do agy e o ~/.tmux.conf
agy-statusline --uninstall  # desfaz o --install
```
