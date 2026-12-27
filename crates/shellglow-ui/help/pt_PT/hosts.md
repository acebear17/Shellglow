# Servidores {#hosts}

A página **Servidores** é o seu livro de endereços. Cada servidor é um sítio a que se liga: um servidor, um router, uma máquina virtual, um ambiente de trabalho remoto ou uma linha de comandos neste computador.

No topo da página:

- a caixa **Procure um servidor ou escreva ssh user@host** procura nos seus servidores enquanto escreve e, quando prime **Enter**, liga-se ao que escreveu (consulte [Ligar pela primeira vez](#start-quick));
- **Ligar**, **Novo servidor** e **Novo grupo**;
- as etiquetas que usa, uma escolha de ordenação (**Por nome**, **Por última utilização**, **Por endereço**).

Enquanto ainda não tem servidores, a página propõe **Importar** para os trazer. Quando já tem alguns, **Importar** e **Exportar** ficam em **Definições** › **Servidores**.

Mais abaixo, a página mostra os seus **Grupos**, os seus **Servidores**, as linhas de comandos de **Este computador** e o seu **Histórico**.

Clique num servidor para se ligar. O ponto num servidor é o mesmo do ponto no seu separador: verde quando está ligado agora, âmbar enquanto se liga ou tenta de novo, e vermelho quando a sessão não se conseguiu ligar ou a ligação caiu. Um ícone a cinzento significa que o servidor não responde (consulte [Servidores inacessíveis](#hosts-offline)), e uma estrela significa que é um favorito. O botão do lápis abre o editor do servidor, e o botão **Mais** (ou o botão direito do rato) abre um menu com **Ligar**, **Ficheiros neste servidor**, **Editar**, **Duplicar**, **Favorito**, **Copiar ligação** e **Eliminar**. Um servidor eliminado pode ser recuperado com **Anular** durante alguns segundos.

Com o teclado, **Tab** vai para uma lista de cartões e as setas passam de um para outro. **Enter** liga, e a tecla **Menu** ou **Shift+F10** abre o menu.

Também pode premir **Ctrl+Shift+H** em qualquer lado para voltar a esta página.

@index: servidores; lista de servidores; livro de endereços; anfitriões; Ctrl+Shift+H

## Adicionar e editar um servidor {#hosts-add}

Escolha **Novo servidor** para abrir o editor do servidor. Ele desliza a partir da direita. Para alterar um servidor mais tarde, clique no botão do lápis (**Editar**).

Os campos mais comuns aparecem primeiro:

- **Tipo**: o tipo de ligação, SSH a não ser que escolha outro (consulte [Tipos de ligação](#hosts-protocols)).
- **Nome**: o nome que aparece na sua lista. É opcional; sem ele, é usado o endereço.
- **Endereço** e **Porta**: onde está o servidor. Deixe a porta vazia para usar a habitual.
- **Grupo**: onde fica o servidor na sua lista (consulte [Grupos](#hosts-groups)).
- **Nome de utilizador** e **Palavra-passe**: consulte [Iniciar sessão](#hosts-sign-in).
- **Chave** e **Credencial**: consulte [Chaves num servidor](#hosts-keys).
- **Etiquetas**: palavras separadas por vírgulas, como **prod, web**.

Mais abaixo há secções que se abrem clicando no nome:

- **Como lá chegar**: servidores intermédios, proxies, **Manter ativa a cada (segundos)** e uma **Referência do gestor de palavras-passe** (consulte [Servidores intermédios e proxies](#hosts-jump)).
- **SSH**: **Usar o agente SSH**, **Reencaminhar o agente**, **Reencaminhar X11**, **Reencaminhamento X11 não fidedigno** (visível quando o X11 é reencaminhado), **Compressão**, **Permitir algoritmos antigos** (só para equipamentos antigos; são fracos), **Mostrar carga do servidor**, **Executar em vez da linha de comandos** e **Ambiente (NOME=valor)**.
- **Terminal**: **Cores**, **Realce**, **Executar ao ligar** (um excerto, consulte [Executar um excerto quando um servidor liga](#snippets-start)), **Macro ao ligar**, **Tipo de terminal**, **Ligar de novo quando a ligação cair**, **Gravar a saída** e **Só leitura**.
- **Texto, teclas e colar**: **Tamanho do texto**, **Backspace envia** (Ctrl+H para um equipamento em que o Backspace escreve ^?), **Pausa após cada linha colada (milissegundos)** para um equipamento lento, e **Título do separador**: se o servidor o pode mudar.
- **Ficheiros**: **Abrir nesta pasta do servidor** e **Acompanhar a pasta do terminal**: se o explorador de ficheiros vai para onde o terminal for.
- **Notas e cor**: uma **Cor do separador** e as suas próprias **Notas**.

Se deixar um destes em aberto, o campo diz o que se aplica e de onde vem, como **Produção: 14** para um grupo ou **Definições: 13**. Um campo decidido pela sua organização aparece a cinzento.

A **Troca de chaves pós-quântica**, em **SSH**, protege o que é enviado agora de vir a ser lido por um futuro computador quântico. Desligue-a só para um servidor que não consiga ligar com ela.

O Shellglow mostra todos os terminais em UTF-8. Um servidor importado com outro conjunto de caracteres di-lo em **Texto, teclas e colar**.

Escolha **Guardar** ou prima **Enter** num campo. **Cancelar** ou **Escape** fecha o editor sem guardar, e **Remover** elimina o servidor.

Os terminais abertos do servidor seguem logo uma mudança de cores, tamanho do texto ou realce, exceto se escolheu um perfil de realce para essa sessão. Um grupo faz o mesmo para os servidores que os recebem dele. O que diz respeito à ligação e à autenticação vale a partir da próxima ligação.

**Mostrar carga do servidor** põe uma barra por baixo do terminal com o uso de processador, memória, disco e rede do servidor.

Os servidores geridos pela sua organização aparecem num grupo próprio, **Gerido pela sua organização**, e não podem ser alterados. Use **Duplicar** para ter a sua própria cópia.

@index: novo servidor; editar servidor; editor do servidor; nome; endereço; porta; etiquetas; carga do servidor

## Tipos de ligação {#hosts-protocols}

A lista **Tipo** no editor do servidor oferece estes tipos de ligação. Os campos do editor mudam conforme cada um.

- **SSH**: um terminal seguro. É a escolha habitual.
- **Mosh**: um terminal que resiste a uma rede que muda ou falha. O Shellglow inicia o programa Mosh instalado no seu computador (no Windows, através do WSL).
- **Telnet** e **Rlogin**: terminais mais antigos, sem cifra, ainda usados por algum equipamento de rede.
- Porta série: um dispositivo numa porta COM ou num adaptador USB, com **Porta série**, **Velocidade**, **Bits de dados**, **Paridade**, **Bits de paragem** e **Controlo de fluxo**. Deixe a porta em **Escolher ao iniciar** para a escolher de cada vez.
- Linha de comandos local: um terminal neste computador. **Programa** é a linha de comandos a executar (vazio para a **Linha de comandos predefinida**).
- **WSL**: uma distribuição Linux instalada no Windows, escolhida em **Distribuição**.
- **SFTP**, **FTP** e **S3**: armazenamento de ficheiros, aberto na página [Ficheiros](#files). O FTP tem uma escolha de **Encriptação**; o S3 tem **Chave de acesso**, **Chave secreta**, **Região** e **Contentor**. Um servidor cujo endereço começa por http:// não é encriptado.
- **WebDAV**: armazenamento de ficheiros em servidores como o Nextcloud, o ownCloud e muitos NAS, aberto na página [Ficheiros](#files). **Endereço da pasta** é o endereço completo da pasta a abrir, por exemplo https://cloud.example.com/remote.php/dav/files/eu. Deixe **Nome de utilizador** vazio para um servidor que não o peça. Ficheiros com mais de 16 MB não podem ser enviados para um servidor que precise do tamanho do ficheiro antes de ele chegar.
- **Azure Blob Storage**: o armazenamento de ficheiros da Microsoft, aberto na página [Ficheiros](#files). Escreva o nome da conta em **Conta de armazenamento**, escolha **Chave da conta** ou **Token SAS** em **Iniciar sessão com**, e cole a chave ou o token. Os contentores aparecem como pastas; preencha **Contentor** quando a chave ou o token só puder usar um. Deixe **Servidor (vazio para Azure)** vazio, ou indique outro endereço, por exemplo http://127.0.0.1:10000/devstoreaccount1 para o emulador Azurite.
- **Google Cloud Storage**: o armazenamento de ficheiros da Google, aberto na página [Ficheiros](#files). Escolha **Chaves HMAC** em **Iniciar sessão com** e indique a **Chave de acesso** e a **Chave secreta**, ou escolha **Chave da conta de serviço** e cole todo o ficheiro JSON que a Google deu para a conta de serviço. Os contentores aparecem como pastas; preencha **Contentor** quando a chave só puder usar um. Deixe **Servidor (vazio para Google)** vazio.
- **VNC** e **RDP**: o ecrã de outro computador, num separador ou num painel ao lado dos seus terminais. Veja [Ambientes de trabalho remotos](#hosts-desktops).
- **XDMCP**: um ambiente de trabalho X remoto, aberto com um servidor X instalado no seu computador.
- Página Web, e ficheiro, pasta ou ligação: abertos com o seu navegador ou com o programa que o sistema usa.

A sua organização pode desligar alguns destes tipos. Nesse caso, ao ligar, é indicado que não é permitido.

@index: protocolos; SSH; Telnet; porta série; Mosh; WSL; RDP; VNC; SFTP; FTP; S3; WebDAV; Nextcloud; Azure; Azure Blob Storage; Google Cloud Storage; GCS; ambiente de trabalho remoto

## Ambientes de trabalho remotos {#hosts-desktops}

Um servidor do tipo **RDP** (um ambiente de trabalho remoto do Windows) ou **VNC** abre num separador, como um terminal. Pode dividi-lo, arrastá-lo para o lado de um terminal, passá-lo para uma janela própria e guardá-lo numa área de trabalho. O que escreve nunca é enviado para vários ambientes de trabalho remotos ao mesmo tempo. A **Escala** e a **Área de transferência**, escolhidas na barra de ferramentas, ficam guardadas no servidor: o editor do servidor mostra-as e pode alterá-las, e uma nova ligação usa o que o servidor indicar nesse momento.

#### A barra de ferramentas

A barra por cima da imagem indica como a ligação está protegida e contém as suas ferramentas:

- **Acerca desta ligação**: o protocolo, como está encriptada, se iniciou sessão antes de o computador remoto mostrar o que quer que fosse (Autenticação ao Nível da Rede) e a impressão digital do certificado.
- **Enviar as teclas para o computador remoto** e **Devolver o teclado**: enquanto o computador remoto tem o teclado, a barra indica-o, e os atalhos do próprio Shellglow são escritos lá em vez de atuarem aqui. **Ctrl+Alt+Home** devolve sempre o teclado.
- **Enviar teclas especiais**: Ctrl+Alt+Del, a tecla Windows, Alt+Tab e outras que o seu computador guarda para si. **Manter a tecla Windows para este computador** está no mesmo menu.
- **Área de transferência**: se o texto copiado pode ir para o computador remoto, vir dele, ambos, ou nenhum. Começa em nenhum. Só se partilha texto, nunca ficheiros nem imagens.
- **Só ver: não enviar nada**: não é enviada nenhuma tecla, clique ou texto da área de transferência.
- **Ajustar ao painel**, **Tamanho real** e **Escala e resolução**, para a ampliação, para esticar e para um tamanho fixo do ecrã remoto. Mudar o tamanho do ecrã remoto liga de novo.
- **Ecrã inteiro** (**Ctrl+Alt+Enter**): leve o ponteiro ao limite superior para a barra voltar.
- **Ligar de novo**, **Desligar** e **Definições deste ambiente de trabalho**.

#### Escrever

Por RDP, o que escreve é enviado como caracteres, seja qual for o seu teclado. Alguns servidores, como o xrdp no Linux, só conseguem escrever o que existe num teclado dos EUA: um carácter como ç, ã ou € não chega lá. Um acento sozinho, como ^ ou ~ numa tecla que espera pela letra seguinte, não chega a nenhum servidor. Copie esses caracteres e cole-os; a **Área de transferência** tem de deixar o texto ir para o computador remoto. Numa sessão dessas, mantenha o esquema de teclado dos EUA: com outro, chegam outros caracteres.

#### Certificados e encriptação

Da primeira vez que se liga a um servidor RDP cujo certificado o seu computador ainda não reconhece como fidedigno, o Shellglow mostra a impressão digital do certificado e pergunta antes de iniciar sessão. Se esse certificado mudar mais tarde, o Shellglow avisa antes de enviar o que quer que seja, tal como faz com uma chave SSH que mudou. Aceite-o apenas se souber por que mudou.

Uma ligação VNC está **Encriptado**, **Através de um túnel SSH** ou **Não encriptado**, e a barra indica sempre qual. Antes de mostrar um ecrã não encriptado, o Shellglow pergunta. Nessa altura já iniciou sessão: se o servidor pedir uma palavra-passe, alguém na rede poderia descobri-la. Não use essa palavra-passe em mais lado nenhum. Para o proteger, dê ao servidor um servidor intermédio (veja [Servidores intermédios e proxies](#hosts-jump)).

Quando o Shellglow se bloqueia, os ambientes de trabalho remotos continuam ligados, mas nada deles é mostrado, e nada lhes é enviado, até o utilizador voltar.

#### No editor de servidores

- **Abrir em**: **Como indicam as Definições**, **Um separador do Shellglow** ou **O programa do sistema** (Ligação ao Ambiente de Trabalho Remoto ou FreeRDP para RDP, um visualizador VNC para VNC).
- **Tamanho do ecrã remoto**: vazio para acompanhar o painel, ou um tamanho como 1920x1080.
- Para RDP: **Domínio**, **Cores** e **Qualidade**. Para VNC: **Cores** e **Codificação**.
- **Usar todos os monitores deste computador**: para RDP no programa do sistema.

As mesmas escolhas para todos os servidores estão nas Definições, em **Ambientes de trabalho remotos**.

#### O que precisa do programa do sistema

O cliente RDP do próprio Shellglow inicia sessão com um nome e uma palavra-passe. Não passa por um Gateway de Ambiente de Trabalho Remoto, não inicia sessão com a conta do Windows que já está a usar, não se estende por vários monitores e não partilha unidades, impressoras, smart cards, som nem ficheiros. Para isso, escolha **O programa do sistema**. A sua organização pode decidir qual dos dois pode ser usado e o que a área de transferência pode fazer.

@index: ambiente de trabalho remoto; RDP; VNC; ecrã inteiro; Ctrl+Alt+Del; área de transferência; certificado; impressão digital; só ver; escala; resolução; NLA; Gateway de Ambiente de Trabalho Remoto; teclas especiais; esquema de teclado; xrdp

## Grupos {#hosts-groups}

Os grupos mantêm a sua lista arrumada e poupam-lhe escrever as mesmas definições vezes sem conta.

Escolha **Novo grupo** para criar um. Um grupo tem um **Nome** e pode ficar dentro de outro grupo: escolha esse em **Grupo**. Clique num grupo para o abrir; o caminho no topo da lista (como **Todos os servidores / Lab / Switches**) leva-o de volta para cima.

Cada cartão de grupo tem dois botões: **Ligar a todos**, que abre todos os servidores do grupo, e **Editar grupo**.

#### Pôr um servidor num grupo

Arraste o cartão de um servidor para o cartão de um grupo: o grupo acende-se e, ao largar, o servidor fica nele. Para tirar um servidor, abra o seu grupo e arraste-o para um nome do caminho no topo: para **Shellglow** volta a não ter grupo, para outro nome passa para esse grupo. Prima Esc enquanto arrasta para deixar o servidor onde estava. Uma mensagem diz para onde foi, com **Anular**.

Com o teclado, abra o servidor com **Editar** e escolha o seu **Grupo**.

#### Ocultar agrupados

No topo, a lista mostra todos os servidores, também os que estão em grupos. Dentro de um grupo mostra os servidores que estão diretamente nesse grupo, e uma pesquisa ou uma etiqueta procura também nos grupos abaixo. Ligue **Ocultar agrupados**, ao lado de **Ocultar inacessíveis**, e cada servidor só aparece no seu próprio grupo, também ao pesquisar: no topo, só os que não têm grupo. O Shellglow lembra-se desta escolha.

#### Definições herdadas

Um grupo tem quase todas as definições de um servidor: nome de utilizador, palavra-passe, chave, credencial, servidor intermédio, proxy, manter ativa, opções SSH, cores e mais. O que um servidor deixar vazio é tirado do seu grupo. Se o grupo também o deixar vazio, vem do grupo acima, e assim por diante. Ganha sempre o grupo mais próximo.

Os dados de início de sessão andam juntos. Um servidor com palavra-passe, chave ou credencial própria não recebe nenhuma delas dos grupos, por isso nunca se mistura a palavra-passe de um sítio com a chave de outro.

As variáveis de ambiente são combinadas: primeiro as do próprio servidor, depois as que os grupos acrescentam.

@index: grupos; pastas; definições herdadas; herança; Ligar a todos; grupos dentro de grupos; arrastar e largar; mover para grupo; Ocultar agrupados

## Iniciar sessão {#hosts-sign-in}

O Shellglow pode iniciar sessão num servidor de várias formas. Tenta o que o servidor tem configurado e pergunta-lhe quando precisa de mais.

- **Palavra-passe**: escreva-a no editor do servidor para a guardar no cofre cifrado (o campo passa a dizer **Guardada no cofre**). Se a deixar vazia, diz **Perguntar sempre**. O campo da palavra-passe só aparece depois de ter [um cofre](#vault).
- **Chave**: uma chave SSH, escolhida em **Chave** (consulte [Chaves num servidor](#hosts-keys)).
- **Agente SSH**: ligue **Usar o agente SSH** para usar as chaves que o agente SSH do sistema guarda. **Reencaminhar o agente** deixa o servidor usar essas chaves enquanto estiver ligado; ligue-o só em servidores em que confia.
- O Shellglow lê o primeiro **CertificateFile** em cada ligação. O certificado tem de corresponder à chave privada. Os certificados do agente SSH também funcionam.
- **Credencial**: um nome de utilizador e uma palavra-passe guardados, que pode partilhar entre muitos servidores, criados na página **Chaves** em **Chaves e credenciais**.

#### Quando o Shellglow pergunta

Se um servidor não tiver nome de utilizador ou palavra-passe, o Shellglow mostra **Iniciar sessão em** seguido do servidor, com campos para o nome de utilizador e a palavra-passe. Deixe a palavra-passe vazia para entrar com uma chave. Se a palavra-passe estiver errada, diz **Não funcionou. Verifique o nome de utilizador e a palavra-passe.** e pergunta de novo.

Ligue **Lembrar este início de sessão** para guardar o que escreveu para a próxima vez: a palavra-passe vai para o cofre. Numa ligação rápida, o servidor também é guardado na sua lista.

Uma chave protegida por frase-passe pede **Frase-passe da chave**, seguido do nome dela.

@index: iniciar sessão; palavra-passe; Perguntar sempre; Lembrar este início de sessão; agente SSH; certificado; frase-passe; autenticação

### Chaves num servidor {#hosts-keys}

Uma chave SSH inicia sessão sem palavra-passe e é mais segura do que uma.

No editor do servidor, escolha uma chave em **Chave**. A lista tem as chaves da página **Chaves**, onde pode criar uma chave nova, importar uma que já tenha e pôr a sua parte pública num servidor (consulte [Chaves](#keys)).

Se a chave tiver frase-passe, o Shellglow pede-a quando for precisa.

**Credencial**, ao lado de **Chave**, escolhe antes uma credencial guardada: um nome de utilizador com uma palavra-passe (ou uma referência de um gestor de palavras-passe) que vários servidores partilham. Crie uma na página **Chaves** com **Nova credencial**.

Como as outras definições, uma chave pode ser definida num grupo e herdada por todos os servidores dele (consulte [Grupos](#hosts-groups)).

@index: chaves; chave SSH; chave num servidor; credencial guardada; Nova credencial

### Inícios de sessão de gestores de palavras-passe {#hosts-managers}

Se tiver ligado um gestor de palavras-passe no Shellglow (Passbolt, Bitwarden, 1Password ou Proton Pass, consulte [Gestores de palavras-passe](#managers)), o Shellglow pode iniciar sessão nos seus servidores com os inícios de sessão que ele guarda.

#### Quando se liga

Quando uma ligação pergunta com que utilizador entrar, o Shellglow procura nos seus gestores de palavras-passe os inícios de sessão cujo endereço Web corresponde ao endereço do servidor. Quando o endereço de um início de sessão indica uma porta, tem de ser a porta pela qual se chega ao servidor. Aparecem como botões, por exemplo **Do Passbolt: web-01 (deploy)**. Escolha um para entrar com ele: a palavra-passe é lida e usada sem nunca ser mostrada. Ou escreva o nome de utilizador e a palavra-passe, em **Ou escreva-os:**.

Ligue **Associar este anfitrião ao início de sessão que eu escolher**, e da próxima vez o servidor inicia sessão com ele sozinho. Só fica guardado onde está a palavra-passe, nunca a palavra-passe.

#### No editor do servidor

Um servidor sem palavra-passe oferece **Usar um início de sessão de um gestor de palavras-passe**. Mostra os inícios de sessão para o endereço do servidor, e **Procurar todos os inícios de sessão pelo nome** encontra qualquer outro. Escolher um preenche a referência (e o nome de utilizador, se estiver vazio). Também pode escrever uma referência em **Como lá chegar**, no campo **Referência do gestor de palavras-passe**, por exemplo **op://vault/item/password**.

O Proton Pass não consegue listar os seus inícios de sessão, por isso só é usado por referência. O Shellglow só oferece inícios de sessão dos gestores de palavras-passe que a sua organização permite.

@index: gestor de palavras-passe; Passbolt; Bitwarden; 1Password; Proton Pass; inícios de sessão; referência do gestor de palavras-passe; associar um início de sessão

## Servidores intermédios e proxies {#hosts-jump}

Alguns servidores só se alcançam através de outro, ou através de um proxy. Isto configura-se em **Como lá chegar**, no editor do servidor.

#### Servidores intermédios

Em **Passar por**, escolha outro servidor SSH da sua lista. O Shellglow liga-se primeiro a esse servidor e chega a este através dele. Não se abre nada a mais no seu computador: o salto fica dentro da ligação. O Shellglow recusa uma cadeia de servidores intermédios que volte a si própria.

Para passar por vários servidores seguidos, escreva-os na ligação rápida com **-J**, por exemplo **ssh -J gate1,gate2 anna@inner**, ou importe-os de um ficheiro de configuração SSH.

#### Proxies

Em **Proxy**, escolha **SOCKS5**, **HTTP** ou **Comando**:

- para SOCKS5 e HTTP, indique o **Endereço do proxy** e a respetiva **Porta**, e o **Nome de utilizador do proxy** e a **Palavra-passe do proxy** se ele os pedir. A palavra-passe fica no cofre, só para esse endereço: mude o endereço ou a porta e o Shellglow esquece-a;
- para **Comando**, escreva o programa a executar, usando **%host**, **%port** e **%user** onde vão os dados do servidor.

#### Manter a ligação aberta

**Manter ativa a cada (segundos)** envia de vez em quando uma pequena mensagem, para que os routers não cortem uma ligação parada. Por predefinição é a cada 60 segundos; 0 desliga-a.

@index: servidor intermédio; bastião; ProxyJump; proxy; SOCKS5; proxy HTTP; comando de proxy; manter ativa

## Pesquisa, etiquetas e favoritos {#hosts-search}

#### Pesquisar

Escreva na caixa no topo da página **Servidores** e a lista vai encolhendo enquanto escreve. A pesquisa olha para o nome, endereço, nome de utilizador, etiquetas, notas e tipo de cada servidor, em todos os grupos abaixo daquele em que está. Várias palavras têm de corresponder todas.

Se nada corresponder, a página diz **Nada encontrado**, e **Enter** liga-se ao que escreveu como endereço.

#### Etiquetas

Dê etiquetas a um servidor no editor, separadas por vírgulas. Cada etiqueta em uso aparece como botão no topo da lista. Clique numa etiqueta para mostrar só os servidores que a têm; clique em várias para mostrar os servidores que têm todas. Clique de novo para desligar uma etiqueta.

#### Favoritos e ordenação

Escolha **Favorito** no menu de um servidor para o marcar com uma estrela. Quando a lista está ordenada **Por nome**, os favoritos aparecem primeiro.

A escolha de ordenação oferece também **Por última utilização** e **Por endereço**, que põe os endereços pela ordem natural (10.0.0.9 antes de 10.0.0.10).

@index: pesquisa; procurar um servidor; etiquetas; filtro; favoritos; estrela; ordenar

## Histórico de sessões {#hosts-history}

No fundo da página **Servidores**, **Histórico** mostra as sessões que abriu recentemente, incluindo ligações rápidas que nunca guardou. Clique numa para a abrir de novo. Os ambientes de trabalho remotos a que se ligou também aparecem, com o nome atual do seu servidor. Um cujo servidor foi apagado não pode ser aberto daqui.

Clique com o botão direito numa entrada para ver **Ligar** e **Remover do histórico**. **Limpar histórico** esvazia a lista toda e esquece também os comandos que escreveu.

#### Guardar uma ligação rápida

Uma ligação rápida pode ser guardada como servidor enquanto está aberta: clique com o botão direito no separador e escolha **Guardar sessão**. Se mudou o nome do separador, **Guardar este nome** guarda o servidor com o novo nome. O Shellglow indica então que o servidor está agora nos seus servidores.

#### Comandos que escreveu

O Shellglow também se lembra dos comandos que escreve, para os poder sugerir: num terminal, prima **Ctrl+Espaço** para ver uma lista, depois use as setas e **Enter**. As palavras-passe e outros segredos nunca ficam neste histórico. Guarda os 5000 comandos mais recentes; **Limpar histórico**, aqui ou em **Definições** › **Histórico**, esquece-os todos.

A sua organização pode desligar o histórico. Nesse caso, a secção **Histórico** não aparece.

@index: histórico; sessões recentes; Limpar histórico; Guardar sessão; sugestões de comandos; Ctrl+Espaço

## Servidores inacessíveis {#hosts-offline}

O Shellglow verifica de tempos a tempos se cada servidor guardado responde, e põe a cinzento o ícone de um servidor que não responde. Aponte para um ícone a cinzento para ver o que a última verificação encontrou e quando; um leitor de ecrã di-lo com o servidor.

Uma verificação abre uma ligação à porta do servidor, a mesma porta que uma sessão usaria, e fecha-a logo: nada é enviado e ninguém inicia sessão. Uma sessão que se liga também conta como resposta, e uma que falha ou cai é verificada de novo de imediato.

Para que um servidor não oscile entre os dois estados, só é dado como inacessível depois de três verificações seguidas falharem ao longo de pelo menos um minuto. Basta uma resposta para voltar a aparecer como acessível. Enquanto um servidor não for verificado, nada é mostrado. Uma verificação que nada diz sobre o servidor, como este computador estar sem rede ou sem saída dela, ou um nome ainda a ser procurado desde a verificação anterior, não muda nada.

Os servidores que respondem são verificados a cada dois minutos. Os inacessíveis são verificados cada vez menos, até a cada dez minutos. Só algumas verificações correm ao mesmo tempo, e nada é verificado enquanto o Shellglow está bloqueado.

Alguns servidores nunca são verificados pela rede: portas série, as consolas e o WSL deste computador, ficheiros e páginas web, armazenamento S3, WebDAV, Azure e Google, XDMCP, e servidores alcançados através de um servidor intermédio ou de um proxy. As consolas e os sistemas WSL deste computador aparecem como acessíveis quando o seu programa é encontrado (o PowerShell, o Command Prompt e o Git Bash em **Este computador** aparecem sempre assim), e esbatidos com **Não encontrado neste computador** quando não é.

**Ocultar inacessíveis**, ao lado da escolha de ordenação, deixa os servidores inacessíveis fora da lista. O Shellglow lembra-se desta escolha. Quando todos os servidores estão ocultos, a página indica-o, com **Mostrar servidores inacessíveis**.

Para parar as verificações, desligue **Mostrar que servidores estão inacessíveis** nas [Definições](#settings), em **Servidores**. A sua organização também as pode desligar.

@index: inacessível; acessível; contactável; offline; online; a cinzento; Ocultar inacessíveis; ponto vermelho; estado do servidor

## Importar e exportar {#hosts-import}

#### Importar

Escolha **Importar servidores** › **Importar** em **Definições** › **Servidores**, ou **Importar** na página **Servidores** enquanto ainda está vazia. O Shellglow pergunta **Onde estão agora os seus servidores?** e mostra os sítios que consegue ler:

- **OpenSSH**: o ficheiro "config" da sua pasta .ssh;
- **PuTTY**: **Ler deste computador**, ou um ficheiro .reg exportado de outro computador;
- **SecureCRT**, **mRemoteNG** e **SuperPuTTY**: um ficheiro .xml exportado desses programas (o Shellglow explica como);
- **Outro programa ou uma folha de cálculo**: um ficheiro CSV. Se o seu programa não conseguir exportar, escolha **Guardar folha vazia**, preencha uma linha por servidor e depois escolha-a aqui;
- **Outro Shellglow**: um ficheiro criado com **Exportar**.

O Shellglow lê o ficheiro e mostra **Foi isto que se encontrou** antes de acrescentar o que quer que seja. Os servidores que já tem aparecem marcados como já existentes, ou como vindo a ganhar dados. Escolha **Importar** para os acrescentar.

Se o ficheiro não disser que coluna tem o endereço, o Shellglow pergunta **O que está em cada coluna?** e mostra um exemplo de cada uma. Indique qual é o **Endereço** e escolha o que as outras têm, ou deixe-as de fora. Desligue **A primeira linha dá nome às colunas** se a primeira linha já for um servidor. Nas outras folhas, **Alterar colunas** também leva até lá. Uma linha que não se possa usar, por exemplo porque a porta não é um número, fica de fora e o Shellglow diz qual.

**As palavras-passe nunca são importadas.** Escreve-as da primeira vez que se liga.

**Ler deste computador** lê também os ficheiros que a sua configuração OpenSSH inclui da sua pasta .ssh e da pasta SSH do sistema. Se escolher antes um ficheiro de configuração, os ficheiros que ele inclui são indicados, mas não lidos. Nada do que contém é executado durante a leitura. Se um servidor iniciar um programa neste computador ao ligar (ProxyCommand), o comando é mostrado antes de importar. A sua organização pode impedir esses programas. O Shellglow nunca altera os seus ficheiros SSH.

Para atualizar, escolha **OpenSSH** e volte a selecionar o mesmo ficheiro. Pode pesquisar por qualquer nome alternativo. **Definições efetivas do OpenSSH** mostra a origem dos valores. Verifique o endereço, a porta, o utilizador e o intervalo de manutenção da ligação e aplique as alterações em conjunto ou cancele. Os servidores removidos, os nomes locais, as notas, as opções de início de sessão e os saltos mantêm-se. Reponha os ficheiros em falta no caminho indicado ou escolha outra chave no editor do servidor. O Shellglow ignora as chaves em falta e tenta os outros métodos permitidos.

#### Exportar

Em **Definições** › **Servidores**, escolha **Exportar servidores** › **Exportar** para guardar os seus servidores e grupos num ficheiro, para os levar para outro computador ou partilhar. O ficheiro não tem palavras-passe nem referências ao sítio onde as guarda.

@index: importar; exportar; configuração OpenSSH; PuTTY; SecureCRT; mRemoteNG; CSV; colunas de uma folha; levar servidores para outro computador
