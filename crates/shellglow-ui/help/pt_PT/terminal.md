# Terminais {#terminal}

A página **Terminais** mostra o terminal do separador em que está. Quando não há nada aberto, diz **Nenhum terminal aberto** e oferece **Servidores** e **Terminal local**.

A barra de ferramentas por cima do terminal tem, da esquerda para a direita: **Dividir para a direita**, **Dividir para baixo**, **Quatro painéis**, **Focar um painel**, **Escrever em todos os painéis**, **Gravar a saída**, **Gravar uma macro** e **Procurar**, e à direita **Guardar área de trabalho** e **Ficheiros neste servidor**.

#### Teclas do dia a dia

- **Ctrl+Shift+C** copia o texto selecionado, e **Ctrl+Shift+V** ou **Shift+Insert** cola.
- Selecione texto com o rato; o duplo clique seleciona uma palavra. O clique com o botão do meio cola.
- Clique com o botão direito para ver um menu: **Copiar**, **Colar**, **Selecionar tudo**, **Procurar**, **Dividir para a direita**, **Dividir para baixo**, **Ficheiros neste servidor**, **Realce…**, **Só leitura**, **Limpar histórico do ecrã**, **Repor terminal** e **Guardar texto num ficheiro**.
- **Shift+Page Up** e **Shift+Page Down** percorrem a saída anterior. Depois de subir, **Voltar ao fim** aparece na barra de ferramentas e leva-o de novo ao fundo; escrever também o faz.
- **Ctrl+=** e **Ctrl+-** aumentam ou diminuem o texto.
- **Ctrl+Espaço** sugere comandos que escreveu antes.

Quando o terminal fica mais estreito ou mais largo, por exemplo ao abrir o painel de ficheiros ao lado, o texto que já está no ecrã volta a ser repartido pela nova largura, como noutros terminais: o fim de uma linha comprida passa para a linha seguinte, a começar na margem esquerda. O que o servidor desenhou para a largura antiga, como uma mensagem de boas-vindas, pode parecer desarrumado até voltar a ser mostrado. O servidor fica a saber o novo tamanho assim que para de redimensionar.

As ligações na saída podem ser clicadas. Se o texto de uma ligação esconder para onde ela vai realmente, o Shellglow pergunta primeiro **Abrir esta ligação?**. **Só leitura** impede que o que escreve chegue à sessão, o que é útil quando só quer observar.

