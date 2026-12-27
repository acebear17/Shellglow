# Primeiros passos {#start}

Bem-vindo ao Shellglow. Este capítulo mostra-lhe a janela, explica o que acontece da primeira vez que o abre e ajuda-o a fazer a sua primeira ligação.

Se estiver com pressa:

1. Escreva um endereço como **ssh anna@192.168.1.20** na caixa no topo da página **Servidores**.
2. Prima **Enter**.
3. Responda às perguntas do Shellglow: se confia no servidor e qual é a sua palavra-passe.

Tudo o resto nesta ajuda pode esperar até precisar. Prima **F1** em qualquer página para ir diretamente à parte da ajuda sobre essa página.

@index: primeiros passos; começar; boas-vindas; introdução

## O que é o Shellglow {#start-about}

O Shellglow é um espaço de trabalho para chegar a outros computadores: servidores, equipamentos de rede, máquinas virtuais e o computador à sua frente. Reúne-os todos numa só janela.

Com o Shellglow pode:

- manter uma lista dos seus **Servidores**, organizada em grupos, com os dados de início de sessão;
- abrir terminais em separadores e dividir um separador em vários painéis;
- navegar e copiar ficheiros entre o seu computador e um servidor;
- abrir túneis para chegar a serviços que só se veem do outro lado (**Reencaminhamento**);
- guardar comandos que usa muitas vezes como **Excertos** e gravar macros;
- escrever **Scripts** que trabalham em muitos servidores e relatam o que encontraram;
- criar e gerir chaves SSH, guardar registos, usar ferramentas de rede e pôr a funcionar pequenos servidores neste computador;
- deixar que programas de IA o ajudem, mas só com a sua autorização.

