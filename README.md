# agy-extensions

Extensões para o **Antigravity CLI (`agy`)**, inspiradas no `claudecode-extensions` e projetadas para o fluxo em terminal e **tmux** (inclusive telas verticais/estreitas).

| Extensão | O que faz |
| --- | --- |
| [`statusline`](statusline/) | Barra de status com o uso do plano da conta (Gemini e, se o plano incluir, Anthropic), ícones circulares de progresso, sessões aguardando, e repos/branches/PRs da sessão ativa. Funciona com e sem tmux |
| [`ctrl-delete`](ctrl-delete/) | `Ctrl+Delete` apaga a palavra à frente no `agy` (via tmux) |
| [`ctrl-backspace`](ctrl-backspace/) | `Ctrl+Backspace` apaga a palavra atrás no `agy` (via tmux) |
| [`ctrl-apagar-direto`](ctrl-apagar-direto/) | `Ctrl+Backspace` apaga a palavra atrás no `agy` aberto direto no terminal, sem tmux (`Ctrl+Delete` o `agy` já faz sozinho) |

**Complemento:** [`complementos/claudecode-extensions-statusline-v0.11.0`](complementos/claudecode-extensions-statusline-v0.11.0/) traz os binários da última release da statusline do [`claudecode-extensions`](https://github.com/Chatpolos/claudecode-extensions), para usar o Claude Code ao lado do `agy`.

## Destaques da `statusline`

- **Uso do plano da conta conectada**: mostra só os grupos e janelas que o plano tem, lidos de `agy usage --json`. Exemplos: Pro/Ultra com **Gemini (`✦ Gem`)** e **Anthropic (`✻ Ant`)** em `5h` e `7d`; Starter Quota só com `✦ Gem 7d`; planos sem janela medida (pay-as-you-go) com `uso: plano sem cota medida`. Ícones circulares de progresso (`○ ◔ ◑ ◕ ●`), cores por faixa (`< 50%` verde, `< 80%` amarelo, `>= 80%` vermelho) e atualização em background a cada 60s. Ao focar o painel, o último número da mesma conta aparece na hora; se tiver mais de 10 minutos, vem com a idade (`há 12 min · ✦ Gem …`) até a consulta nova terminar. Número medido antes do último login, ou antigo e de conta desconhecida, não é mostrado. O cache guarda só um hash do e-mail da conta.
- **Sem `tmux`**: a linha aparece dentro do próprio `agy`, abaixo da linha padrão dele (`statusLine` do `settings.json`), com a cota que o `agy` informa.
- **Modo 2 rows no `tmux` (`set -g status 2`)**, só com um painel do `agy` em foco:
  - **Row 0**: barra padrão do `tmux` (`[sessão] janelas %H:%M`).
  - **Row 1**: `agy-statusline --tmux` ocupando a barra inferior com fundo escuro adaptativo (`#161b22`), mantendo alto contraste mesmo quando o tema do `tmux` usa fundo colorido, e alternando conforme o painel ativo. Quando o complemento `claude-statusline` está instalado, os recursos da VPS (`@vps-recursos` via `--tmux-maquina`: carga, memória usada/total e disco usado/total) também aparecem alinhados à direita no `agy`. Com vários `agy` na mesma pasta, cada painel mostra a própria conversa. Em outros programas a linha mostra o que o `claudecode-extensions` definir em `@claude-avisos`, ou fica vazia.
  - Dentro do `agy` a linha não se repete. Se a barra for desligada, ela volta na próxima mudança de estado do `agy`.
- **Suporte a telas verticais/estreitas**: adapta automaticamente o nível de detalhe para caber em terminais de ~50 colunas (`✦ Gem 5h ○11% 7d ○4% · ✻ Ant 5h ○0% 7d ○0%`).
- **Outras sessões do `agy` (`⏳` e `✔`)**: avisa quando outro `agy` aberto nesta máquina precisa de você ou terminou. Exemplo: `⏳ Corrigir login fez uma pergunta há 4 min · ✔ Atualizar README concluiu há 9 min`.
  - Vermelho, parada até você responder: `pede permissão` e `fez uma pergunta` (opções na tela).
  - Amarelo, espera você: `fez uma pergunta` ou `fez um pedido` no fim do texto, `tem um plano para revisar`, `parou com erro`, `respondeu`.
  - Cinza com `✔`: `concluiu` e `interrompida`.
  - Mostra até 3, da mais urgente para a menos, e `+N` para o resto. Em tela estreita encurta os nomes, tira as que só terminaram, os PRs e as branches, e por fim deixa a mais urgente com `+N`. Paradas há mais de 2 horas saem, menos as vermelhas.
  - Cada `agy` informa o próprio estado à `statusLine`, que o guarda em `~/.cache/agy-statusline/abertos/`; não gasta cota. No `tmux` a linha se atualiza a cada 5 segundos. Sem `tmux`, só quando o `agy` em que você está muda de estado ou você digita nele.
- **Branches & PRs da sessão**: analisa incrementalmente o `transcript.jsonl` da sessão para mostrar apenas os repositórios, branches e PRs trabalhados nela (via `gh`).

## Instalação rápida

```bash
git clone https://github.com/gusdslara/agy-extensions.git
cd agy-extensions
sh install.sh
```

Requisitos: `rust` (`cargo`), `git`, `gh` (opcional, para PRs) e `tmux` (para a barra inferior dinâmica e atalhos).

## Atalhos sem tmux

A maioria dos terminais envia `^H` no `Ctrl+Backspace`, e o `agy` lê como Backspace comum. O `ctrl-apagar-direto` instala o `agy-teclas`, que fica entre o terminal e o `agy` e troca só essa tecla.

- Ele entra por uma função `agy` no `~/.bashrc` e no `~/.zshrc` (os que existirem). Dentro do `tmux`, ou sem terminal, ele só executa o `agy`.
- Para abrir uma vez sem ele: `command agy`. Para remover: `sh ctrl-apagar-direto/install.sh --uninstall`.
- `Ctrl+H` também passa a apagar a palavra, porque o terminal envia o mesmo código.

## Junto com o Claude Code

Pode ser usado com o [claudecode-extensions](https://github.com/Chatpolos/claudecode-extensions) (statusline 0.7.0 ou mais nova), em qualquer ordem de instalação:

- **No `tmux`**, o Claude usa a primeira linha da barra e o `agy` a segunda, cada um só com o próprio painel em foco. Fora do `agy`, a segunda linha fica para a máquina e os avisos do Claude; o `--uninstall` a mantém enquanto eles existirem.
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