Pode alterar o tipo de letra, as cores, o cursor e o histórico do ecrã nas [Definições](#settings). Todos os atalhos de teclado estão em [Atalhos de teclado](#shortcuts).

@index: terminal; copiar; colar; histórico do ecrã; Ctrl+Shift+C; Ctrl+Shift+V; zoom; Só leitura; menu do botão direito; repartir linhas; redimensionar; Voltar ao fim

## Separadores {#terminal-tabs}

Cada sessão abre num separador na barra de título. Um ponto no separador mostra o estado: verde quando está ligado, âmbar enquanto liga ou tenta de novo, vermelho quando terminou. Um separador com saída nova que ainda não viu aparece a negrito, com um pequeno ponto.

A marca de um separador distingue-se pela forma além da cor: um ponto cheio quando está ligado, um anel enquanto liga ou tenta de novo e uma cruz quando terminou. Com o teclado, **Tab** chega ao separador da frente; **Esquerda** e **Direita** percorrem os separadores, **Enter** abre um, **F2** muda-lhe o nome, **Delete** fecha-o e **Shift+F10** abre o menu. Num terminal, que fica com essas teclas, encontre **Mudar o nome do separador** e **Menu do separador** com **Ctrl+K**, ou atribua-lhes teclas em [Atalhos de teclado](#shortcuts).

#### Abrir e fechar

- **Ctrl+T** ou o botão **+** (**Novo separador**) abre um novo separador com os seus servidores, pronto para escolher um ou escrever um endereço.
- **Ctrl+Shift+T** abre um terminal neste computador.
- Feche um separador com o seu **×** (**Fechar separador**), com o clique do botão do meio, ou com **Fechar** no seu menu. Se ainda houver algo ligado, o Shellglow pergunta primeiro **Fechar este separador?**.
- **Ctrl+Shift+W** fecha o painel em que está, na página Terminais e num novo separador.
- Um terminal neste computador conta como ligado até a sua shell terminar; uma vista dos comandos de um programa de IA não conta. Para fechar sem perguntas, desligue **Confirmar antes de fechar uma sessão em curso** em [Definições › Terminal](#settings-terminal).

#### Passar de um separador para outro

**Ctrl+Tab** vai para o separador seguinte e **Ctrl+Shift+Tab** para o anterior. **Alt+1** a **Alt+9** saltam diretamente para um separador.

#### Reorganizar

- Arraste um separador ao longo da barra para mudar o seu lugar.
- Arraste um separador para fora da janela para lhe dar uma janela própria. Os separadores nessa janela funcionam da mesma forma.
- Para o trazer de volta, clique com o botão direito e escolha **Voltar à janela principal**. **Abrir numa janela própria**, no mesmo menu, faz o contrário.
- Arraste um separador para baixo, por cima do terminal, e quando aparecer **Largue para o mostrar ao lado destes**, largue-o: passa a ser um painel ao lado dos outros.
- Mantenha um separador arrastado por cima de outro durante um momento para trazer esse separador para a frente.

Faça duplo clique num separador, ou escolha **Mudar o nome** no seu menu, para lhe dar outro nome. **Cor do separador**, no editor do servidor, dá cor aos separadores de um servidor.

#### Separadores de programas de IA

Quando um programa de IA trabalha num separador, o separador diz que programa é. O que escreve num terminal que um programa tem não é enviado, nem guardado para ser enviado depois; assuma o controlo do terminal para escrever nele. Para deixar um programa de IA escrever num terminal aberto por si, escolha **Partilhar com agente de IA…** no menu do separador. Consulte [A quem um terminal obedece](#ai-share).

@index: separadores; novo separador; fechar separador; Ctrl+T; Ctrl+Tab; arrastar separador; janela própria; mudar o nome do separador; terminal de IA; Partilhar com agente de IA

## Painéis divididos {#terminal-split}

Um separador pode mostrar até 16 terminais lado a lado, chamados painéis.

- **Dividir para a direita** (**Ctrl+Shift+D**) acrescenta um painel ao lado daquele em que está.
- **Dividir para baixo** (**Ctrl+Shift+E**) acrescenta um painel por baixo.
- **Quatro painéis** enche o separador com uma grelha de quatro.

Um painel novo abre outra sessão no mesmo servidor, ou outra linha de comandos neste computador.

Arraste o espaço entre dois painéis para mudar o tamanho deles. Clique num painel, ou use **Alt+Shift** com uma seta, para passar de um painel para outro. O painel em que está tem uma margem colorida.

#### Redimensionar com o teclado

**Ctrl+Alt+Shift** com uma seta (no Linux, **Ctrl+Shift** com uma seta; num Mac, **⇧⌘** com uma seta) move um limite do painel em que está nessa direção, um passo de cada vez: o limite direito ou inferior quando há um painel para lá dele, senão o esquerdo ou superior. Nenhum painel fica pequeno demais para se usar, e o teclado continua onde estava. Com um só painel, essas teclas vão para o programa do terminal. Num Mac, não fazem nada nesse caso.

**Aumentar o painel**, **Diminuir o painel** e **Igualar os painéis** estão no menu do botão direito e na paleta de comandos, que também tem as quatro direções. Nenhum dos três tem teclas até lhas atribuir em [Definições › Atalhos de teclado](#settings-keyboard-shortcuts).

A linha entre dois painéis também se alcança com **Tab** a partir da barra de ferramentas: as setas movem-na, **Home** iguala os painéis e **Escape** volta ao painel. Os tamanhos são guardados com o separador, por isso um espaço de trabalho repõe-nos.

#### Mover um painel

Cada painel tem uma barra de título. Arraste-a:

- para cima de outro painel, para trocá-los (**Trocar de lugar**);
- para os separadores, para fazer dele um separador próprio (**Separador próprio**);
- para fora da janela, para lhe dar uma janela própria (**Janela própria**).

Feche um painel com o **×** da sua barra de título. Se o terminal ainda estiver ligado, o Shellglow pergunta primeiro **Fechar este painel?**. Quando um separador só tem um painel, a barra de título fica escondida.

@index: painéis divididos; dividir para a direita; dividir para baixo; quatro painéis; grelha; Ctrl+Shift+D; Ctrl+Shift+E; mover painel

## Modo de foco {#terminal-focus}

Quando um separador tem vários painéis, **Focar um painel** (o botão na barra de ferramentas) mostra só o painel em que está, a ocupar o separador todo. Os outros painéis continuam a funcionar sem estarem à vista.

Clique de novo no botão para voltar a ver todos os painéis. Dividir o separador também os traz todos de volta.

O modo de foco pertence ao separador: os outros separadores mantêm a sua própria disposição.

@index: modo de foco; um painel; tamanho completo; ampliar painel

## Escrever em vários painéis {#terminal-broadcast}

Às vezes quer escrever o mesmo em vários servidores de uma vez, por exemplo para verificar uma definição em cada um.

1. Abra os servidores como painéis de um mesmo separador (consulte [Painéis divididos](#terminal-split)).
2. Clique em **Escrever em todos os painéis** na barra de ferramentas.
3. A barra de título de cada painel passa a ter um botão **Escrever também aqui**. Ligue-o em cada painel que deve receber o que escreve.

O que escrever no painel em que está é então enviado também para todos os painéis escolhidos. Clique de novo em **Escrever em todos os painéis** para parar.

Tenha cuidado: um comando escrito assim é executado em todos os servidores escolhidos ao mesmo tempo. Para enviar um comando guardado a muitos servidores, um excerto costuma ser mais claro (consulte [Excertos](#snippets)).

@index: difusão; escrever em todos os painéis; Escrever também aqui; vários servidores; enviar para todos

## Gravar a saída e macros {#terminal-record}

#### Gravar a saída

Clique em **Gravar a saída** na barra de ferramentas para guardar num ficheiro de registo tudo o que o terminal mostra. O Shellglow diz **A gravar esta sessão** e aparece um ponto vermelho no painel. Clique de novo para parar (**Gravação parada**).

Para gravar um servidor sempre, ligue **Gravar a saída** na secção **Terminal** do editor do servidor. Os seus registos estão na página [Registos](#logs).

#### Gravar uma macro

Uma macro lembra-se do que escreve, para a poder reproduzir mais tarde.

1. Clique em **Gravar uma macro**.
2. Escreva normalmente.
3. Clique de novo no botão para parar. O Shellglow diz **Macro guardada como**, seguido do nome.

As suas macros ficam junto dos seus excertos, onde as pode renomear, editar e reproduzir (consulte [Macros](#snippets-macros)).

A sua organização pode desligar as macros.

@index: gravar a saída; registo da sessão; gravação; macro; gravar uma macro; reproduzir

## Procurar texto {#terminal-find}

Para procurar texto num terminal, incluindo o que já saiu do ecrã por cima:

1. Prima **Ctrl+Shift+F**, clique em **Procurar** na barra de ferramentas ou escolha **Procurar** no menu do botão direito.
2. Escreva na caixa **Procurar neste terminal**. As correspondências ficam marcadas enquanto escreve, e a caixa mostra quantas há.
3. Prima **Enter** ou clique em **Anterior** para ir para a correspondência acima, e em **Seguinte** para a de baixo.
4. Prima **Escape** ou clique em **Fechar** quando terminar.

Até onde pode procurar depende de quantas linhas o terminal guarda, o que pode alterar nas [Definições](#settings).

@index: procurar; pesquisar no terminal; Ctrl+Shift+F; pesquisa no histórico do ecrã

## Copiar e colar em segurança {#terminal-paste}

Colar num terminal executa comandos, por isso o Shellglow olha primeiro para o que cola. Se tiver várias linhas, ou parecer perigoso, o Shellglow mostra-o numa janela **Colar isto?** em vez de colar logo.

A janela diz o que encontrou, por exemplo que o texto:

- tem várias linhas, e cada uma pode ser executada de imediato;
- transfere algo e executa-o de imediato;
- altera um ficheiro de arranque da sua linha de comandos;
- extrai ficheiros por cima de todo o sistema, ou pode eliminar ou substituir muita coisa;
- tem carateres que não se veem, carateres de controlo, ou letras que só parecem normais;
- termina com uma mudança de linha, por isso corre logo.

As palavras arriscadas ficam marcadas no texto: a vermelho para **Pode não ter volta**, a âmbar para **Altera o sistema**. **Pode alterar o texto antes.** Depois escolha **Colar** (ou **Ctrl+Enter**), ou **Cancelar** (ou **Escape**).

O Shellglow também marca o texto colado, para que os programas que o suportam não o executem como se o tivesse escrito. Pode desligar estas verificações, e acrescentar uma pausa depois de cada linha para dispositivos série lentos, nas [Definições](#settings).

@index: proteção ao colar; Colar isto?; colagem perigosa; colar várias linhas; colagem delimitada; área de transferência

## Linhas de comandos locais {#terminal-local}

O Shellglow também abre terminais no computador à sua frente.

As linhas de comandos que encontra aparecem em **Este computador**, na página **Servidores**. No Windows podem ser o PowerShell 7, o PowerShell, a Linha de Comandos, o Git Bash e cada distribuição WSL instalada. No Linux e no macOS são a sua própria linha de comandos e as outras instaladas, como bash e zsh. Clique numa para a abrir. No Flatpak são as linhas de comandos do seu computador, executadas fora da sandbox, e não as que vêm dentro dela.

**Ctrl+Shift+T**, o botão **Terminal local** e **Novo terminal** no menu da área de notificação abrem a primeira linha de comandos da lista.

Para guardar uma linha de comandos em particular, com as suas próprias definições, acrescente um servidor e escolha o tipo de linha de comandos local (com um **Programa**) ou **WSL** (com uma **Distribuição**). Consulte [Tipos de ligação](#hosts-protocols).

Largar um ficheiro do seu computador num terminal local escreve o nome dele, pronto para um comando.

A sua organização pode desligar as linhas de comandos locais.

@index: linha de comandos local; PowerShell; Linha de Comandos; Git Bash; WSL; bash; terminal local; Ctrl+Shift+T

## Ficheiros ao lado de um terminal {#terminal-files}

Enquanto trabalha num terminal SSH, pode ver os ficheiros do servidor ao lado. Ao lado de uma shell deste computador, o painel mostra os ficheiros deste computador. Clique em **Ficheiros neste servidor** (**Ficheiros deste computador** numa shell local) na barra de ferramentas, ou escolha essa opção no menu do botão direito. Abre-se um painel de ficheiros à direita; arraste a margem esquerda para o alargar ou estreitar, e clique em **Esconder ficheiros** para o fechar.

Com **Seguir a pasta do terminal** ligado, o painel de ficheiros vai para a pasta em que o terminal está, sempre que muda de pasta. Isto funciona com o PowerShell, a Linha de comandos e o Git Bash no Windows, e com as shells no Linux. As outras shells locais são seguidas quando dizem ao Shellglow onde estão. Se ligar esta opção com uma shell local aberta, abra um novo separador para que funcione. No Flatpak, uma shell local só é seguida quando diz ao Shellglow onde está.

No painel de ficheiros pode:

- abrir pastas e editar ficheiros, como na página [Ficheiros](#files);
- escolher ficheiros e clicar em **Transferir** para os copiar para a sua pasta de Transferências;
- largar ficheiros do seu computador no painel (**Largue para copiar para aqui**) para os copiar para a pasta mostrada.

Ao lado de uma shell local não há nada para transferir, e o nome de um ficheiro largado é escrito no terminal.

Para levar o terminal para uma pasta, clique com o botão direito na pasta, no painel de ficheiros, e escolha **Mudar para aqui no terminal**. O Shellglow escreve o comando que muda de pasta nesse terminal, e só nesse, mesmo quando o que escreve vai para vários painéis ao mesmo tempo; a shell mantém tudo o resto, como o histórico e as variáveis. O teclado volta depois para o terminal. Aparece para uma pasta de cada vez, enquanto o terminal está ligado e não é só de leitura.

O Shellglow só executa o comando na shell com que o terminal foi aberto, e só enquanto essa shell espera numa linha de comandos vazia: nunca por cima do que já está escrito, dentro de um programa ou de um pedido de palavra-passe, nem enquanto um programa de IA usa o terminal. Consegue sabê-lo nas shells deste computador (exceto no Flatpak) e nas de servidores Linux, quando a shell mostra a sua linha de comandos habitual, uma que acaba em $, #, %, > ou ❯ e um espaço, ou uma cujo início e fim ela marca (OSC 133, muitas vezes chamado integração da shell; o Fish fá-lo a partir da versão 4.3). No PowerShell, na Linha de Comandos do Windows, no Ksh, no Nushell e no Fish anterior à versão 4, uma linha de comandos personalizada tem de ser marcada; nas outras, uma que já tenha antes um desses sinais e um espaço, como numa pasta chamada C# Projetos. Uma linha de comandos que é só > conta como o pedido do resto de um comando, exceto no tcsh, onde é a habitual. Numa shell sem editor de linha, como o dash, só conta a linha de comandos habitual. Algumas perguntas são iguais a uma linha de comandos, como as de **read -e** no Bash: responda-lhes primeiro, senão o comando serve de resposta. A linha de comandos para as linhas seguintes de um comando também pode ser igual, se tiver sido mudada por si ou por um tema da sua shell (**PS2**): acabe primeiro esse comando ou prima Ctrl+C, senão o do Shellglow passa a fazer parte dele.

Quando o comando não é executado, uma mensagem diz porquê. Se nada estiver escrito e a linha parecer mesmo assim uma linha de comandos vazia, por exemplo depois de **sudo -i** ou enquanto corre um programa que os seus ficheiros de arranque puseram em segundo plano, a mensagem propõe **Escrevê-lo**, que põe lá o comando sem o executar, para o ver e premir Enter. Na maioria dos outros casos, propõe **Copiar comando**. O que escreve conta como escrito até premir Enter ou Ctrl+C, mesmo uma tecla que um programa recebeu, como q.

Uma letra como é e alguns sinais podem aparecer como números no comando, para que a shell os leia bem. Depois de **Escrevê-lo** ou **Copiar comando**, o Fish anterior à versão 3.4 pode não os ler. Um caminho que não pode ser escrito com segurança é recusado. As shells de servidores Windows e as pastas de rede sem letra de unidade não são suportadas.

As transferências aparecem no fundo do painel. Quando não há ficheiros para mostrar, o painel diz porquê: **Sem ficheiros para mostrar** quando o separador não é uma ligação SSH nem uma shell deste computador (o WSL tem os seus próprios ficheiros), com **Escolher um servidor** e **Ficheiros deste computador**; **A ligar…** enquanto o terminal se liga; e **Sem ligação** quando a ligação terminou, com **Ligar de novo** para um servidor guardado. Os ficheiros aparecem sozinhos assim que o terminal está ligado, também depois de voltar a ligar, e o painel nunca mostra ficheiros de uma ligação que terminou.

@index: painel de ficheiros; ficheiros ao lado do terminal; Seguir a pasta do terminal; Mudar para aqui no terminal; cd; transferir; enviar; arrastar e largar

## Ligar de novo {#terminal-reconnect}

Quando uma ligação não está simplesmente a funcionar, uma nota no fundo do painel diz o que se passa, como **A ligar…** ou porque terminou a sessão. Quando volta a ligar, a nova sessão começa numa linha própria, por baixo do que o terminal mostra. Com uma porta série, o texto continua onde parou.

#### Quando a ligação cai

Se uma ligação se perder, o Shellglow tenta de novo sozinho e diz **Ligação perdida. Nova tentativa em** tantos segundos. A espera aumenta depois de cada tentativa, até um limite (60 segundos, a não ser que o altere nas [Definições](#settings)).

Pode desligar isto para um servidor com **Ligar de novo quando a ligação cair** no editor do servidor, ou para todos nas Definições.

#### Quando a sessão terminou

Quando a sessão termina, por exemplo porque saiu ou porque o servidor fechou a ligação, a nota diz porquê. Escolha **Ligar de novo**, ou prima **Enter** no painel, para a recomeçar. **Fechar** fecha o painel.

Se uma ligação continuar a falhar, consulte [Quando uma ligação falha](#trouble-connect) e [Quando uma sessão termina](#trouble-ended).

@index: ligar de novo; ligação perdida; Ligar de novo; ligação interrompida; sessão terminada

## Chaves dos servidores {#terminal-server-keys}

Cada servidor SSH tem uma chave que prova que é o servidor que pretendia. O Shellglow lembra-se da chave de cada servidor e verifica-a sempre que se liga.

#### Um servidor novo

Da primeira vez que se liga a um servidor, o Shellglow pergunta se confia nele e mostra a sua impressão digital. **Nunca se ligou a este servidor. Confirme que a impressão digital é a que espera.** Escolha:

- **Confiar** para ligar e lembrar a chave;
- **Só desta vez** para ligar sem a lembrar;
- **Cancelar** para parar.

#### Uma chave que mudou

Se a chave de um servidor for diferente da que o Shellglow conhece, ele avisa que a chave do servidor mudou (**A chave de**, seguido do nome do servidor, **mudou**) e mostra as duas chaves (**Era:** e **Agora:**). **Alguém pode estar a fazer-se passar por este servidor, ou foi reinstalado. Continue só se souber porquê.** Se não tiver a certeza, escolha **Cancelar** e pergunte a quem gere o servidor.

A definição **Chaves de servidor desconhecidas** pode aceitar servidores novos sem perguntar, ou recusar qualquer servidor ainda desconhecido. Uma chave que mudou nunca é aceite em silêncio.

@index: chave do servidor; chave do anfitrião; impressão digital; Confiar; Só desta vez; chave alterada; servidores conhecidos
