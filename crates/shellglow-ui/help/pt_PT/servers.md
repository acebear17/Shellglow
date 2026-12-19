# Servidores locais {#servers}

O Shellglow pode transformar este computador num pequeno servidor durante algum tempo: para entregar um ficheiro a um switch de rede, partilhar uma pasta com um colega, responder às perguntas de hora ou de nomes de um dispositivo, ou medir a rede. Abra a página **Servidores locais** a partir da barra à esquerda.

Os servidores estão listados à esquerda. Clique num para ver o que faz e configurá-lo à direita. Um ponto ao lado do nome mostra o estado: verde enquanto está a correr, cinzento quando está ligado mas parado.

Todos os servidores estão desligados até os ligar, e mesmo assim só correm quando premir **Iniciar**. De início, só os programas deste computador chegam aos seus servidores; para outros computadores, consulte [Permitir que outros computadores se liguem](#servers-share). Todos os servidores param quando o Shellglow fecha.

O que está disponível:

- [HTTP](#servers-http), [FTP](#servers-ftp), [TFTP](#servers-tftp) e [SSH](#servers-ssh) partilham uma pasta;
- [Telnet](#servers-telnet) abre um terminal neste computador;
- [Agendador](#servers-scheduler) corre comandos a horas marcadas;
- [DNS](#servers-dns), [DHCP](#servers-dhcp) e [NTP](#servers-ntp) respondem a dispositivos da sua rede;
- [Teste de velocidade](#servers-speed) mede a rede até outro Shellglow;
- [Syslog](#servers-syslog) recolhe as mensagens de registo dos dispositivos.

@index: servidores locais; servidores incorporados; partilhar ficheiros; página de servidores; alojar um servidor

## Iniciar e parar um servidor {#servers-start}

1. Clique no servidor na lista à esquerda.
2. Ligue **Ligar este servidor**. Se for a sua organização a decidir, o interruptor fica a cinzento e diz **Gerido pela sua organização**.
3. Preencha o que ele precisa: a maioria dos servidores pede uma **Pasta** (prima **Escolher** para a indicar), e alguns uma palavra-passe ou uma lista.
4. Se quiser, escreva uma **Porta**; o número cinzento no campo é o que é usado se o deixar vazio.
5. Prima **Iniciar**.

Enquanto corre, vê **A correr em** com o endereço e a porta, e uma lista **Clientes** (**Dispositivos** no DHCP) de quem o usou: **ligado**, **saiu**, **respondido**, **sem resposta** ou **recebido**, com a hora. A caixa em baixo mostra o que acontece, o mais recente primeiro.

Prima **Parar** para o parar. Desligar **Ligar este servidor** também o para.

Nos servidores com palavra-passe, o nome de utilizador é sempre shellglow. O campo da palavra-passe esvazia-se quando o servidor arranca, por isso escreva-a outra vez da próxima vez. Ao fim de dez palavras-passe erradas, um endereço tem de esperar cinco minutos antes de tentar de novo.

No Linux e no macOS, as portas abaixo de 1024 estão reservadas ao administrador, por isso os servidores que costumam usar uma delas arrancam nesse número mais 8000 (o FTP na 8021, por exemplo), exceto o DHCP.

@index: iniciar servidor; parar servidor; Ligar este servidor; porta; clientes; A correr em

## Permitir que outros computadores se liguem {#servers-share}

No topo da página **Servidores locais** está o interruptor **Permitir que outros computadores se liguem**. Quando está desligado, só os programas deste computador chegam aos seus servidores, o que é a escolha segura para experimentar.

Ligue-o quando outro computador ou um dispositivo da sua rede precisar de chegar a um servidor. Depois:

- inicie (ou pare e volte a iniciar) os servidores de que os outros precisam. Um servidor iniciado antes de ligar isto continua à escuta só neste computador e diz **Só este computador consegue chegar a ele: arrancou antes de outros computadores se poderem ligar. Pare-o e volte a iniciá-lo.**;
- cada servidor a correr diz se outros computadores lhe conseguem chegar, por exemplo **Outros computadores conseguem chegar a ele (TCP 8080). A porta só está aberta na firewall enquanto ele corre.**;
- na maioria dos computadores, a firewall tem de deixar entrar cada servidor. Consulte [A firewall](#servers-firewall).

Desligá-lo outra vez para todos os servidores que estavam à escuta para outros computadores e fecha as portas deles na firewall.

Alguns servidores enviam tudo sem encriptação, incluindo palavras-passe (HTTP, FTP e Telnet), e o HTTP, o FTP e o TFTP podem ser usados sem palavra-passe. Partilhe-os só em redes em que confia, e só enquanto precisar deles.

@index: permitir que outros computadores se liguem; partilhar na rede; acesso pela rede local; acessível; sem encriptação

## A firewall {#servers-firewall}

Uma firewall bloqueia outros computadores, a menos que uma regra os deixe entrar. O Shellglow só deixa entrar o que um servidor a correr precisa, e só enquanto ele corre.

#### No Windows

Quando prime **Iniciar** num servidor a que outros computadores podem chegar, o Shellglow diz **A abrir … na firewall: o computador pede o sim de um administrador.** e o Windows mostra a pergunta habitual a pedir autorização. Responda que sim e é criada uma regra só para a porta desse servidor, só para o Shellglow, nas redes Privadas e de trabalho (Domínio). As redes Públicas continuam fechadas. As regras ficam na Firewall do Windows Defender, no grupo Shellglow servers.

A regra é removida, com outra pergunta, quando o servidor para, quando desliga **Permitir que outros computadores se liguem** (uma pergunta para todos) e quando o Shellglow fecha.

- Se responder Não ao iniciar, o servidor não arranca.
- Se responder Não ao parar, a porta continua aberta, uma mensagem avisa, e o Shellglow volta a tentar da próxima vez que abrir.
- Se o Shellglow terminou de forma inesperada, fecha o que ficou aberto da próxima vez que abrir. Com o ufw, uma regra pela qual o Shellglow ainda esperava só é removida se o ufw a mostrar com a nota do Shellglow (shellglow-server), por isso uma regra que já tinha nunca é retirada; enquanto o ufw está desligado não a pode mostrar, por isso o Shellglow guarda-a para uma próxima vez. Com o nftables depois de reiniciar o computador, o Shellglow só pede o sim do administrador quando as regras guardadas (/etc/nftables.conf, ou /etc/sysconfig/nftables.conf no Fedora e no RHEL) ainda referem a sua cadeia, ou não podem ser lidas.

O FTP precisa também das portas 50100 a 50199 para enviar ficheiros, que são abertas com ele.

#### Mensagens que pode ver

- **Esta rede está definida como Pública, onde o Windows bloqueia outros computadores.** Se confia na rede, torne-a Privada nas Definições do Windows, Rede.
- **Uma regra antiga deixa outros computadores chegar a qualquer porta em que o Shellglow esteja à escuta, mesmo sem nenhum servidor a correr.** Prima **Removê-la** para apagar essa regra (o Windows pergunta primeiro).

#### No Linux

O Shellglow trabalha com o firewalld, o ufw ou o nftables, pedindo a palavra-passe do administrador de cada vez. Com o ufw, lê a lista de regras do ufw e faz as alterações nesse mesmo pedido: se já tiver uma regra sua para essa porta, o Shellglow deixa-a exatamente como está e não acrescenta nada (se a sua regra recusar ou rejeitar, o servidor diz **Bloqueado por uma regra da firewall que já tem**), e se o ufw estiver desligado, nada é acrescentado. Se não houver nenhuma firewall ativa, nada é perguntado. Se a firewall for uma que o Shellglow não consegue alterar em segurança, a página indica as portas que tem de deixar entrar por si.

@index: firewall; Firewall do Windows Defender; administrador; regra da firewall; rede Pública; ufw; firewalld

## HTTP {#servers-http}

O **HTTP** partilha uma pasta como página web. Quem lhe chegar pode abrir o endereço num navegador, ver a lista de ficheiros e transferi-los.

- **Pasta**: a pasta a partilhar.
- **Palavra-passe (nome de utilizador: shellglow)**: opcional. Sem ela, quem conseguir chegar ao servidor pode ler os ficheiros.
- **Porta**: 8080 se ficar vazia.
- **Deixar outros alterar ficheiros**: deixa outros enviar ficheiros para a pasta (com um programa capaz de os enviar, como o curl). Desligado de início.

Neste computador, abra http://127.0.0.1:8080 no navegador para o ver. A partir de outro computador, use o endereço mostrado a seguir a **A correr em** (com o endereço de rede deste computador no lugar de 0.0.0.0).

@index: servidor HTTP; servidor web; partilhar pasta; navegador; transferir ficheiros

## FTP {#servers-ftp}

O **FTP** partilha uma pasta com programas de FTP, como o FileZilla ou os gestores de ficheiros incluídos em muitos sistemas. O FTP não tem encriptação: qualquer pessoa na rede pode ler o que passa, incluindo palavras-passe.

- **Pasta**: a pasta a partilhar.
- **Palavra-passe (nome de utilizador: shellglow)**: opcional. Sem ela, qualquer pessoa que lhe chegue pode iniciar sessão.
- **Porta**: 21 se ficar vazia.
- **Deixar outros alterar ficheiros**: deixa outros enviar, mudar o nome e eliminar ficheiros na pasta. Desligado de início.

Quando outros computadores se podem ligar, os ficheiros passam pelas portas 50100 a 50199, que a firewall deixa entrar com o servidor. Consulte [A firewall](#servers-firewall).

@index: servidor FTP; partilhar pasta; FileZilla; portas passivas; sem encriptação

## TFTP {#servers-tftp}

O **TFTP** envia ficheiros a dispositivos de rede, como switches, routers e telefones que carregam o seu software ou as suas definições desta forma. Não tem palavras-passe: quem lhe chegar pode ler os ficheiros da pasta.

- **Pasta**: a pasta com os ficheiros.
- **Porta**: 69 se ficar vazia.
- **Deixar outros alterar ficheiros**: deixa os dispositivos enviarem também ficheiros para a pasta (por exemplo, uma cópia das definições de um switch). Desligado de início.

Para servir um dispositivo da sua rede, ligue primeiro [Permitir que outros computadores se liguem](#servers-share), e pare o servidor assim que o dispositivo tiver o que precisa.

@index: servidor TFTP; firmware; configuração de switch; dispositivos de rede; PXE

## SSH {#servers-ssh}

O **SSH** partilha uma pasta por SFTP, a forma segura de passar ficheiros. Qualquer programa de SFTP o pode usar, incluindo outro Shellglow.

- **Pasta**: a pasta a partilhar. Os outros só veem esta pasta.
- **Palavra-passe (nome de utilizador: shellglow)**: obrigatória; o servidor não arranca sem ela.
- **Porta**: 22 se ficar vazia.
- **Deixar outros alterar ficheiros**: deixa outros enviar, mudar o nome e eliminar. Desligado de início.

Enquanto o servidor funciona, o seu cartão mostra a **Impressão digital da chave do servidor**, com um botão para a copiar. Dê-a a quem se liga: o programa dessa pessoa mostra a mesma impressão digital na primeira vez, e assim sabe que chegou a este computador.

Tudo vai encriptado, por isso é a melhor escolha para partilhar ficheiros com alguém numa rede em que não confia totalmente.

@index: servidor SSH; servidor SFTP; partilha segura de ficheiros; encriptado

## Telnet {#servers-telnet}

O **Telnet** abre um terminal neste computador para quem iniciar sessão, a começar na pasta escolhida. Não tem encriptação: qualquer pessoa na rede pode ler o que é escrito e mostrado, incluindo palavras-passe.

- **Pasta**: onde o terminal começa.
- **Palavra-passe (nome de utilizador: shellglow)**: obrigatória; o servidor não arranca sem ela.
- **Porta**: 23 se ficar vazia.

Quem iniciar sessão pode correr comandos em seu nome. Use-o só por pouco tempo, numa rede em que confie, para equipamento antigo que não conheça nada melhor.

@index: servidor Telnet; terminal remoto; linha de comandos; sem encriptação

## Agendador {#servers-scheduler}

O **Agendador** corre comandos a horas marcadas, como cópias de segurança, enquanto estiver iniciado.

- **Pasta**: a pasta onde os comandos correm.
- A lista por baixo: **Uma tarefa por linha: minuto, hora, dia, mês, dia da semana, depois o comando**.

Por exemplo, 30 2 1-31 1-12 0-6 seguido de um comando corre-o todos os dias às 02:30. Também pode começar uma linha com uma palavra em vez dos cinco números: @hourly, @daily, @weekly, @monthly ou @yearly, ou @reboot para o correr uma vez quando o agendador arranca. Os dias da semana contam a partir de 0 (domingo).

O que cada comando faz aparece na caixa em baixo. As tarefas só são escritas aqui, nunca lidas de um ficheiro. O agendador não fica à escuta na rede, por isso a firewall não entra em jogo.

@index: agendador; cron; tarefas agendadas; cópias de segurança; correr a horas marcadas

## DNS {#servers-dns}

O **DNS** responde a perguntas sobre os nomes que indicar, e a mais nenhum. É útil para dar nomes fáceis aos dispositivos de uma rede pequena.

- Na lista, escreva **Um nome por linha: um endereço, depois os seus nomes**, por exemplo: 192.168.1.10 nas ficheiros.
- **Porta**: 53 se ficar vazia.

O texto depois de # numa linha é ignorado, por isso pode acrescentar notas. Para um dispositivo o usar, indique o endereço deste computador como servidor DNS dele.

@index: servidor DNS; servidor de nomes; nomes locais; ficheiro hosts

## DHCP {#servers-dhcp}

O **DHCP** dá endereços aos dispositivos da sua rede quando se juntam a ela. Use-o só onde nenhum router ou outro servidor o faça: dois dão endereços em conflito.

Só funciona com [Permitir que outros computadores se liguem](#servers-share) ligado. O Shellglow preenche valores razoáveis a partir do endereço deste computador:

- **Primeiro endereço** e **Último endereço**: o intervalo distribuído.
- **Máscara de rede**: normalmente 255.255.255.0.
- **Duração (minutos)**: quanto tempo um dispositivo fica com o endereço; 720 de início.
- **Endereço deste computador**: o endereço a partir do qual o servidor responde.
- **Router** e **Servidores DNS**: opcionais; são dados aos dispositivos para chegarem a outras redes e consultarem nomes. Separe vários servidores DNS com vírgulas.

Enquanto corre, **Dispositivos** lista cada dispositivo pelo endereço físico (MAC), com o endereço e até quando o mantém, ou **oferecido** enquanto ainda está a decidir. Para dar sempre o mesmo endereço a um dispositivo, consulte [Reservas DHCP](#servers-dhcp-reservations).

@index: servidor DHCP; endereços IP; duração; router; intervalo de endereços

### Reservas DHCP {#servers-dhcp-reservations}

Uma reserva faz com que um dispositivo receba sempre o mesmo endereço, o que ajuda com impressoras, câmaras e afins.

- Na lista **Dispositivos**, prima **Reservar** ao lado de um dispositivo para guardar o endereço que ele tem agora.
- Ou prima **Reservas DHCP** para abrir a lista: escreva um **Endereço físico (MAC)** e um **Endereço** e prima **Adicionar**.

Uma mensagem confirma, por exemplo aa:bb:cc:dd:ee:ff **recebe sempre** 192.168.1.50. Um servidor a correr fica a saber de imediato. Prima **Remover** ao lado de uma reserva para a eliminar, e **Concluído** para fechar a lista.

@index: reservas DHCP; reservar endereço; IP estático; endereço fixo; endereço MAC

## Teste de velocidade {#servers-speed}

O **Teste de velocidade** mede a rapidez da rede entre dois computadores que tenham ambos o Shellglow.

1. No primeiro computador, inicie o **Teste de velocidade** (com [Permitir que outros computadores se liguem](#servers-share) ligado). A porta é a 5201 se ficar vazia.
2. No segundo computador, abra o **Teste de velocidade** na página **Servidores locais**, escreva o endereço do primeiro em **Medir até outro Shellglow** e prima **Medir**.

Passados alguns segundos aparece o resultado, por exemplo 940.0 Mbit/s até 192.168.1.20, numa mensagem e na caixa em baixo. Pare o servidor no primeiro computador quando terminar.

@index: teste de velocidade; velocidade da rede; largura de banda; iperf; Mbit/s

## NTP {#servers-ntp}

O **NTP** indica aos dispositivos da rede a hora deste computador, para que os relógios estejam de acordo. É útil para dispositivos numa rede sem acesso à internet.

Há pouco a definir: a **Porta** é a 123 se ficar vazia. Configure o servidor de hora dos dispositivos com o endereço deste computador.

O **Estrato** indica a que distância este relógio está de um relógio de referência: 1 está mesmo ao lado de um (um GPS ou um relógio atómico), e cada passo a mais soma um, até 15. Um dispositivo que chega a vários servidores de hora prefere o de estrato mais baixo. Se ficar vazio, é 10: este computador apresenta-se como uma fonte de hora modesta, por isso os dispositivos que também chegam a um servidor de hora a sério preferem esse. Escolha um número mais baixo só quando o relógio deste computador é acertado por um bom servidor de hora e quer que os dispositivos o prefiram; um número fora de 1 a 15 não é aceite.

@index: servidor NTP; servidor de hora; relógio; sincronizar a hora; estrato

## Syslog {#servers-syslog}

O **Syslog** recolhe as mensagens de registo que os dispositivos enviam, como routers, switches e caixas de armazenamento.

- **Pasta**: onde as mensagens são guardadas, no ficheiro syslog.log.
- **Porta**: 514 se ficar vazia.

As mensagens aparecem na caixa em baixo à medida que chegam e são acrescentadas ao syslog.log, que é mantido com 64 MB no máximo. Configure cada dispositivo para enviar os registos para o endereço deste computador.

@index: servidor syslog; registos de dispositivos; recolha de registos; syslog.log
