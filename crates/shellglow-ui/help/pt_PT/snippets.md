# Excertos e macros {#snippets}

Um excerto é um script que usa com frequência, guardado uma vez para nunca mais ter de o escrever. Uma macro é uma gravação do que escreveu num terminal, que o Shellglow pode voltar a escrever por si. Ambos ficam na página **Excertos**, que abre a partir da barra à esquerda.

A lista mostra os seus excertos, ordenados por pacote e depois por nome, com a primeira linha de cada script por baixo. As macros aparecem a seguir, em **Macros**. Escreva em **Procurar**, no topo, para reduzir a lista: a procura abrange nomes, pacotes e o texto dos scripts.

Cada excerto tem três botões à direita:

- **Executar neste terminal** escreve-o no terminal que está a usar.
- **Executar nos servidores escolhidos** executa-o nos servidores assinalados em **Executar em**.
- **Remover** elimina-o. Uma mensagem permite anular durante alguns instantes.

A sua organização pode desligar os excertos ou as macros. Se o fez, a execução é recusada com uma mensagem a explicá-lo. Consulte [Regras da sua organização](#policies).

@index: excertos; scripts; comandos guardados; macros; página Excertos; procurar excertos

## Escrever um excerto {#snippets-write}

Prima **Novo excerto** no topo da página **Excertos**. Abre-se uma caixa com três campos:

- **Nome**: como o excerto aparece na lista. Se o deixar vazio, o Shellglow usa o início da primeira linha do script.
- **Pacote**: um grupo opcional, como Servidores web ou Cópias de segurança. Os excertos do mesmo pacote ficam juntos e a lista mostra-os como pacote / nome.
- **Script**: os próprios comandos, um por linha, exatamente como os escreveria.

Prima **Guardar** (ou Enter no campo do nome) para o guardar. Um excerto com o script vazio não é guardado.

Para alterar um excerto mais tarde, clique no nome dele na lista. Abre-se a mesma caixa, agora com o título **Editar excerto**.

Um script pode ter variáveis que preenche de cada vez que é executado, como o nome de um serviço ou de uma pasta, e algumas que o Shellglow preenche sozinho, como o endereço do servidor. Consulte [Variáveis](#snippets-blanks).

@index: novo excerto; editar excerto; pacote; script; nome do excerto

## Variáveis {#snippets-blanks}

Uma variável é uma palavra entre chavetas duplas, como {{servico}}. De cada vez que o excerto é executado, o Shellglow pergunta por ela numa pequena caixa, uma variável de cada vez, e põe a sua resposta no lugar dela.

Por exemplo, o script

sudo systemctl restart {{servico}}

pergunta por **servico**; escreva nginx e o comando executado é sudo systemctl restart nginx.

As variáveis permitem ainda:

- **Uma resposta sugerida.** Escreva {{pasta:/tmp}} e a caixa já começa com /tmp preenchido. Pode mantê-lo ou escrever outra coisa.
- **A mesma variável duas vezes.** Se {{ficheiro}} aparece em vários sítios, a pergunta é feita uma só vez e todos os sítios recebem a mesma resposta.
- **Texto que só parece uma variável.** Chavetas que não contêm um nome simples, como {{.Names}} usado por alguns programas, ficam exatamente como estão. Para manter um {{ verdadeiro no script, escreva uma barra invertida antes dele.

O que escrever é posto exatamente como o escreveu, por isso uma resposta pode ser várias opções ou um caminho com um carácter universal; ponha aspas no script à volta de uma variável cuja resposta deva ficar uma só palavra. Um programa de IA nunca as preenche.

Se fechar a caixa sem responder, o excerto não é executado.

@index: espaços a preencher; variáveis; marcadores; chavetas; valor sugerido

### Variáveis que o Shellglow preenche {#snippets-built-in}

Estas cinco nunca são perguntadas. O Shellglow preenche-as a partir do servidor onde o excerto é executado:

- {{host}}: o nome do servidor, tal como está guardado no Shellglow.
- {{address}}: o endereço do servidor, tal como o Shellglow se ligou a ele.
- {{user}}: o nome do utilizador com sessão iniciada.
- {{hostname}}: o nome que o próprio servidor tem, que pode ser diferente do nome guardado.
- {{uptime}}: há quanto tempo o servidor está ligado, como up 3 days, 4 hours.

Por exemplo, echo {{user}} em {{host}}, ligado há {{uptime}} é executado em cada servidor com os valores dele.

O Shellglow não cola os valores no seu script. Começa a linha com os que o script usa, como SG_HOST=web-1; e põe a variável onde escreveu {{host}} (e da mesma forma SG_ADDRESS, SG_USER, SG_HOSTNAME e SG_UPTIME), escrita de acordo com as aspas à volta: "$SG_HOST" fora de aspas, ${SG_HOST} dentro de aspas duplas ou de um here-document, e '"$SG_HOST"' dentro de aspas simples, o que as fecha, lê a variável e as volta a abrir. Assim, o valor passa tal como está e nunca é executado como comando no seu script. As três primeiras já o Shellglow conhece. As duas últimas só o servidor as conhece: o Shellglow pergunta-as à shell do servidor, com um pequeno comando como $(hostname), quando o excerto é executado. Quando o Shellglow não conhece o utilizador, pergunta-o à shell do servidor da mesma forma. Quando não conhece o endereço, a shell do servidor dá o endereço pelo qual chega a outras redes (ip route, no Linux), senão o seu primeiro endereço (hostname -I, também só no Linux), ou o seu nome quando não há nenhum.

O Shellglow só põe um nome, endereço ou utilizador guardado feito de letras e algarismos sem acentos e dos sinais . _ : @ - (sem começar por -), e % só num endereço IPv6 como fe80::1%eth0. Qualquer outro é recusado, esteja a variável onde estiver no script, porque um programa a que o script o passe (eval, ssh, sh -c, awk, sudo bash <<EOF e muitos outros) pode voltar a lê-lo como código. A mensagem diz isso: mude o nome do servidor, ou escreva o valor no excerto. Por exemplo, com um servidor guardado como web 1, echo {{host}} é recusado, e com web-1 é executado. O que o próprio servidor lê ({{hostname}}, {{uptime}}, e um endereço ou utilizador que o Shellglow não conhece) é permitido em qualquer sítio. Um here-document cuja palavra final está entre aspas (<<'EOF') não preenche nada, por isso uma variável aí também é recusada, tal como uma que venha depois de um case dentro de $(…) ou de uma subshell, ou depois de aspas ou de um comando dentro de $((…)), onde o Shellglow não consegue distinguir as aspas.

Estas variáveis precisam de uma shell POSIX no servidor: sh, bash ou zsh, como em quase todos os servidores Linux ou Unix. fish, csh e PowerShell não as entendem e, num servidor que o Shellglow sabe que corre Windows, o excerto é recusado com uma mensagem. O Shellglow fica a saber o sistema de um servidor da primeira vez que se liga a ele, e reconhece o Windows pela forma como a linha de comandos ou o PowerShell respondem. São variáveis simples da shell, não exportadas, por isso uma shell que o seu script inicie (sudo sh -c, bash script.sh) não as vê; o texto que lhe passa na linha de comandos, como sudo sh -c 'echo {{host}}', recebe o valor.

Quando um programa de IA executa um excerto, estas cinco são preenchidas da mesma forma, com uma diferença: a linha é escrita antes de lhe ser perguntado e antes de qualquer ligação, por isso {{address}} é o endereço guardado e {{user}} é lido no servidor, como o utilizador com que o Shellglow inicia sessão. Como a linha passa a definir variáveis, o Shellglow pergunta-lhe antes de a executar, a não ser que o tenha permitido de outra forma. Um excerto que pede outras variáveis só pode ser executado por si: um programa de IA que o tente é informado disso e nada é executado.

No editor de excertos, por baixo de **Script**, cada uma das cinco aparece com o que contém: prima uma para a acrescentar ao fim do script.

@index: variáveis incorporadas; servidor; endereço; utilizador; hostname; uptime; nome do servidor; endereço do servidor

## Executar um excerto num terminal {#snippets-here}

Para usar um excerto no terminal que tem à frente:

1. Clique no separador do terminal que quer usar, para que fique ativo.
2. Abra a página **Excertos**.
3. Prima **Executar neste terminal** ao lado do excerto.
4. Responda às variáveis que lhe forem pedidas.

O Shellglow volta ao terminal e escreve lá o script, seguido de Enter, tal como se fosse o utilizador a escrevê-lo. Um script com várias linhas é escrito linha a linha.

Se não houver nenhum terminal aberto, aparece **Escolha primeiro alguma coisa**. Abra primeiro uma sessão: consulte [Terminal](#terminal).

Como o script é escrito na sessão, é executado no contexto em que o terminal estiver nesse momento. Confirme que o terminal está na linha de comandos e não a meio de outro programa.

@index: executar neste terminal; inserir excerto; escrever excerto; terminal ativo

## Executar um excerto quando um servidor liga {#snippets-start}

Escolha o excerto nas definições do servidor, em **Terminal**, **Executar ao ligar**. O Shellglow escreve-o assim que o servidor estiver pronto, de cada vez que liga, também quando volta a ligar depois de a ligação cair.

É preenchido como quando o executa por si. Mas não está lá ninguém para responder: uma variável com uma resposta sugerida, como {{pasta:/tmp}}, recebe essa resposta, e um excerto com uma variável sem sugestão não é executado. As definições do servidor dizem-no quando o escolhe, e ao ligar uma mensagem indica o que ele pergunta.

O Shellglow também avisa quando o excerto foi entretanto removido, ou quando a sua organização desligou os excertos. O servidor liga na mesma.

@index: executar ao ligar; excerto de arranque; comando de arranque; script de início de sessão

## Executar um excerto em vários servidores {#snippets-hosts}

Pode executar um excerto em muitos servidores de uma vez, rever a execução antes de começar e acompanhar o que cada servidor faz.

#### Escolher os servidores

O painel **Executar em**, à direita da página **Excertos**, mostra os seus servidores SSH guardados: primeiro os favoritos, depois por nome, com os números contados (web-2 antes de web-10). Assinale os servidores que pretende.

- **Procurar servidores** reduz a lista por nome, endereço, grupo ou etiqueta. Só muda o que vê: os servidores assinalados continuam assinalados, e a linha por baixo da procura diz quantos estão escolhidos.
- **Selecionar tudo** assinala todos os servidores. Enquanto procura, passa a **Selecionar os encontrados** ou **Anular a seleção dos encontrados** e só altera os servidores à vista.
- **Limpar seleção** retira a marca a todos os servidores, à vista ou não.

Com o teclado: a tecla Tab chega à lista, as setas, Home, End, Page Up e Page Down movem-se nela, Espaço ou Enter assinalam um servidor e Ctrl+A assinala todos os que estão à vista.

#### Rever a execução

Prima **Executar nos servidores escolhidos** ao lado do excerto e responda às variáveis que lhe forem pedidas. O Shellglow mostra então o que vai acontecer: o nome do excerto, quantos servidores e quais, os respetivos grupos, o script e as suas respostas (a resposta a uma variável com nome de palavra-passe ou de token fica oculta). Diz também que servidores escolhidos ficam de fora e porquê, quais não responderam na última verificação, e avisa quando o script tem comandos que podem apagar ou substituir coisas. Nada é executado enquanto não premir **Executar em … servidores**. O que procurar ou assinalar depois não altera uma execução já revista. Prima **Cancelar** ou Escape para sair sem executar.

#### Acompanhar a execução

O painel à direita mostra quantos servidores terminaram, tiveram êxito, falharam, foram parados, estão em execução ou em espera, e há quanto tempo decorre. São executados dez servidores de cada vez; os outros esperam pela vez. Cada servidor mostra o seu estado por palavras, como **A ligar**, **Concluído com êxito**, **Falhou, código de saída 3**, **Tempo esgotado** ou **Resultado desconhecido**, e ao escolher um vê-se o que escreveu. **Só os que falharam** esconde os restantes. Há uma execução de cada vez.

O script corre sozinho, sem janela de terminal, por isso não pode responder a perguntas como o pedido de palavra-passe do sudo. Um servidor cujo script demore mais de dois minutos é apresentado como tempo esgotado. Um servidor removido, ou cujo endereço ou autenticação mudou depois de ter revisto a execução, fica de fora.

#### Parar

**Parar** termina toda a execução: os servidores em espera não chegam a começar e o Shellglow pede a cada um em execução que termine o script. **Parar neste servidor** faz o mesmo apenas no servidor escolhido. Parar não anula o que um servidor já fez. Quando um servidor não confirma que o script terminou, é apresentado como **Parado aqui; pode continuar a correr no servidor**: verifique-o antes de voltar a executar o script. Os terminais que tem abertos nesses servidores não são afetados.

#### No fim

**Repetir os que falharam** e **Repetir neste servidor** abrem a mesma revisão apenas para os servidores que falharam e avisam onde o script já tinha começado. **Copiar resultados** coloca na área de transferência o estado e a saída de cada servidor, sem o script nem as suas respostas. **Fechar resultados** volta aos servidores; **Mostrar a execução** traz os resultados de volta.

Os servidores que precisam de palavra-passe pedem-na como quando se liga a eles. Consulte [Servidores](#hosts).

@index: executar nos servidores escolhidos; vários servidores; muitos servidores; Executar em; resultados por servidor; parar uma execução; repetir os que falharam; selecionar todos

## Gravar e reproduzir macros {#snippets-macros}

Uma macro guarda o que escreveu num terminal para que o Shellglow o possa escrever outra vez mais tarde.

#### Gravar

1. Num terminal, prima o botão **Gravar uma macro** na barra por cima do terminal. Fica realçado enquanto grava.
2. Escreva os seus comandos como de costume.
3. Prima **Gravar uma macro** outra vez para parar. Uma mensagem diz **Macro guardada como** seguido do nome.

O nome é o primeiro comando que escreveu (encurtado, se for longo). Cada linha até ao Enter passa a ser um passo, e as pausas de mais de um segundo são guardadas como esperas (no máximo 30 segundos cada). Depois de uma tecla que pode terminar um programa, como **Ctrl+C**, também é guardada uma pausa mais curta. As letras que apagou com a tecla de retrocesso ficam de fora.

As palavras-passe nunca são gravadas: o que escrever enquanto o terminal esconde a escrita, ou o que não apareceu no ecrã, é descartado.

#### Reproduzir

As macros aparecem na página **Excertos**, em **Macros**. Abra o terminal que quer usar e depois prima **Reproduzir** ao lado da macro. O Shellglow passa para o terminal e escreve lá os passos. Fechar o separador para a reprodução.

#### Alterar

Clique numa macro para lhe mudar o nome ou os passos. Nada é reproduzido enquanto a edita.

- **Escrever** escreve texto. As teclas escrevem-se `<Enter>`, `<Tab>`, `<Esc>`, `<Up>` ou `<Ctrl+C>`; termine um comando com `<Enter>`. Para escrever uma destas palavras tal como está, escreva o `<` como `<lt>`.
- **Esperar** faz uma pausa de um número de segundos.
- **Esperar por texto** espera até o texto aparecer no terminal. Se não aparecer a tempo, a macro para aí.
- **Reproduzir uma macro** reproduz outra macro e depois continua.

`${HOST}`, `${USER}` e `${DATE}` representam o endereço do servidor, o utilizador e a data de hoje. Escreva `$${HOST}` para escrever `${HOST}` tal como está.

As setas mudam a ordem dos passos. Não escreva palavras-passe numa macro: seriam guardadas e escritas tal como estão. Se inicia uma macro com `--run-macro`, use o novo nome depois de o mudar.

A sua organização pode desligar as macros. Continua a poder mudar-lhes o nome, alterá-las e removê-las, mas não gravá-las nem reproduzi-las.

Prima **Remover** para eliminar uma macro; uma mensagem permite anular.

@index: macros; gravar uma macro; reproduzir macro; editar uma macro; mudar o nome de uma macro; gravar teclas; repetir escrita
