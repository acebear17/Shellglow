# Definições {#settings}

As Definições são o sítio onde decide o aspeto e o comportamento do Shellglow. Abra-as com **Definições**, no fundo da barra à esquerda, ou prima **Ctrl+,** (Ctrl e vírgula).

A página tem duas colunas. À esquerda está a lista de páginas de definições, em grupos; à direita estão as definições da página escolhida, uma por linha, por baixo de uma linha que diz para que serve a página. Cada linha mostra o nome da definição, uma explicação curta e o respetivo controlo: um interruptor, uma lista para escolher, uma caixa de número com pequenas setas, ou um campo de texto.

Os grupos e as suas páginas, por ordem:

- **Geral**: **Interface**, **Terminal**, **Atalhos de teclado**, **Realce** e **Documentos**.
- **Ligações**: **Servidores**, **SSH**, **Ambientes de trabalho remotos**, **Transferência de ficheiros** e **Reencaminhamento de portas**.
- **Ferramentas**: **Ferramentas de rede**, **Servidores locais** e **Scripts**.
- **Dados**: **Histórico** e **Registos de sessões**.
- **Segurança**: **Cofre**, **Gestores de palavras-passe**, **Acesso de IA** e **Assistente IA**.
- **Aplicação**: **Atualizações** e **Acerca**.

