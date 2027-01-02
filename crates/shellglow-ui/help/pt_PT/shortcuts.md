# Atalhos de teclado {#shortcuts}

Tudo no Shellglow pode ser usado com o teclado. Este capítulo lista os atalhos que existem, agrupados pelo sítio onde funcionam, com as teclas que trazem de origem. A maioria pode ser alterada, ficar sem teclas ou receber teclas em [Definições › Atalhos de teclado](#settings-keyboard-shortcuts), que mostra sempre as teclas como estão agora.

Algumas coisas a saber:

- Enquanto o Shellglow está bloqueado, nenhum atalho funciona além da ajuda: só o ecrã de bloqueio recebe teclas.
- Dentro dos terminais usam-se atalhos com **Ctrl+Shift** porque os programas no servidor usam as teclas **Ctrl** simples (lá, **Ctrl+C** para um comando).
- Enquanto um terminal tem o teclado, as teclas que os seus programas usam (como **Ctrl+K**, **Ctrl+R**, **Alt+B**, as setas e **F2** a **F12**) vão para o terminal, a não ser que as tenha dado a uma ação. É por isso que **Ctrl+K** abre a paleta em todo o lado menos num terminal, até a gravar para a paleta.
- O menu do botão direito de um terminal, a paleta de comandos e as dicas dos botões mostram as teclas de cada ação como estão agora.
- As teclas que percorrem uma janela ou uma lista (**Tab**, as setas, **Enter**, **Esc**, **Espaço**) são as mesmas que noutros programas e não podem ser alteradas.
- No Linux, a tecla Windows chama-se **Super**. As combinações com ela, e outras teclas que o sistema guarda para si, não podem ser atalhos (consulte [Definições › Atalhos de teclado](#settings-keyboard-shortcuts)).
- Num Mac, **Comando** (⌘) substitui **Ctrl** nos atalhos, e as teclas aparecem com os símbolos do Mac, como **⌘K**. Num terminal, **Control** (⌃) continua a ser do terminal, e **⌘C** e **⌘V** copiam e colam, a não ser que dê outras teclas a Copiar ou a Colar. Os programas num terminal nunca recebem teclas ⌘, por isso ⌘K abre a paleta também aí.
- Num Mac, com as teclas predefinidas, nenhum atalho muda de separador: o macOS reserva **⌘Tab** e **⇧⌘Tab** para alternar entre aplicações, e **Option** (⌥) com uma letra ou um dígito escreve um carácter em vez de executar um atalho, o que impede **⌥1** a **⌥9** (separadores 1 a 9), **⌥Z** (quebra de linhas) e a opção **⌥F** para aceitar uma palavra do Assistente IA. O macOS também reserva **⌘Espaço** (Spotlight) e **⌘H** (ocultar). Os atalhos de **⌘** com uma letra precisam de uma disposição de teclado latina; em disposições cirílicas, gregas e semelhantes, **⌘C** e **⌘V** não copiam nem colam num terminal (o menu continua a copiar e a colar). Pode dar outras teclas às ações em [Definições › Atalhos de teclado](#settings-keyboard-shortcuts) (as teclas com **Control** (⌃) ainda não podem ser usadas como atalhos).

@index: atalhos de teclado; teclas de atalho; teclas; teclado; alterar atalhos; teclas para o terminal

## Janela e páginas {#shortcuts-window}

Funcionam em qualquer sítio da janela principal.

- **F1**: abre esta ajuda na página sobre o sítio onde está.
- **Ctrl+K**: abre ou fecha a paleta de comandos (num terminal, só depois de a gravar para a paleta).
- **Ctrl+,** (vírgula): abre as Definições.
- **Ctrl+Shift+H**: abre os Servidores.
- **Bloquear o Shellglow**, **Novo servidor** e **Importar servidores** não têm teclas até lhes dar algumas.
- **Tab** e **Shift+Tab**: passam para o controlo seguinte ou anterior.
- **Espaço** ou **Enter**: prime o botão que tem o teclado, ou abre a página de um elemento da barra lateral.
- **Delete**: numa área de trabalho guardada na barra lateral, remove-a.

@index: F1; ajuda; Ctrl+K; Ctrl+,; Ctrl+Shift+H; Tab; atalho das Definições

## Separadores e painéis {#shortcuts-tabs}

- **Ctrl+T**: um novo separador.
- **Ctrl+Shift+T**: um novo terminal neste computador, com a sua shell habitual.
- **Ctrl+Tab** e **Ctrl+Shift+Tab**: o separador seguinte ou anterior.
- **Alt+1** a **Alt+9**: vai para o separador 1 a 9.
- **Ctrl+Shift+W**: fecha o painel em que está.
- **Ctrl+Shift+D**: divide o painel, com o novo à direita.
- **Ctrl+Shift+E**: divide o painel, com o novo em baixo.
- **Alt+Shift+Esquerda**, **Direita**, **Cima** e **Baixo**: passam para o painel nessa direção.
- **Ctrl+Alt+Shift** com uma seta (no Linux, **Ctrl+Shift** com uma seta; num Mac, **⇧⌘** com uma seta): redimensiona o painel nessa direção (consulte [Painéis divididos](#terminal-split)).
- **Ctrl+=** (ou **Ctrl++**): aumenta o texto do terminal.
- **Ctrl+-**: diminui o texto do terminal (na página Terminais).
- **Ctrl** e a roda do rato sobre um terminal: aumenta ou diminui o texto.

As teclas de dividir, de mudar de painel e de o redimensionar funcionam na página Terminais. **Ctrl+Shift+W** também, e fecha ainda um novo separador. O tamanho de texto escolhido assim é a definição **Tamanho de letra do terminal**.

@index: separadores; painéis; dividir; Ctrl+T; Ctrl+Tab; Alt+1; zoom; tamanho do texto

## Num terminal {#shortcuts-terminal}

- **Ctrl+Shift+C**: copia o texto selecionado.
- **Ctrl+Shift+V** ou **Shift+Insert**: cola. Um clique com o botão do meio do rato também cola.
- **Ctrl+Shift+F**: procura texto neste terminal. Na caixa de procura, **Enter** vai para a ocorrência anterior e **Escape** fecha-a.
- **Ctrl+Shift+I**: liga ou desliga o Assistente IA para o servidor do terminal em que está, como o botão do robô (consulte [Assistente IA](#settings-assist)). Enquanto há uma sugestão, a **Seta para a direita** aceita-a e **Ctrl+Seta para a direita** aceita uma palavra; **Esc** fecha uma observação e continua a chegar ao terminal.
- **Shift+Page Up** e **Shift+Page Down**: andam um ecrã para trás e para a frente no histórico.
- **Ctrl+Espaço**: sugere comandos que já usou. **Cima** e **Baixo** percorrem-nos, **Tab** ou **Enter** escolhe um, **Escape** fecha a lista.
- **Enter**, depois de uma sessão terminar: liga de novo ao servidor.

Quando o Shellglow pergunta antes de colar (várias linhas, ou algo que parece perigoso), **Ctrl+Enter** cola e **Escape** cancela. No campo de texto desta janela, **Enter** acrescenta uma linha; estas teclas são fixas, como as das outras janelas, e não estão na lista de atalhos.

Todas as outras teclas, incluindo as teclas de função, vão para o programa no terminal. **Guardar área de trabalho** e **Ficheiros neste servidor** não têm teclas até lhes dar algumas.

@index: copiar; colar; Ctrl+Shift+C; Ctrl+Shift+V; procurar no terminal; histórico do ecrã; sugestões de comandos; ligar de novo

## Num documento {#shortcuts-documents}

Funcionam num ficheiro aberto num separador (consulte [Editar ficheiros](#files-edit)). Estão listados em **Documentos**, em [Definições › Atalhos de teclado](#settings-keyboard-shortcuts).

- **Ctrl+S**: guarda o documento onde está o seu ficheiro.
- **Ctrl+Shift+S**: guarda-o com outro nome.
- **Ctrl+F**: procura texto no documento. **Ctrl+H** procura e substitui.
- **Ctrl+G**: vai para uma linha pelo seu número.
- **Alt+Z**: quebra as linhas mais largas do que o painel, ou deixa de as quebrar.
- **Ctrl+W**: fecha o documento. Pergunta primeiro quando há alterações por guardar.
- **F5**: executa o script do separador, tal como está agora no editor. **Shift+F5** fá-lo parar. Em qualquer outro documento não fazem nada (consulte [Executar um script](#scripts-run)).
- **Ler de novo** e **Comparar com o que está guardado** não têm teclas até lhes dar algumas.

As teclas para andar no texto, selecionar, copiar, colar e anular são as habituais e não podem ser alteradas. As teclas dos separadores e dos painéis continuam a funcionar enquanto escreve num documento.

Numa comparação, **F8** ou **Alt+Baixo** vai para a alteração seguinte, e **Shift+F8** ou **Alt+Cima** para a anterior (consulte [Comparar ficheiros lado a lado](#files-compare)).

@index: teclas dos documentos; Ctrl+S; guardar; Ctrl+F; procurar; substituir; ir para a linha; quebra de linhas; Ctrl+W; F5; executar script; Shift+F5; parar script; F8; alteração seguinte

## Num ambiente de trabalho remoto {#shortcuts-desktops}

Enquanto um ambiente de trabalho remoto tem o teclado, todas as outras teclas vão para o computador remoto.

- **Ctrl+Alt+Home**: devolve o teclado ao Shellglow. Um clique no ambiente de trabalho volta a entregar-lho.
- **Ctrl+Alt+Enter**: ecrã inteiro, e de volta.
- **Ctrl+Alt+End**: envia Ctrl+Alt+Del para o computador remoto.

Outras combinações de teclas que o seu computador guarda para si estão em **Enviar teclas especiais**, na barra de ferramentas do ambiente de trabalho (veja [Ambientes de trabalho remotos](#hosts-desktops)).

@index: teclas do ambiente de trabalho remoto; Ctrl+Alt+Home; Ctrl+Alt+Enter; Ctrl+Alt+End; devolver o teclado

## Paleta de comandos {#shortcuts-palette}

A paleta encontra servidores, páginas, excertos, scripts, ferramentas e ações, e liga-se a um endereço que escreva, como ssh user@host.

- **Ctrl+K**: abre-a e fecha-a. O botão da paleta na barra de título mostra as suas teclas como estão agora.
- Escreva para procurar; as ações mostram as suas teclas ao lado; **Cima** e **Baixo** percorrem o que encontrou.
- **Enter**: executa o que está realçado.
- **Escape**: fecha-a.

@index: paleta de comandos; Ctrl+K; ligação rápida; procurar servidores

## Diálogos, listas e ecrã de bloqueio {#shortcuts-dialogs}

Em diálogos e perguntas:

- **Enter**: confirma (o mesmo que o botão principal).
- **Escape**: cancela e fecha. No editor de servidores, fecha-o sem guardar.
- **Tab** e **Shift+Tab**: passam entre os controlos do diálogo; o teclado fica nele até fechar.

Em listas e controlos:

- Numa lista para escolher, **Cima** e **Baixo** escolhem a opção anterior ou seguinte.
- Numa caixa de número, **Cima** e **Baixo** sobem ou descem um passo.
- Num menu, **Cima** e **Baixo** movem, **Enter** escolhe, **Escape** fecha.

No ecrã de bloqueio:

- **Enter**: desbloqueia com o que escreveu.
- **Tab**: passa só entre os controlos do próprio ecrã de bloqueio.
- **Escape**, enquanto é pedido um PIN: usar antes a palavra-passe mestra.
- Noutra janela do Shellglow (um ecrã remoto, por exemplo), **Enter** ou **Espaço** traz a janela principal, onde desbloqueia.

Consulte [O ecrã de bloqueio](#vault-lock).

@index: diálogos; Escape; Enter; ecrã de bloqueio; desbloquear; Tab

## A janela de ajuda {#shortcuts-help}

- **F1**, em qualquer janela do Shellglow e no ecrã de bloqueio: abre a ajuda na página sobre o sítio onde está: a caixa de diálogo aberta, a ferramenta ou o servidor mostrado, a página das definições ou a página da janela. O Shellglow guarda a tecla F1 para isto, por isso um programa que corre num terminal não a recebe.
- **Tab**: passa entre as partes da janela de ajuda (os separadores Conteúdo, Índice e Procurar, a lista, os botões Voltar e Avançar, a página e as páginas indicadas em **Ver também**).
- **Alt+Esquerda** e **Alt+Direita**: para trás e para a frente nas páginas que já viu. As suas teclas também podem ser alteradas; as dicas dos botões Voltar e Avançar mostram-nas.
- **Escape**: fecha a janela de ajuda, a partir de qualquer parte dela, mesmo com palavras escritas num campo. O que escreveu no Índice e em Procurar continua lá da próxima vez que a abrir.

Nos separadores **Conteúdo**, **Índice** e **Procurar**, **Enter** ou **Espaço** abre o separador.

Na árvore do Conteúdo:

- **Cima** e **Baixo**: a página anterior ou seguinte; **Home** e **End**: a primeira ou a última.
- **Direita**: abre um capítulo (ou entra nele quando já está aberto); **Esquerda**: fecha-o, ou sobe para o seu capítulo.
- **Enter** ou **Espaço**: abre ou fecha um capítulo.

Nos separadores Índice e Procurar, escreva no campo e prima **Baixo** para ir para a lista. Aí, **Cima**, **Baixo**, **Home** e **End** movem, e **Enter** ou **Espaço** abre a página.

Na própria página, **Cima** e **Baixo** deslocam um pouco, **Page Up**, **Page Down** e **Espaço** um ecrã, e **Home** e **End** vão para o início ou para o fim.

@index: janela de ajuda; F1; conteúdo; índice; procurar na ajuda; Alt+Esquerda; voltar; fechar a ajuda; Escape