O Shellglow fala SSH e também Telnet, portas série, VNC e vários outros tipos de ligação (consulte [Tipos de ligação](#hosts-protocols)). As palavras-passe ficam num cofre cifrado no seu computador (consulte [O cofre](#vault)) ou são lidas do seu gestor de palavras-passe.

A sua organização pode ter definido algumas coisas por si. Nesses casos, a definição aparece como gerida e não pode ser alterada (consulte [Políticas da empresa](#policies)).

@index: Shellglow; o que faz; funcionalidades; cliente SSH; programa de terminal

## A janela {#start-window}

A janela do Shellglow tem três partes.

#### A barra lateral

Do lado esquerdo está a barra lateral, com uma entrada para cada página: **Servidores**, **Terminais**, **Ficheiros**, **Reencaminhamento**, **Excertos**, **Scripts**, **Chaves**, **Registos**, **Ferramentas** e **Servidores locais**. Em baixo ficam **Acesso de IA** e **Definições**. O número ao lado de **Terminais** indica quantos terminais estão abertos.

Clique no logótipo do Shellglow, no topo, para reduzir a barra aos ícones, e clique de novo para voltar a mostrar os nomes. Numa janela estreita, a barra reduz-se sozinha. Quando está aberta, mostra também as suas **Áreas de trabalho** guardadas (consulte [Áreas de trabalho](#start-workspaces)).

#### A barra de título

No topo estão os seus separadores, com um botão **+** (**Novo separador**) a seguir ao último. À direita ficam a caixa **Ir para ou executar…**, o botão de ajuda e os botões da janela **Minimizar**, **Maximizar** e **Fechar janela**. Arraste uma parte vazia da barra de título para mover a janela e faça duplo clique para a janela ocupar o ecrã todo.

Quando houver uma nova versão do Shellglow pronta, aparece na barra de título um botão como **Atualizar para 1.4** (consulte [Atualizações](#updates)).

#### A página

O resto da janela mostra a página escolhida na barra lateral. Pequenas mensagens aparecem durante alguns segundos no canto inferior direito; algumas têm um botão, como **Anular**.

@index: janela; barra lateral; barra de título; páginas; disposição

### A paleta de comandos {#start-palette}

A paleta de comandos é a forma mais rápida de chegar a qualquer sítio no Shellglow. Abra-a com **Ctrl+K** ou clique na caixa **Ir para ou executar…** na barra de título.

Comece a escrever e a paleta mostra o que corresponde:

- os seus servidores, para se ligar logo a um deles;
- páginas do Shellglow, como **Definições** ou **Chaves**;
- os seus excertos;
- os seus scripts, depois de a página Scripts os ter listado;
- as ferramentas, pelo nome, como **Análise de portas** ou **Comparar ficheiros**;
- ações, como abrir um novo separador, **Escrever em todos os painéis**, **Gravar a saída**, exportar servidores ou abrir esta ajuda.

O que a sua organização desligou continua na lista, com essa indicação.

Não precisa de escrever as palavras inteiras: bastam as primeiras letras de cada palavra, pela ordem certa. Use as setas **Para cima** e **Para baixo** para escolher e **Enter** para executar o que está escolhido. **Escape** fecha a paleta.

Também pode escrever diretamente uma ligação, por exemplo **ssh admin@10.0.0.5**. Se nada corresponder, a paleta di-lo e lembra que pode escrever **ssh user@host** para se ligar.

@index: paleta de comandos; Ctrl+K; Ir para ou executar; pesquisa rápida; teclado

### Ajuda na aplicação {#start-help}

Esta ajuda faz parte do Shellglow, por isso funciona sem ligação à Internet.

- Prima **F1** para abrir a ajuda na parte sobre a página em que está.
- Ou clique no botão redondo **?** (**Ajuda**), logo à esquerda da caixa **Ir para ou executar…** na barra de título.

A ajuda tem um índice de conteúdos, um índice de palavras e uma caixa de pesquisa. As ligações no texto levam-no a outras partes da ajuda.

@index: ajuda; F1; manual; guia do utilizador; botão de ponto de interrogação

## O primeiro arranque {#start-first}

Da primeira vez que abre o Shellglow, ele vai diretamente para a página **Servidores**. A lista está vazia, por isso a página diz **O seu estaleiro está vazio** e oferece **Novo servidor** e **Importar**.

Se a sua organização tiver um aviso para si, ele aparece primeiro: leia-o e escolha **Aceitar**. Se tiver de ser aceite, **Recusar e sair** fecha o Shellglow.

#### Configurar o cofre

O Shellglow não o obriga a criar nada para começar. Mas, para guardar palavras-passe neste computador, precisa do seu cofre cifrado. Enquanto não houver cofre, o Shellglow limita-se a pedir a palavra-passe sempre que se liga.

Para criar o cofre, abra **Definições**, procure **Cofre** e, ao lado de **Ainda não há cofre**, escolha **Configurar**. Vai:

1. escolher uma palavra-passe mestra e escrevê-la duas vezes, e depois escolher **Criar cofre**;
2. ver **O seu código de recuperação** uma única vez: anote-o ou guarde-o num gestor de palavras-passe e depois escolha **Já o guardei**;
3. receber a proposta de um PIN, para voltar depressa depois de o Shellglow se bloquear sozinho.

O capítulo [O cofre](#vault) explica tudo isto em pormenor, incluindo [o PIN](#vault-pin) e [o código de recuperação](#vault-recovery).

@index: primeiro arranque; cofre; palavra-passe mestra; configurar; código de recuperação; lista de servidores vazia

## Ligar pela primeira vez {#start-quick}

Não precisa de guardar um servidor antes de se ligar a ele. Na página **Servidores**, a caixa no topo diz **Procure um servidor ou escreva ssh user@host**. Escreva para onde quer ir e prima **Enter**, ou escolha **Ligar**.

O Shellglow entende o que escreveria num terminal, por exemplo:

- **anna@server.example.com** ou **server.example.com**
- **ssh anna@server.example.com -p 2222**
- **anna@server.example.com:2222**
- **telnet 192.168.1.1**, **mosh**, **sftp**, **ftp**, **ftps**, **vnc**, **rdp** seguidos de um endereço
- **serial COM3 115200**
- ligações como **sftp://anna@server.example.com**

Se o que escreveu corresponder exatamente a um servidor guardado, o Shellglow liga-se a esse servidor. Uma palavra-passe escrita no endereço é deixada de fora e é-lhe pedida da forma correta.

Da primeira vez que chega a um servidor, o Shellglow pergunta se confia na chave dele (consulte [Chaves dos servidores](#terminal-server-keys)). Depois pede o nome de utilizador e a palavra-passe, a não ser que uma chave ou o agente SSH inicie a sessão por si (consulte [Iniciar sessão](#hosts-sign-in)).

A sessão abre num novo separador. Para a guardar para a próxima vez, clique com o botão direito no separador e escolha **Guardar sessão** (consulte [Histórico de sessões](#hosts-history)).

@index: ligação rápida; ligar; ssh user@host; primeira ligação; endereço; porta

## Áreas de trabalho {#start-workspaces}

Uma área de trabalho lembra-se de um conjunto de separadores, com os seus painéis divididos, para os voltar a abrir todos de uma vez. É útil para trabalho a que volta muitas vezes, como "servidores web" ou "o laboratório".

#### Guardar uma área de trabalho

1. Abra os separadores e painéis que quer guardar.
2. Na página **Terminais**, clique em **Guardar área de trabalho** na barra de ferramentas (o ícone de disco), ou procure-o na paleta de comandos.
3. Escreva um **Nome da área de trabalho** e confirme.

#### Abrir uma área de trabalho

As áreas de trabalho guardadas aparecem em **Áreas de trabalho** na barra lateral (abra a barra se só vir ícones). Clique numa para voltar a abrir os seus separadores e painéis: cada painel liga-se ao seu servidor ou abre a sua linha de comandos local. Uma ligação rápida que nunca foi guardada como servidor não pode ser reaberta, por isso fica de fora. Cada linha de comandos local abre com a que escolheu para ela, na sua pasta. Se um painel não puder ser aberto, por exemplo porque o seu servidor foi apagado ou a sua linha de comandos já não está instalada, os outros painéis abrem na mesma e uma mensagem indica o separador onde estava. Uma área de trabalho guardada por uma versão mais antiga não indica que linha de comandos usava um painel local: abra essas linhas de comandos de novo e guarde a área de trabalho.

Para remover uma área de trabalho, aponte para ela e clique no **×** que aparece, ou escolha-a com o teclado e prima **Delete**.

#### Reabrir a última sessão

Quando inicia o Shellglow e a última sessão tinha separadores abertos, a página **Servidores** diz **A última sessão tinha separadores abertos.** Escolha **Reabrir** para os voltar a abrir.

@index: áreas de trabalho; guardar área de trabalho; repor separadores; reabrir; conjuntos de separadores

## A área de notificação e fechar {#start-tray}

O Shellglow põe um ícone na área de notificação, junto ao relógio. Clique nele para voltar a mostrar a janela. Clique com o botão direito para ver um menu:

- **Mostrar o Shellglow**
- **Novo terminal**
- **Ir para ou executar…**
- **Bloquear**
- **Parar o acesso de IA** (consulte [O botão de paragem da IA](#ai-kill))
- **Sair do Shellglow**

#### Fechar a janela

Da primeira vez que fecha a janela principal, o Shellglow pergunta **Manter o Shellglow a funcionar na área de notificação?** Escolha **Manter na área de notificação** para deixar ligações, reencaminhamentos e servidores locais a funcionar em segundo plano, ou **Sair** para fechar tudo. Pode mudar a sua resposta mais tarde nas [Definições](#settings).

Quando fechar terminaria alguma coisa, o Shellglow pergunta **Fechar o Shellglow?** e diz o que terminaria, com quantos de cada: terminais ligados, ambientes de trabalho remotos ligados, transferências em curso ou em espera, transferências que não podem continuar após reiniciar, ficheiros editados noutro programa que ainda não foram enviados de volta para o servidor, servidores ainda a executar um excerto e scripts ainda em execução. Antes disso, há uma pergunta sobre os documentos com alterações por guardar: consulte [Editar ficheiros](#files-edit). Escolha **Fechar** para sair, ou **Cancelar** para continuar como antes. As transferências que podem continuar após reiniciar ficam à espera na lista da próxima vez que o Shellglow iniciar (consulte [Copiar e transferências](#files-transfers)), e os ficheiros editados que não foram enviados de volta ficam neste computador. Pedir de novo enquanto a pergunta está aberta não abre uma segunda. A mesma pergunta vem do botão de fechar e de **Sair do Shellglow** na área de notificação, exceto com o Shellglow bloqueado: consulte [O ecrã de bloqueio](#vault-lock).

Quando só restam transferências que podem continuar após reiniciar, **Fechar quando as transferências terminarem** mantém o Shellglow aberto até terminarem e depois fecha-o; **Manter aberto** na mensagem que aparece desfaz essa escolha.

Se a pergunta inclui terminais e ambientes de trabalho remotos depende de **Confirmar antes de fechar uma sessão em curso** e **Perguntar antes de fechar um ambiente de trabalho ligado** nas [Definições](#settings). Tudo o resto que a pergunta enumera é sempre incluído.

No Linux, o ambiente de trabalho tem de ter uma área de notificação. O KDE Plasma, o Cinnamon, o Xfce e o Ubuntu têm uma; noutros ambientes GNOME, instale e ative a extensão **AppIndicator and KStatusNotifierItem Support**. Sem área de notificação, fechar a janela termina o Shellglow.

No macOS, a área de notificação é a barra de menus, no topo do ecrã, e as perguntas e definições do Shellglow dizem **barra de menus** onde diriam área de notificação. Clique no ícone do Shellglow para abrir o mesmo menu; **Mostrar o Shellglow** traz a janela de volta. Clicar no Shellglow na Dock, ou abri-lo outra vez, também a traz de volta, mesmo quando o ícone na barra de menus não está à vista, por exemplo tapado pela estrutura da câmara.

Quando algo terminaria, ⌘Q pergunta **Fechar o Shellglow?**, tal como **Sair do Shellglow** no menu do ícone, **Sair** na Dock, terminar a sessão, reiniciar e desligar. Quando o Shellglow pergunta, o Mac desiste de terminar a sessão, reiniciar ou desligar: responda e tente de novo. Com o Shellglow bloqueado e algo a correr ou um documento por guardar, é preciso, em vez disso, sair uma segunda vez, o que termina o que está a correr e perde o que não foi guardado. Ainda não disponíveis no macOS: scripts importados (os seus próprios scripts Lua funcionam), as ferramentas que leem dados do sistema (hardware, portas em uso, análise da rede), Option como Meta no terminal e atalhos predefinidos próprios para o Mac (algumas teclas predefinidas são reservadas pelo macOS ou escrevem caracteres, incluindo mudar de separador; consulte [Atalhos de teclado](#shortcuts)).

@index: área de notificação; ícone; barra de menus; fechar; sair; continuar em segundo plano; minimizar para a área de notificação; Dock; terminar sessão; desligar