Os nomes dos grupos são só títulos: a tecla **Tab** passa de página em página e salta-os. Cada página tem a sua página nesta ajuda. Os excertos e as chaves SSH não têm uma página de definições própria: os excertos seguem as definições do **Terminal**, e as chaves são guardadas no cofre (consulte [Chaves e credenciais](#keys)).

Algumas linhas só aparecem quando fazem sentido: **Ao fechar a janela** só existe com área de notificação, e **Quando o espaço estiver cheio** só aparece enquanto **Espaço para todos os registos (MB)** não for 0.

#### Como as alterações se aplicam

Não há botão Guardar. Uma alteração é guardada assim que a faz.

- Os interruptores e as listas têm efeito imediato.
- Numa caixa de número, prima as setas (ou as teclas **Cima** e **Baixo**) para subir ou descer um passo, ou escreva um número e prima **Enter**. Os números grandes mudam em passos maiores. Um número fora dos limites permitidos não é aceite.
- Um campo de texto é guardado quando prime **Enter** ou passa para outro controlo. Quando um campo contém uma lista, separe os elementos com vírgulas.
- As alterações do terminal e das cores chegam logo aos terminais já abertos. As definições de SSH são usadas a partir da ligação seguinte.

Se um valor não puder ser usado, uma mensagem curta diz porquê e o valor antigo mantém-se.

#### Definições geridas pela sua organização

A sua organização pode fixar definições para todos através de políticas. Uma linha fixada mostra **Gerido pela sua organização** com um cadeado em vez da explicação, e o controlo fica esbatido e não pode ser alterado. Uma cor de destaque fixada é a única mostrada. Em **Acerca**, depois **Políticas**, vê todos os valores definidos por políticas e de onde vêm. Consulte [Políticas](#policies).

As definições do **Acesso de IA** funcionam de outra forma: uma política só as pode tornar mais restritas, por isso continua a poder alterá-las dentro dos limites que ela deixa.

#### Definições e servidores

Muitas definições de SSH e do terminal são o ponto de partida para todos os servidores. Um servidor pode escolher de outra forma no seu próprio editor (consulte [Adicionar e editar um servidor](#hosts-add)), por exemplo para permitir algoritmos antigos a um equipamento antigo. Quando a sua organização gere uma definição, o valor dela aplica-se a todos os servidores.

@index: definições; preferências; opções; Ctrl+,; gerido pela sua organização; definição bloqueada por política; guardar definições

## Interface {#settings-interface}

O aspeto da janela.

- **Idioma**: o idioma da janela. **Automático** (o predefinido) segue o sistema; também pode escolher **Inglês (Reino Unido)**, **Português europeu**, **Alemão**, **Francês** ou **Espanhol**. A alteração aparece de imediato.
- **Tema de cores**: as cores da janela. **Automático** (o predefinido) segue o modo claro ou escuro do sistema; também pode escolher **Escuro**, **Claro** ou **Alto contraste**.
- **Cor de destaque**: a cor dos botões, das seleções e de outros destaques. Escolha uma das cores ou escreva uma no formato **#RRGGBB**. A primeira, **A do tema**, é a predefinida, tal como um campo vazio. Uma cor difícil de ler é clareada ou escurecida. Não pode ser alterada quando a sua organização escolheu uma.
- **Reduzir movimento**: desliga as animações da interface. Desligado por predefinição. Se o seu sistema pedir menos movimento, o Shellglow obedece na mesma, e a definição di-lo: no Windows quando **Efeitos de animação** está desligado, no Linux quando o ambiente de trabalho pede movimento reduzido ou tem as animações desligadas (GNOME, KDE Plasma e outros que o digam aos programas). Uma alteração no sistema é notada quando volta ao Shellglow.
- **Reduzir transparência**: substitui superfícies translúcidas por opacas. Desligado por predefinição. No Windows também se aplica enquanto **Efeitos de transparência** estiver desligado. Os ambientes de trabalho Linux não têm uma definição destas que o Shellglow possa seguir.
- **Ao fechar a janela** (com área de notificação): o que faz o botão de fechar. Da primeira vez que a fecha, o Shellglow pergunta e lembra-se da resposta. **Perguntar** pergunta sempre; **Continuar na área de notificação** mantém o Shellglow na área de notificação, para que as ligações, os reencaminhamentos e os servidores continuem ativos; **Sair** fecha o Shellglow. No macOS, a área de notificação é a barra de menus, e a opção chama-se aí **Continuar na barra de menus**.
- **Tamanho do texto**: o tamanho do texto da interface. **Pequeno** (100%), **Médio** (110%, o predefinido), **Grande** (125%) ou **Muito grande** (150%). Se a sua organização definir outro tamanho, este aparece como percentagem.

O tamanho do texto nos terminais define-se antes na página [Terminal](#settings-terminal).

@index: idioma; tema; cor de destaque; modo escuro; alto contraste; animações; área de notificação; tamanho do texto

## Terminal {#settings-terminal}

O aspeto dos terminais e o comportamento de copiar e colar. Consulte também [Terminais](#terminal).

- **Tipo de letra do terminal**: o tipo de letra dos terminais. O **JetBrains Mono** (o predefinido), o **Cascadia Mono**, o **Fira Code**, o **Hack** e o **Source Code Pro** vêm sempre com o Shellglow; a lista também propõe tipos de letra de largura fixa conhecidos instalados neste computador.
- **Tamanho de letra do terminal**: em pontos, de 6 a 72. O predefinido é 13. **Texto maior** e **Texto menor** (**Ctrl+=** e **Ctrl+-**, se não os mudou) também o alteram.
- **Linhas de histórico**: quantas linhas cada terminal guarda depois de saírem pelo topo. O predefinido é 100000.
- **Memória do histórico**: quanta memória o histórico de todos os terminais juntos pode ocupar, em MB, de 128 a 65536. O predefinido é 1024. Perto desse limite, o Shellglow guarda as linhas mais antigas numa forma compacta; pode continuar a percorrê-las, procurar nelas e copiá-las. Só quando isso não chega é que as linhas mais antigas são eliminadas, e o terminal indica-o quando chega à linha mais antiga.
- **Forma do cursor**: **Bloco** (o predefinido), **Barra** ou **Sublinhado**.
- **Cursor intermitente**: faz o cursor piscar. Desligado por predefinição.
- **Esquema de cores do terminal**: **Automático** (o predefinido) acompanha o tema da interface; a lista tem também esquemas incluídos, como Yard Night, Yard Day, Nord, Dracula e Solarized.
- **Copiar ao selecionar**: copia o texto assim que o seleciona. Desligado por predefinição.
- **Colar com o botão direito**: um clique com o botão direito cola em vez de abrir o menu. Desligado por predefinição.
- **Avisar antes de colar várias linhas**: pergunta antes de colar texto com mais de uma linha. Ligado por predefinição.
- **Avisar sobre colagens perigosas**: pergunta antes de colar texto que parece um comando destrutivo ou esconde carateres de controlo. Ligado por predefinição.
- **Pausa entre linhas coladas (ms)**: uma pausa depois de cada linha colada, para equipamentos série lentos. O predefinido é 0.
- **Colagem delimitada**: marca o texto colado para que os programas que a entendem não o executem como se fosse escrito. Ligado por predefinição.
- **Delimitadores de palavras**: os carateres que terminam uma palavra ao selecionar com duplo clique. Por predefinição: espaço, tabulação, parênteses, aspas, vírgula, ponto e vírgula e a barra vertical.
- **Mostrar texto a negrito em cores vivas**: desligado por predefinição.
- **Acesso à área de transferência por programas remotos**: se os programas num terminal podem pôr texto na sua área de transferência. **Desligado** ou **Só copiar** (o predefinido). Nunca a podem ler: **Copiar e colar** funciona como **Só copiar**. Os ambientes de trabalho remotos têm a sua própria definição de área de transferência.
- **Ligações clicáveis**: torna clicáveis as ligações na saída. Ligado por predefinição.
- **Marcar separadores com saída nova**: põe uma marca nos separadores em segundo plano com saída nova. Ligado por predefinição.
- **Confirmar antes de fechar uma sessão em curso**: pergunta antes de fechar um separador ou painel com um terminal ainda ligado. Ligado por predefinição.

@index: tipo de letra; tamanho de letra; histórico do ecrã; cursor; esquema de cores; copiar e colar; colagem perigosa; área de transferência

## Atalhos de teclado {#settings-keyboard-shortcuts}

Todas as ações que uma tecla pode iniciar, agrupadas por área (**Aplicação**, **Servidores**, **Separadores**, **Painéis**, **Terminal**, **Ficheiros**, **Assistente IA**, **Ambientes de trabalho remotos**, **Documentos** e **Janela de ajuda**), com as teclas que têm agora. A lista das teclas está em [Atalhos de teclado](#shortcuts).

- **Procurar uma ação ou teclas**: escreva parte do nome de uma ação, do que faz, ou das suas teclas, como **Ctrl+Shift**.
- **Alterar**: uma pequena janela pede as novas teclas. Prima-as: aparecem à medida que as prime, e a linha por baixo diz o que significam. **Guardar** passa a usá-las. Se outra ação as tiver, é indicada pelo nome e o botão diz **Substituir**, que deixa essa ação sem teclas; **Cancelar** deixa tudo como estava. **Esc** também cancela, e **Tentar de novo** espera por outras teclas. Nada muda até guardar, e o teclado volta depois à linha da ação.
- **Remover**: a ação fica sem teclas; pode continuar a usá-la a partir da [paleta de comandos](#start-palette) ou do seu botão.
- **Repor**: devolve à ação as teclas predefinidas. Se outra ação as tiver entretanto, o Shellglow pergunta antes de a deixar sem teclas.
- **Repor tudo**: depois de confirmar, todas as ações voltam às teclas predefinidas.

Uma linha que alterou diz **Alterado** e quais são as suas teclas predefinidas. Só as suas alterações são guardadas, nas suas próprias definições, por isso as novas predefinições de uma versão futura chegam às ações que deixou como estavam. As alterações que o Shellglow não consegue usar (uma ação que já não existe, teclas que não consegue ler) são ignoradas e anotadas no registo.

Algumas teclas não podem ser usadas. Uma tecla que escreve, como uma letra ou **Espaço**, precisa de **Ctrl** ou **Alt** com ela. As teclas que o sistema ou o ambiente de trabalho recebem primeiro são recusadas, com o motivo: tudo o que tenha a tecla **Windows** ou **Super**, **Ctrl+Alt+Delete**, **Print Screen**, **Alt+Tab**, **Alt+F4**, **Alt+Espaço** e **Alt+Esc**; no Windows também **Ctrl+Esc**; no Linux também **Ctrl+Alt+F1** a **F12**, **Ctrl+Alt+Retrocesso**, **Ctrl+Alt+L**, **Ctrl+Alt+T**, **Ctrl+Alt** com uma seta, **Alt+F1**, **Alt+F2**, **Alt+F7**, **Alt+F8** e **Alt+F10**. Numa lista guardada que dê a uma ação uma tecla que escreve sozinha, essa linha é ignorada e anotada no registo. Num Mac aplica-se a lista do Linux, com ⌘ em vez de Ctrl, e as teclas com Control (⌃) ainda não podem ser usadas.

Nos teclados em que **AltGr** funciona como **Ctrl+Alt**, uma tecla com **Ctrl+Alt** que o AltGr transforma noutro carácter (como **@**, **€** ou **{**) é vista como esse carácter, por isso um atalho não a pode usar pela sua letra.

Os programas num terminal usam muitas teclas (o **Ctrl+A**, **Ctrl+R** ou **Alt+B** de uma shell, o **F2** a **F12** de um editor, as setas). Quando dá uma delas a uma ação, a janela avisa que o terminal deixa de a receber. Teclas como estas continuam a ser do terminal enquanto ele tem o teclado, a não ser que as tenha dado a uma ação: **Ctrl+K** abre a paleta de comandos em qualquer outro sítio, mas num terminal chega à shell até a gravar para a paleta.

As teclas do **Assistente IA** (aceitar uma sugestão ou uma palavra, fechar uma observação) só atuam enquanto há uma sugestão ou observação. Quando a sua organização define teclas, as linhas dizem **Gerido pela sua organização** e não podem ser alteradas; quando gere a lista inteira, a página di-lo.

@index: atalhos de teclado; alterar atalho; mudar teclas; repor atalhos; remover atalho; teclas reservadas; conflito de teclas

## Realce {#settings-highlighting}

As palavras que os terminais colorem. Só muda o que vê: o que copia, procura ou grava fica exatamente como o programa o escreveu, e os programas de ecrã inteiro mantêm as suas cores. Consulte também [Terminais](#terminal).

- **Realçar palavras-chave**: liga ou desliga o realce. Ligado por predefinição. Desligado, um servidor ou uma sessão com um perfil próprio continua a usá-lo: escolha aí **Nenhum** para não colorir nada.
- **Perfil para os terminais**: o conjunto de regras que os terminais usam. Por predefinição, **Padrão**.

Um perfil é uma lista de regras. O Shellglow traz perfis para shells, registos, SQL e muitos sistemas e ferramentas, como Cisco IOS, MikroTik RouterOS, Proxmox, Docker, Kubernetes e Terraform.

#### Que perfil usa um terminal

1. O escolhido para essa sessão: clique com o botão direito no terminal (Ctrl+botão direito enquanto **Colar com o botão direito** estiver ligado) e escolha **Realce…**. Dura até a sessão fechar.
2. O escolhido para o servidor, no editor do servidor, em **Terminal**.
3. O de **Perfil para os terminais**, enquanto **Realçar palavras-chave** estiver ligado.

Se a sua organização definir o perfil, todos os terminais usam esse.

#### Adaptar um perfil

- **Perfil a ver ou alterar** mostra as regras de um perfil. As alterações são guardadas à medida que as faz, e os terminais abertos acompanham-nas.
- **Novo** começa um perfil vazio; **Duplicar** parte do que está a ser mostrado.
- Também pode alterar os perfis que vêm com o Shellglow. **Repor predefinições** traz de volta as regras originais.
- **Eliminar** remove um perfil criado por si. Os terminais que o usavam passam à escolha seguinte da lista acima.

#### Regras

Quando duas regras correspondem ao mesmo texto, a de cima é que o colore: use as setas para mover uma regra. O interruptor desliga uma regra sem a perder. Clique no lápis para a alterar:

- **Procurar**: o que encontrar. Uma **Expressão regular** descreve-o; **Texto exato** encontra os carateres tal como os escreve. Se a expressão não puder ser usada, o motivo aparece por baixo, e as outras regras continuam a funcionar.
- **Grupo a colorir**: colore só essa parte de uma expressão regular. Em **user=(\w+)**, o grupo 1 é só o nome. Vazio, colore tudo.
- **Só palavras inteiras** e **Distinguir maiúsculas** restringem o que é encontrado.
- **Cor do texto** e **Fundo**: uma das dezasseis cores do esquema de cores do terminal, um número até 255, ou uma cor exata como #ff8800.
- **Manter as cores dos programas**: o texto que um programa já coloriu fica como está.

A **Pré-visualização** mostra as regras a funcionar, desenhadas como num terminal. Cole o seu próprio texto na caixa por cima para as experimentar.

#### Partilhar perfis

**Exportar** guarda num ficheiro o perfil mostrado. **Importar** lê um ficheiro e mostra o que contém antes de mudar seja o que for: onde já tiver um perfil com esse nome, escolha **Substituir**, **Manter ambos** ou **Ignorar**. Estes ficheiros só contêm regras, nunca algo que seja executado.

@index: realce; realçar palavras-chave; perfis; regras; expressão regular; cores no terminal; importar perfis; exportar perfis

## Documentos {#settings-documents}

Ficheiros abertos num separador: onde abrem, quebra de linhas, números de linha e indentação. Consulte [Editar ficheiros](#files-edit).

- **Abrir ficheiros no Shellglow**: um ficheiro em que faz duplo clique na página **Ficheiros** abre num separador do Shellglow. Ligado por predefinição. Desligado, abre no programa que o seu sistema tem para ele. **Editar** e **Abrir noutro programa** continuam no menu do ficheiro em qualquer dos casos.
- **Quebrar linhas compridas**: quebra as linhas mais largas do que o painel quando um documento abre. Desligado por predefinição. Cada documento pode ser alterado na sua barra de ferramentas, ou com **Alt+Z**.
- **Mostrar números de linha**: numera as linhas de um documento. Ligado por predefinição. Os documentos abertos acompanham logo.
- **Largura da tabulação**: quantas colunas ocupa uma tabulação num documento, de 1 a 16. 4 por predefinição.
- **Indentar com espaços**: a tecla **Tab** acrescenta espaços num documento novo. Ligado por predefinição. Desligado, acrescenta uma tabulação. Um ficheiro que já tem a sua própria indentação mantém-na.

Tirando os números de linha, uma alteração é usada pelos documentos que abrir a partir daí.

As teclas que os documentos usam estão em [Atalhos de teclado](#settings-keyboard-shortcuts), em **Documentos**.

@index: documentos; editor de texto; quebra de linhas; números de linha; largura da tabulação; indentação; espaços ou tabulações; abrir ficheiros no Shellglow

## Servidores {#settings-hosts}

- **Mostrar que servidores estão inacessíveis**: de tempos a tempos, o Shellglow abre uma ligação à porta de cada servidor guardado para ver se responde, sem iniciar sessão, e põe a cinzento os servidores que continuam sem responder. Ligado por predefinição. Consulte [Servidores inacessíveis](#hosts-offline).
- **Importar servidores**: escolha **Importar** para trazer servidores de outro programa ou de um ficheiro. Consulte [Importar e exportar](#hosts-import).
- **Exportar servidores**: escolha **Exportar** para guardar os seus servidores e grupos num ficheiro, sem o sítio onde as palavras-passe estão guardadas.

@index: servidores inacessíveis; acessibilidade de rede; verificação de servidores; importar servidores; exportar servidores

## SSH {#settings-ssh}

Como são feitas as ligações SSH. A maioria é o ponto de partida para todos os servidores, e um servidor pode escolher de outra forma no seu editor. São usadas a partir da ligação seguinte.

- **Intervalo de manutenção da ligação (segundos)**: de quanto em quanto tempo uma pequena mensagem verifica se o servidor continua lá. O predefinido é 60; 0 desliga.
- **Voltar a ligar automaticamente**: volta a ligar quando uma ligação cai. Ligado por predefinição.
- **Espera máxima entre novas ligações (segundos)**: as esperas aumentam após cada tentativa falhada, até este valor. O predefinido é 60.
- **Troca de chaves pós-quântica**: prefere uma troca de chaves que resiste a futuros computadores quânticos. Ligado por predefinição.
- **Permitir algoritmos antigos**: propõe algoritmos antigos e mais fracos. Desligado por predefinição. Para um único equipamento antigo, ligue antes **Permitir algoritmos antigos** no editor desse servidor.
- **Chaves de servidor desconhecidas**: o que fazer com um servidor nunca visto. **Perguntar sempre** (o predefinido), **Confiar em servidores novos** ou **Só servidores conhecidos**. Uma chave que mudou nunca é aceite sem perguntar (consulte [A chave do servidor mudou](#trouble-host-key)).
- **Agente SSH**: **Agente do sistema** (o predefinido) usa o agente SSH do seu sistema para as chaves; **Desligado** não o usa.
- **Reencaminhar o agente SSH**: permite que o servidor remoto use as chaves do seu agente local. Desligado por predefinição.
- **Reencaminhamento X11**: mostra programas gráficos remotos num servidor X instalado neste computador. Desligado por predefinição.
- **Reencaminhamento X11 não fidedigno**: o servidor X limita os programas reencaminhados, que assim não conseguem ler outras janelas, as teclas premidas nem a área de transferência dos seus outros programas (fidedignos) neste computador, embora os programas reencaminhados não fidedignos continuem a ver-se uns aos outros; alguns programas deixam de funcionar. Precisa do programa xauth e de um servidor X com a extensão SECURITY (no Windows, o xauth é procurado nas pastas predefinidas do VcXsrv e do Xming em Program Files e no PATH; para outra instalação, adicione ao PATH a pasta com o xauth). Se não for possível configurá-lo neste computador, nada é reencaminhado e uma mensagem diz porquê. A recusa por parte de um servidor também é comunicada. Não tem efeito se o **Reencaminhamento X11** não estiver também ligado (num servidor, **Reencaminhar X11**). Desligado por predefinição; um servidor pode ligá-lo para si com **Reencaminhamento X11 não fidedigno** no seu editor.
- **Compressão**: comprime o tráfego, o que ajuda em ligações lentas. Desligado por predefinição.
- **Monitorização remota**: mostra o uso de processador, memória, disco e rede do servidor ligado. Ligado por predefinição.
- **Intervalo de monitorização (segundos)**: deixado como está, os valores atualizam-se pouco mais de uma vez por segundo; quando define um número, atualizam-se a cada tantos segundos.

@index: SSH; manutenção da ligação; voltar a ligar; pós-quântica; algoritmos antigos; chaves de servidor; agente SSH; X11; compressão

## Ambientes de trabalho remotos {#settings-remote-desktops}

Como os servidores RDP e VNC são abertos e mostrados. A maioria é o ponto de partida para todos os servidores, e um servidor pode escolher de outra forma no seu editor. São usadas a partir da ligação seguinte. Consulte também [Ambientes de trabalho remotos](#hosts-desktops).

- **Abrir RDP e VNC em**: **Num separador do Shellglow** (a predefinição) usa o cliente do próprio Shellglow; **O programa do sistema** inicia a Ligação ao Ambiente de Trabalho Remoto, o FreeRDP ou um visualizador VNC instalado neste computador.
- **Exigir encriptação**: recusa um ambiente de trabalho remoto que não esteja encriptado nem seja alcançado por SSH. O RDP é sempre encriptado, por isso trata-se do VNC. Desligado por predefinição: um ecrã VNC sem encriptação só é mostrado depois de confirmar um aviso, mas nessa altura o Shellglow já iniciou sessão, por isso, quando o servidor pede uma palavra-passe, alguém na rede poderia descobri-la.
- **Exigir início de sessão antes da sessão (NLA)**: recusa servidores RDP que só iniciam sessão no seu próprio ecrã, depois de a sessão ter começado. Desligado por predefinição.
- **Só certificados em que este computador confia**: recusa um servidor RDP cujo certificado o sistema não considera fiável, em vez de perguntar se o aceita. Desligado por predefinição. Um certificado alterado nunca é aceite sem perguntar.
- **Área de transferência com ambientes de trabalho remotos**: em que sentido o texto copiado pode seguir. **Desligado** (a predefinição), **Para o computador remoto**, **Do computador remoto** ou **Nos dois sentidos**. Só é partilhado texto, nunca ficheiros nem imagens.
- **Mostrar o ecrã remoto**: o que acontece quando o ecrã remoto não tem o tamanho do seu painel. **Ajustar ao painel** (a predefinição), **Tamanho real** ou **Esticar para preencher**.
- **Tamanho do ecrã remoto**: `window` (a predefinição) dá ao ecrã remoto o tamanho do seu painel e acompanha-o; ou um tamanho fixo, como `1920x1080`.
- **Voltar a ligar os ambientes de trabalho remotos automaticamente**: volta a ligar quando a ligação cai, esperando mais após cada tentativa. Ligado por predefinição.
- **Tempo limite de ligação a ambientes de trabalho remotos**: quantos segundos pode demorar cada passo da ligação. O predefinido é 20.
- **Perguntar antes de fechar um ambiente de trabalho ligado**: pergunta antes de fechar um separador ou painel com um ambiente de trabalho remoto ligado. Ligado por predefinição.
- **Manter a tecla Windows neste computador**: a tecla Windows (ou Super) atua neste computador em vez de ser enviada para o ambiente de trabalho remoto. Desligado por predefinição. No macOS, ⌘ é enviado como tecla Windows e Control como Ctrl.
- **Cores do RDP**: **32 bits** (a predefinição), **24 bits** ou **16 bits**. Menos cores exigem menos da rede.
- **Qualidade do RDP**: **Melhor**, **Equilibrada** (a predefinição) ou **Largura de banda reduzida**, que pede ao servidor para deixar de fora o fundo, as animações e a suavização de letras.
- **Cores do VNC**: **Milhões de cores** (a predefinição), **Milhares de cores** ou **256 cores**.
- **Codificação do VNC**: a codificação de imagem pedida em primeiro lugar. **Automática** (a predefinição) prefere a melhor compressão; **Raw** é a que dá menos trabalho numa rede local rápida.

@index: ambientes de trabalho remotos; RDP; VNC; NLA; certificado; área de transferência; tamanho do ecrã remoto; escala; tecla Windows

## Transferência de ficheiros {#settings-file-transfer}

O comportamento do explorador de ficheiros e das transferências. Consulte também [Ficheiros](#files).

- **Transferências em simultâneo**: quantos ficheiros são enviados ao mesmo tempo, de 1 a 32. O predefinido é 4.
- **Manter as datas dos ficheiros**: mantém as datas de modificação dos ficheiros transferidos. Ligado por predefinição.
- **Confirmar antes de substituir**: pergunta antes de substituir um ficheiro que já existe. Ligado por predefinição.
- **Mostrar ficheiros ocultos**: mostra os ficheiros ocultos no explorador de ficheiros. Desligado por predefinição.
- **Acompanhar a pasta do terminal**: leva o explorador de ficheiros para a pasta em que o terminal está. Ligado por predefinição.
- **Manter as transferências entre reinícios**: guarda as transferências por terminar para que possam continuar da próxima vez que o Shellglow arrancar. Ligado por predefinição. As palavras-passe nunca são guardadas.
- **Dias a guardar o histórico de transferências**: quanto tempo as transferências concluídas ficam no [histórico de transferências](#files-transfers), de 0 a 3650. O predefinido é 30; 0 não guarda nenhuma.
- **Transferências em simultâneo por servidor**: quantos ficheiros são enviados ao mesmo tempo com um mesmo servidor. 0, o predefinido, significa que só **Transferências em simultâneo** as limita.
- **Limite de velocidade de todas as transferências**, **dos envios**, **das transferências para este computador** e **por servidor**, em KiB por segundo: o máximo que essas transferências podem usar em conjunto. 0, o predefinido, significa sem limite.
- **Verificar os ficheiros copiados**: como cada ficheiro copiado é verificado. **Só quando pedido** não verifica nada por si. **Quando o servidor o permite** volta a ler cada cópia e compara-a quando o sítio o permite. **Sempre** faz isso com todos os ficheiros, e um ficheiro que não possa ser verificado conta como falhado.
- **Novas tentativas automáticas**: quantas vezes uma transferência que falhou por causa da ligação é tentada de novo sozinha, esperando mais de cada vez, de 0 a 20. O predefinido é 3.

As alterações aplicam-se logo ao que está à espera e em curso: os limites a partir do próximo bloco, a verificação a partir do próximo ficheiro e as novas tentativas a partir da próxima falha. Uma transferência que já está a copiar um ficheiro termina-o como o começou. Um valor definido pela sua organização aparece bloqueado.

@index: transferência de ficheiros; transferências em simultâneo; substituir; ficheiros ocultos; SFTP; manter transferências; histórico de transferências; limite de velocidade; largura de banda; verificação; novas tentativas

## Reencaminhamento de portas {#settings-port-forwarding}

Consulte também [Reencaminhamento de portas](#forwards).

- **Permitir reencaminhamentos acessíveis pela rede**: permite que uma porta reencaminhada escute num endereço a que outros computadores chegam. Desligado por predefinição, por isso os reencaminhamentos só escutam no endereço próprio deste computador.
- **Iniciar automaticamente os reencaminhamentos guardados**: inicia os reencaminhamentos guardados que estão marcados para arrancar com o Shellglow. Ligado por predefinição.

@index: reencaminhamento de portas; túneis; endereço de escuta; iniciar reencaminhamentos automaticamente

## Ferramentas de rede {#settings-network-tools}

Que ferramentas de rede podem ser usadas. Consulte também [Ferramentas de rede](#tools).

- **Permitir o analisador de portas**: permite procurar portas abertas num servidor. Ligado por predefinição.
- **Permitir o analisador de rede**: permite procurar servidores numa rede. Ligado por predefinição.
- **Permitir Wake-on-LAN**: permite enviar pacotes Wake-on-LAN. Ligado por predefinição.

@index: ferramentas de rede; analisador de portas; analisador de rede; Wake-on-LAN

## Servidores locais {#settings-local-servers}

Pequenos servidores que tornam este computador num servidor. Nada corre até o iniciar na página **Servidores locais**. Consulte também [Servidores locais](#servers).

- **Ativar servidores locais**: permite os servidores locais de todo. Desligado por predefinição.
- **Permitir que outros computadores se liguem**: quando desligado (o predefinido), só programas deste computador chegam aos seus servidores. Ao desligá-lo, os servidores que estavam à escuta para outros computadores param.

Depois há um interruptor por servidor, todos desligados por predefinição. Um servidor só pode ser iniciado enquanto **Ativar servidores locais** e o seu próprio interruptor estiverem ligados; ligar um na página **Servidores locais** liga os dois.

- **Ativar o servidor HTTP**: partilha uma pasta como página web.
- **Ativar o servidor TFTP**: envia ficheiros para equipamentos de rede.
- **Ativar o servidor FTP**: partilha uma pasta por FTP.
- **Ativar o servidor SSH**: partilha uma pasta por SFTP.
- **Ativar o servidor Telnet**: abre um terminal neste computador, sem cifra.
- **Ativar o agendador**: executa comandos a horas marcadas.
- **Ativar o servidor DHCP**: atribui endereços aos equipamentos da sua rede.
- **Ativar o servidor DNS**: responde a nomes a partir de uma lista.
- **Ativar o servidor de teste de velocidade**: outro Shellglow pode medir a rede com ele.
- **Ativar o servidor NTP**: indica aos equipamentos a hora deste computador.
- **Ativar o servidor syslog**: os equipamentos enviam-lhe as suas linhas de registo, que são guardadas num ficheiro.

@index: servidores locais; servidor HTTP; servidor FTP; TFTP; DHCP; DNS; NTP; syslog

## Scripts {#settings-scripting}

Como os scripts Lua são executados e o que se guarda das suas execuções. Os quatro limites começam no máximo que o Shellglow permite: pode baixá-los, não aumentá-los. Consulte também [Scripts](#scripts).

- **Permitir aprovações permanentes**: permite aprovar de vez uma versão exata de um script, com **Permitir sempre esta versão**. Desligado, todas as execuções que precisam de uma permissão perguntam. Ligado por predefinição.
- **Executar scripts num processo separado**: onde o Shellglow tem o seu processo de scripts (instalado ao lado dele), cada script já é executado num processo próprio, isolado pelo sistema, que o Shellglow pode terminar a qualquer momento; onde o sistema não o consegue isolar, os scripts não são executados. Ligado, os scripts não são executados onde não houver esse processo; desligado, os seus próprios scripts e os que vêm com o Shellglow são então executados dentro do Shellglow. Os scripts que importou só são executados nesse processo. Desligado por predefinição.
- **Duração máxima de um script**: quanto tempo um script pode estar em execução, em segundos, antes de ser parado. 600 por predefinição, ou seja, dez minutos.
- **Memória máxima por script**: quanta memória um script pode usar, em megabytes. 64 por predefinição.
- **Máximo de servidores por script**: a quantos servidores pode chegar uma execução. 100 por predefinição.
- **Saída máxima de um script**: quanto um script pode escrever na sua saída, em quilobytes, antes de ser parado. 1024 por predefinição.
- **Guardar o histórico de scripts**: durante quantos dias a lista de execuções terminadas fica guardada neste computador. Indica quando cada script foi executado e como terminou, nunca a saída. 30 por predefinição; 0 não guarda nenhuma.

@index: definições dos scripts; aprovações permanentes; processo separado; limites dos scripts; duração máxima de um script; memória dos scripts; histórico de scripts

## Histórico {#settings-history}

- **Guardar o histórico de ligações e comandos**: guarda um histórico local das suas ligações e dos comandos que escreve, que o Shellglow usa para os voltar a sugerir. Ligado por predefinição. O histórico nunca sai deste computador.
- **Limpar histórico**: escolha **Limpar** para esquecer as sessões que abriu e os comandos que escreveu.

@index: histórico; histórico de comandos; histórico de ligações

## Registos de sessões {#settings-logs}

O que o Shellglow regista das suas sessões e durante quanto tempo o guarda. Consulte também [Registos](#logs).

- **Registar a saída do terminal**: guarda a saída de cada terminal num ficheiro. Desligado por predefinição; pode na mesma gravar um terminal de cada vez.
- **Pasta dos registos do terminal**: para onde vão esses ficheiros. Vazia (a predefinição) usa a pasta de registos dentro da pasta de dados do Shellglow.
- **Hora nos registos do terminal**: acrescenta a hora a cada linha registada. Ligado por predefinição.
- **Guardar registos de sessões**: guarda uma lista local das sessões que abriu. Ligado por predefinição.
- **Apagar registos ao fim de (dias)**: os registos mais antigos do que isto são removidos. O predefinido é 90; 0 guarda-os para sempre.
- **Guardar registos pelo menos (dias)**: os registos mais recentes do que isto não podem ser apagados de forma nenhuma. O predefinido é 0, que permite apagá-los a qualquer momento. Não pode ser maior do que **Apagar registos ao fim de (dias)**.
- **Espaço para todos os registos (MB)**: quanto podem ocupar todos os registos juntos. O predefinido é 2048; 0 significa sem limite.
- **Quando o espaço estiver cheio**: **Apagar os registos mais antigos** (o predefinido) ou **Parar de gravar**. Os registos mais recentes do que os dias a guardar, e os marcados, nunca são apagados para abrir espaço.

@index: registar a saída do terminal; pasta dos registos; hora nos registos; guardar registos; apagar registos; espaço dos registos

## Cofre {#settings-vault}

O cofre guarda as suas palavras-passe e chaves neste computador, cifradas. Consulte também [O cofre](#vault).

A página começa com as linhas do próprio cofre, que dependem do estado dele:

- **Palavra-passe mestra**, com **Alterar**: a palavra-passe que abre o cofre.
- **Código de recuperação**, com **Novo código**: cria um novo código de recuperação; o antigo deixa de funcionar. Só aparece quando a sua organização permite códigos de recuperação.
- **PIN**, com **Ligar**, ou **Alterar** e **Desligar o PIN**: um PIN curto, de pelo menos 4 caracteres, que desbloqueia o Shellglow em vez da palavra-passe mestra. O PIN em si nunca é guardado. Consulte [PIN](#vault-pin).
- **Ainda não há cofre**, com **Configurar**: aparece quando não há cofre; escolhe uma palavra-passe mestra.
- Quando o cofre não pode ser usado aqui (pertence a outra conta, o ficheiro não pode ser lido, ou não está associado à sua conta), uma linha di-lo, com **Escolher** para criar um novo ou recuperá-lo com o código de recuperação. Consulte [Recuperação](#vault-recovery).

Enquanto o Shellglow está bloqueado, estas linhas não aparecem. Seguem-se as definições:

- **Bloquear o cofre ao fim de (minutos)**: bloqueia após este tempo sem uso. O predefinido é 15. 0, ou escrever **Nunca**, significa que nunca bloqueia sozinho.
- **Pedir de novo a palavra-passe mestra após (horas)**: passado este tempo desde que escreveu a palavra-passe mestra, só ela desbloqueia. O predefinido é 12. **Nunca expirar** mantém o PIN a funcionar e esbate as horas.
- **Pedir a palavra-passe mestra da primeira vez que o Shellglow abre**: ligado de início. Desligado, o PIN também abre o Shellglow no arranque.
- **Manter palavras-passe dos gestores de palavras-passe**: segundos que uma palavra-passe lida de um gestor de palavras-passe fica em memória, para não voltar a ser pedida. O predefinido é 0, que pede sempre. É apagada quando o Shellglow bloqueia ou fecha.
- **Guardar palavras-passe**: se as palavras-passe escritas ao ligar são guardadas no cofre. **Perguntar sempre** (o predefinido), **Sempre** ou **Nunca**.

@index: cofre; palavra-passe mestra; código de recuperação; PIN; bloqueio automático; guardar palavras-passe

## Gestores de palavras-passe {#settings-password-managers}

O Shellglow pode iniciar sessão nos seus servidores com inícios de sessão guardados nos seus gestores de palavras-passe: os que correspondem são propostos quando se liga, e um servidor pode ficar associado a um deles. As palavras-passe só são lidas quando são precisas e nunca são mostradas. Consulte [Gestores de palavras-passe](#managers).

A página tem uma linha por gestor de palavras-passe, cada uma com um interruptor: **1Password**, **Proton Pass**, **Passbolt** e **Bitwarden**. Por baixo do nome, a linha diz em que estado está, por exemplo:

- **Precisa do seu programa de linha de comandos**: o 1Password precisa do **op**, o Proton Pass do **pass-cli** e o Bitwarden do **bw**. O Passbolt não precisa de programa.
- **Não instalado**: o programa não foi encontrado neste computador.
- **Instalado, mas sem sessão iniciada**: inicie sessão como a linha explica e volte aqui.
- **Ainda não está ligado**: no Passbolt e no Bitwarden, prima **Ligar** e indique a sua conta.
- **Pronto**: os seus inícios de sessão são propostos quando se liga a um servidor a que se destinam. O Proton Pass não consegue listar os seus inícios de sessão, por isso dê antes a um servidor a respetiva referência.
- **A verificar…**: só aparece da primeira vez que um gestor é consultado. Sempre que a página abre, o Shellglow volta a perguntar em segundo plano enquanto a linha continua a mostrar o último estado que conhecia; ligar ou desligar um gestor só volta a consultar esse.

O Passbolt e o Bitwarden têm um botão **Ligar** (**Mudar de conta** quando já estão prontos), mostrado quando o seu estado é conhecido. Desligar um gestor também esquece o que estava guardado para iniciar sessão nele. Se a sua organização gerir quais estão ligados, os interruptores não podem ser alterados, mas continua a poder ligar uma conta.

Consulte também [Passbolt](#managers-passbolt), [Bitwarden](#managers-bitwarden), [1Password](#managers-1password) e [Proton Pass](#managers-protonpass).

@index: gestores de palavras-passe; 1Password; Proton Pass; Passbolt; Bitwarden; inícios de sessão

## Acesso de IA {#settings-ai-access}

O que os programas de IA podem fazer com o Shellglow. Consulte também [Acesso de IA](#ai). Uma política só pode tornar estas definições mais restritas, por isso algumas escolhas podem estar limitadas.

- **Permitir acesso de IA**: permite que ferramentas de IA usem o Shellglow através de MCP. Desligado por predefinição.
- **Quanto os programas de IA fazem sozinhos**: o perfil, que diz quantas vezes lhe é perguntado dentro das suas regras: **Assistido** (o predefinido), **Semiautónomo** ou **Totalmente autónomo**. Nunca permite mais do que as regras. Consulte [Perfis](#ai-profile).
- **Gestão das sessões de IA** (**Onde devem trabalhar os agentes de IA?**): o que vê quando um programa de IA executa um comando: **Em segundo plano** (sem separador), **Terminal dedicado** (um separador que pode acompanhar; o predefinido) ou **Perguntar-me**. Consulte [Onde trabalham os programas de IA](#ai-where).
- **Mudar para um novo terminal de IA quando abre**: desligado por predefinição, por isso um separador novo de um programa de IA abre ao lado dos seus sem o tirar de onde está.
- **Voltar a usar o mesmo terminal de IA**: um programa de IA mantém um separador por servidor em vez de abrir um novo de cada vez. Ligado por predefinição.
- **Manter as vistas de IA abertas depois**: ligado por predefinição. Quando está desligado, uma vista dos comandos de um programa de IA fecha cinco minutos depois de o último terminar. Um terminal nunca é fechado sozinho.
- **Mostrar quando um programa de IA está a trabalhar**: uma marca no separador enquanto um programa faz lá alguma coisa. Ligado por predefinição. O programa a que um terminal obedece é sempre mostrado.
- **Permitir-me partilhar os meus terminais com programas de IA**: partilha um terminal a partir do menu do separador e confirma de cada vez. Ligado por predefinição. Quando está desligado, os programas de IA só escrevem nos terminais que abriram. Consulte [A quem um terminal obedece](#ai-share).
- **Tempo que um programa de IA pode trabalhar sozinho (minutos)**: contado a partir da primeira alteração sobre a qual não lhe foi perguntado; depois disso fica em pausa até o deixar continuar. O predefinido é 15. Consulte [Limites e pausa](#ai-limits).
- **Alterações que um programa de IA pode fazer nesse tempo**: só contam as alterações sobre as quais não lhe foi perguntado. No limite, o programa fica em pausa. O predefinido é 50.
- **Alterações que um programa de IA pode fazer num minuto**: as que passarem disso são recusadas até o minuto voltar a ter espaço. O predefinido é 20.
- **Alterações falhadas seguidas até um programa de IA ser posto em pausa**: conta uma alteração que não pôde ser feita; um comando que correu e devolveu um erro não conta. O predefinido é 3.
- **Servidores que um programa de IA pode alterar ao mesmo tempo**: enquanto altera algo neste número de servidores, as alterações noutro são recusadas. O predefinido é 1.
- **Elevar um perfil no máximo durante (minutos)**: o tempo mais longo durante o qual um programa de IA pode receber um perfil mais alto num servidor, de 5 a 60. O predefinido é 15.
- **Permissão máxima de IA**: o máximo que alguma vez pode ser dado a uma ferramenta de IA: **Desligado**, **Só ver**, **Perguntar sempre** (o predefinido), **Perguntar uma vez por sessão** ou **Permitir**. Consulte [Aprovações](#ai-approvals).
- **Ferramentas de IA permitidas**: que ferramentas a IA pode usar. Um asterisco (o predefinido) significa todas; vazio significa nenhuma.
- **Programas de IA permitidos**: os programas de IA que podem usar o Shellglow. **Outros programas** são os configurados à mão com o comando. Todos por predefinição; os assistentes na web têm a sua própria definição abaixo.
- **Tipos de ferramentas de IA permitidas**: escolha a lista e marque qualquer um de **Ler** (ferramentas que só veem), **Agir** (executar comandos, escrever em sessões, abrir e fechar sessões, iniciar e parar reencaminhamentos) e **Transferir** (escrever, enviar, buscar ou apagar ficheiros). O botão mostra o que está marcado. Os três por predefinição.
- **Pastas deste computador de onde a IA pode enviar e para onde pode buscar**: os envios têm de vir de uma destas pastas, e o que é buscado vai para uma delas. Vazio (o predefinido) significa nenhuma.
- **Servidores a que a IA pode chegar**: um asterisco (o predefinido) significa todos; vazio significa nenhum.
- **Comandos que a IA nunca pode executar**: um asterisco corresponde a qualquer texto. Vazio por predefinição.
- **Desligar o acesso de IA ao fim de (minutos)**: o acesso de IA fica ligado até o desligar; um número menor desliga-o sozinho ao fim desse tempo. O predefinido, 525600, é um ano.
- **Avisar quando um programa de IA está à espera**: uma notificação do sistema quando um programa de IA pede alguma coisa e o Shellglow não está à frente. Ligado por predefinição.
- **Permitir assistentes na web**: permite que assistentes na web se liguem através de um túnel que abre. Desligado por predefinição.
- **Porta para assistentes na web**: onde o Shellglow escuta neste computador para o seu túnel. O predefinido é 47821.

@index: acesso de IA; MCP; permissão de IA; ferramentas de IA; servidores permitidos; comandos proibidos; assistentes na web; perfil de IA; limites de IA; terminais de IA; partilhar terminais com IA

## Assistente IA {#settings-assist}

O Assistente IA sugere como terminar o que escreve num terminal, em texto mais claro a seguir ao cursor, e acrescenta uma observação curta por baixo da linha quando um comando parece errado ou falhou. Pergunta a uma aplicação de IA que já tem neste computador, com a sua própria conta. Só sugere: nada é executado sem premir Enter. Está desligado até o ligar, com o botão do robô na barra do terminal (entre **Guardar área de trabalho** e **Ficheiros neste servidor**) ou com o seu atalho, **Ctrl+Shift+I** por predefinição.

O botão do robô atua no servidor do terminal em que está. Ao ligá-lo, marca esse servidor em **Servidores com o Assistente IA** (e liga o Assistente IA se estava desligado); ao desligá-lo, desmarca-o, e o Assistente IA continua ligado para os outros servidores que marcou. Premi-lo é a forma de escolher esse servidor, por isso não é preciso marcá-lo aqui primeiro. Antes de o ligar, a aplicação de IA escolhida é verificada. Se não houver nenhuma escolhida, ou se a escolhida não existir, não tiver sessão iniciada ou não tiver um modelo escolhido, uma mensagem diz o que falta, com um botão para esta página; o Assistente IA fica desligado. Os programas da página **Acesso de IA**, como o Claude Desktop, não contam: usam o Shellglow, e o Assistente IA não lhes pode perguntar nada. Quando a sua organização desligou o Assistente IA, ou não permite a aplicação escolhida, premi-lo não altera nada e a sua dica diz porquê.

- **Aplicação de IA**: **Nenhum** (o predefinido), **Claude Code**, **Codex**, **Gemini CLI**, **Ollama neste computador** ou **Modelos do Ollama na nuvem**. A nota por baixo diz se a aplicação foi encontrada e tem sessão iniciada, e o que fazer se não. As aplicações são encontradas como o **Acesso de IA** as encontra: no PATH, onde o npm e as suas próprias instalações põem os programas, ou (Codex) dentro da aplicação Codex da Microsoft Store. Uma aplicação que está lá mas sem sessão iniciada diz **Encontrado, mas sem sessão iniciada**, com o comando a executar num terminal (**codex login** para o Codex, **claude auth login** para o Claude Code). O Shellglow nunca instala uma aplicação nem inicia sessão por si. **Verificar de novo** pergunta outra vez.
- **Modelo**: escolhido da lista da própria aplicação quando ela as sabe listar (Ollama); senão, escrito, ou deixado vazio para a escolha da própria aplicação. **Testar** envia uma linha curta inventada, nunca o texto do seu terminal, para ver se o modelo responde.
- **Esforço de raciocínio**: só aparece quando a aplicação e o modelo o deixam escolher. Mais baixo responde mais depressa.
- **Forçar o modelo a responder depressa**: diz ao modelo para responder sem pensar primeiro. Desligado por predefinição e não recomendado: pode tornar o Assistente IA muito pior, deixando passar erros e comandos arriscados ou sugerindo comandos errados. Uma mensagem avisa antes de ligar. Experimente primeiro um **Esforço de raciocínio** mais baixo.
- **Assistente IA no terminal**: ligado ou desligado para todos os servidores. Desligado por predefinição.
- **Sugestões enquanto escreve** e **Observações por baixo da linha**: cada uma pode ser desligada à parte. Ligadas por predefinição.
- **Linhas de saída enviadas com um pedido**: quanto do que está acima da linha de comandos vai com um pedido. 10 por predefinição; 0 envia só a linha que escreve.
- **Só nos servidores que eu escolher** e **Servidores com o Assistente IA**: o Assistente IA só funciona nos servidores que marcar aqui ou com o botão do robô, incluindo o terminal local. Ligado por predefinição, sem nenhum servidor marcado.
- **Guardar o que foi enviado no registo de IA**: desligado por predefinição, e então o registo guarda só os tamanhos.
- As teclas do Assistente IA estão em [Atalhos de teclado](#settings-keyboard-shortcuts), em **Assistente IA**: **Aceitar uma sugestão** (**Seta para a direita** por predefinição), **Aceitar uma palavra** (**Ctrl+Seta para a direita**), **Fechar uma observação** (**Esc**) e **Ligar ou desligar o Assistente IA** (**Ctrl+Shift+I**, o mesmo que o botão do robô). As três primeiras só atuam enquanto há uma sugestão ou observação; caso contrário as teclas vão para o terminal como sempre.

Uma sugestão é desenhada por cima do terminal e nunca faz parte do seu texto: não é copiada, selecionada, pesquisada nem escrita num registo de sessão. Aceitá-la escreve só o texto, nunca Enter. Uma observação fica numa linha própria por baixo da que escreve, fecha com **Esc** ou um clique, e desaparece quando a linha muda ou um comando é executado; os leitores de ecrã leem ambas como a descrição do terminal. Enquanto as observações estão ligadas, a última linha do terminal fica livre para elas, por isso nada se move quando aparece uma. Depois de fechar uma observação, o **Esc** continua a chegar ao terminal, por isso uma shell ou um editor que o use não perde nada. Enquanto a escrita vai para vários painéis ao mesmo tempo, o Assistente IA fica em silêncio e volta quando isso acaba.

Quando a aplicação de IA não tem nada a sugerir, nada aparece. Uma resposta que explica em vez de completar o comando, ou com mais de 80 caracteres, também é ignorada. Uma sugestão só aparece se couber no resto da linha, até à margem direita do terminal; nunca é cortada, por isso aceitá-la escreve sempre exatamente o que vê. Quando uma observação diz que a linha tem um erro (**//ERROR:**), essa linha não recebe sugestão.

O Assistente IA inicia a aplicação de IA com as ferramentas desligadas: o Codex sem as suas próprias definições do Codex e sem servidores MCP; o Gemini CLI sem extensões, sem servidores MCP e sem ferramentas, definido num ficheiro de definições na pasta do próprio Shellglow que o Gemini põe acima das suas próprias definições (os seus ficheiros de definições nunca são alterados). Essa pasta só contém esse ficheiro: se aparecer lá mais alguma coisa, o Assistente IA não pergunta nada e Definições › Assistente IA di-lo. Se o registo de utilização de IA não puder ser escrito, o Assistente IA não pergunta nada. Se o Windows não conseguir manter uma aplicação de IA junta com os programas que ela inicia, a aplicação não é executada.

Antes de enviar seja o que for, os segredos são retirados, tal como as suas palavras-passe desbloqueadas e os nomes dos seus servidores, endereços e utilizador. Nada é enviado enquanto o terminal não mostra o que escreve (um pedido de palavra-passe), enquanto corre um programa de ecrã inteiro, ou num servidor que não marcou. Cada pedido é uma linha no registo de IA. O botão vermelho de paragem na barra de título também termina o Assistente IA: todos os pedidos em curso ou em espera param de imediato, com a aplicação de IA e o que ela iniciou. Uma política pode desligá-lo, limitar as aplicações e os modelos, ou exigir que os servidores sejam escolhidos; quando o exige, o botão do robô continua a ser a forma de escolher um servidor. Quando o botão do robô está esbatido, a sua dica diz porquê.

@index: Assistente IA; Assistência; sugestões; preenchimento automático; observações; botão do robô; Claude Code; Codex; Gemini CLI; Ollama; texto fantasma

## Atualizações {#settings-updates}

- **Procurar atualizações**: procura uma versão nova na página GitHub do projeto uma vez por dia e propõe-na na barra de título. Ligado por predefinição.

Quando é a sua organização que atualiza a sua cópia, a linha mostra **As atualizações são geridas pela sua organização** e não pode ser alterada. Também pode procurar à mão em [Acerca](#settings-about). Consulte [Atualizações](#updates).

@index: atualizações; procurar atualizações; versão nova

## Acerca {#settings-about}

A última página fala desta cópia do Shellglow:

- o logótipo (ou o da sua organização), o nome e a versão, com a licença: software livre sob a Licença Pública Geral GNU, versão 3. **Com tecnologia Shellglow** aparece sempre.
- **GitHub**, que abre a página do projeto.
- **Políticas**, quando a sua organização definiu alguma: todos os valores definidos por políticas, de onde vêm (**Gerida para este computador**, **Gerida para si**, **Recomendada para este computador** ou **Recomendada para si**) e se estão **Em vigor**, **Sem efeito** porque uma política mais forte decide, ou **Ignorada** com o motivo. **Voltar** regressa a Acerca.
- **Procurar atualizações**, ou **Atualizar para** uma versão nova quando foi encontrada, a não ser que as atualizações sejam geridas pela sua organização.
- O que a sua organização acrescenta, quando o define: uma mensagem de boas-vindas, uma secção **Ajuda** com o nome, telefone, e-mail e **Site de apoio** do apoio técnico, e ligações para a sua própria documentação.

@index: acerca; versão; licença; políticas em vigor; apoio técnico; suporte
