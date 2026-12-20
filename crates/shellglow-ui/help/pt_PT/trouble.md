# Resolução de problemas {#trouble}

Quando algo corre mal, o Shellglow di-lo em palavras simples: no painel do terminal de uma ligação, ou numa mensagem curta no fundo da janela. As primeiras palavras dizem de que tipo de problema se trata; o que vem a seguir vem da própria ligação e diz exatamente o que aconteceu. Essa segunda parte pode aparecer em inglês.

As páginas deste capítulo explicam as mensagens que é mais provável ver e o que experimentar:

- [Erros de ligação](#trouble-connect): a ligação não abriu.
- [Quando uma sessão termina](#trouble-ended): estava aberta e depois fechou.
- [A chave do servidor mudou](#trouble-host-key).
- [O início de sessão continua a falhar](#trouble-sign-in).
- [Ficheiros e transferências](#trouble-files).
- [Uma porta de reencaminhamento está em uso](#trouble-port).
- [O Shellglow fechou inesperadamente](#trouble-crash).
- [Linux: o cofre precisa de um porta-chaves](#trouble-keyring).
- [Abrir o Shellglow pela linha de comandos](#trouble-command-line).
- [Onde o Shellglow guarda os seus dados](#trouble-data).

Se a sua organização der apoio, os contactos estão em **Definições**, **Acerca** (consulte [Acerca](#settings-about)).

@index: resolução de problemas; problemas; erros; mensagens de erro; apoio técnico

## Erros de ligação {#trouble-connect}

Uma ligação que não consegue abrir mostra uma mensagem que começa por uma destas:

- **Não foi possível ligar.** Não se chegou ao servidor, ou a ligação partiu-se enquanto estava a ser feita.
- **Falha ao iniciar sessão.** Chegou-se ao servidor, mas ele não aceitou quem é. Consulte [O início de sessão continua a falhar](#trouble-sign-in).
- **A identidade do servidor não é de confiança:** a chave do servidor não foi aceite. Consulte [A chave do servidor mudou](#trouble-host-key).
- **Não permitido.** Uma regra impede-o: muitas vezes, uma da sua organização.
- **Não resultou.** Tudo o resto; o resto da mensagem diz o quê.

#### Detalhes comuns e o que experimentar

- "did not answer on port ... It may be off, or you may need to turn on a VPN": nada respondeu em 15 segundos. Verifique o endereço e a porta no servidor, se o servidor está ligado e se precisa de uma VPN.
- Uma mensagem do sistema depois do servidor e da porta, como uma ligação recusada ou um nome desconhecido: verifique a escrita do endereço e se há um servidor SSH a correr nessa porta.
- "the server closed the connection. It may be restarting, or refusing this computer after several failed sign-ins": espere um pouco e tente de novo; se continuar a acontecer, fale com o administrador do servidor.
- "took too long to sign in": o servidor ou a rede estão muito lentos. Tente de novo.
- "this computer and the server have no ... in common": o servidor só fala algoritmos antigos. Se confiar nele, abra o editor do servidor e ligue **Permitir algoritmos antigos** (só para equipamentos antigos: são fracos). Se a sua organização não os permitir, a mensagem indica a definição que os limita.
- "the SOCKS proxy ...", "the proxy answered ...", "the proxy command didn't start": o problema está no proxy do servidor. Verifique o endereço, a porta e o início de sessão do proxy.
- "... through (um servidor de salto) ...": chegou-se ao servidor de salto, mas ele não conseguiu chegar ao servidor seguinte.
- "no X server is running": o servidor tem o reencaminhamento X11 ligado, mas não há nenhum servidor X a correr neste computador. Inicie um, ou desligue o reencaminhamento X11 nesse servidor.
- O reencaminhamento não fidedigno não pôde ser configurado, ou precisa do xauth ou de um servidor X: nada foi reencaminhado. Instale o xauth, use um servidor X com a extensão SECURITY, ou desligue **Reencaminhamento X11 não fidedigno** nesse servidor se lhe confia o ecrã e o teclado. Um único programa X11 também pode ser recusado à parte (não foi possível criar um cookie, ou o servidor X desapareceu): não abre, e os programas já ligados continuam enquanto o servidor X estiver a correr.

Uma ligação que funcionou e depois caiu é diferente: consulte [Quando uma sessão termina](#trouble-ended).

@index: não foi possível ligar; ligação recusada; tempo esgotado; VPN; proxy; servidor de salto; algoritmos antigos; nenhum algoritmo em comum

## Quando uma sessão termina {#trouble-ended}

Quando uma sessão fecha, o painel diz porquê, e o painel de um servidor tem um botão **Ligar de novo**. Premir **Enter** no painel faz o mesmo.

- **Sessão terminada: a shell no servidor terminou.** Escreveu exit ou logout, ou o comando acabou. Não há nada de errado.
- **A shell no servidor terminou com o código (um número).** A shell ou o comando acabou com um código de erro.
- **O servidor parou a shell (sinal ...).** O servidor parou-a, por exemplo porque o processo foi terminado à força.
- **O servidor fechou a ligação.** O servidor terminou a ligação inteira sem dizer porquê: pode estar a reiniciar.
- **O servidor fechou a ligação, dizendo: ...** O mesmo, com o motivo dado pelo servidor.
- **O servidor fechou esta sessão.** O servidor fechou este terminal, mas não a ligação.
- **O servidor deixou de responder, por isso a ligação expirou.** Várias verificações de manutenção da ligação ficaram sem resposta: a rede ou o servidor bloqueou.
- **A ligação perdeu-se: a rede ou o servidor deixou de estar disponível.** A rede caiu, ou o servidor foi abaixo.
- **O programa terminou.** Um terminal neste computador acabou.
- **Sessão terminada:** seguido de qualquer outro motivo.

#### Voltar a ligar sozinho

Quando uma ligação que estava a funcionar cai (e não é a shell no servidor que termina) e **Voltar a ligar automaticamente** está ligado, o painel mostra **Ligação perdida. Nova tentativa em (segundos) s** e tenta de novo. A espera duplica após cada tentativa falhada, até **Espera máxima entre novas ligações (segundos)**. Consulte [Definições de SSH](#settings-ssh). As tentativas param quando fecha o separador.

@index: sessão terminada; desligado; ligação perdida; ligação expirou; voltar a ligar; ligar de novo; código de saída

## A chave do servidor mudou {#trouble-host-key}

Cada servidor SSH tem uma chave que prova que é o mesmo servidor da última vez. O Shellglow lembra-se da chave de cada servidor em que confia e verifica-a em cada ligação.

Da primeira vez que se liga a um servidor, o Shellglow pergunta **Confiar em (servidor)?** com a impressão digital dele. Se puder, compare-a com a que o administrador do servidor lhe der.

Se um servidor conhecido mostrar uma chave diferente, aparece antes um aviso: **A chave de (servidor) mudou**, com "Alguém pode estar a fazer-se passar por este servidor, ou foi reinstalado. Continue só se souber porquê." Mostra o tipo de chave e a impressão digital que **Era** e a que é **Agora**. Pode escolher:

- **Cancelar**: não ligar. O painel diz então **A identidade do servidor não é de confiança: its key has changed**, com a nova impressão digital.
- **Só desta vez**: ligar agora sem guardar a chave nova.
- **Confiar**: guardar a chave nova a partir de agora.

Só confie numa chave que mudou quando souber porque mudou, por exemplo porque o servidor foi reinstalado ou substituído. Se não souber, pergunte primeiro ao administrador.

As chaves que o Shellglow guarda estão em **Servidores conhecidos** na página **Chaves**, onde **Esquecer** remove uma (consulte [Chaves](#keys)). A definição **Chaves de servidor desconhecidas** decide o que acontece com servidores nunca vistos; com **Só servidores conhecidos**, um servidor novo é recusado com "its key is not known". Uma chave que mudou nunca é aceite sem perguntar.

@index: chave do servidor mudou; impressão digital; servidores conhecidos; confiar no servidor; ataque intermédio; identidade do servidor

## O início de sessão continua a falhar {#trouble-sign-in}

Quando um servidor não o deixa entrar, a mensagem indica o servidor e o utilizador e depois diz o que não funcionou e o que fazer, por exemplo "web1 não aceitou o início de sessão de admin. A sua chave SSH não funcionou e o servidor não permite palavras-passe. Verifique o nome de utilizador ou adicione a sua chave ao servidor.":

- **A sua chave SSH**: a chave escolhida no servidor. Se fechou o pedido da frase-passe, a mensagem diz que a chave não foi experimentada.
- **As chaves do seu agente SSH**: as chaves que o agente SSH do seu sistema guarda.
- **O servidor não permite palavras-passe**: só aceita chaves, por isso o Shellglow não pediu uma palavra-passe.
- **As perguntas do servidor**: o que o servidor perguntou, como um código de utilização única.
- **O servidor aceitou parte do início de sessão, mas pede mais**: quer duas formas de iniciar sessão, e o Shellglow não conseguiu dar a segunda.

O que experimentar:

- Verifique o nome de utilizador no servidor. Quando a palavra-passe está errada, o Shellglow volta a pedi-la com "Não funcionou. Verifique o nome de utilizador e a palavra-passe."
- No servidor, verifique se a conta pode usar SSH. Alguns sistemas, como o OPNsense, recusam uma conta sem shell de início de sessão ou fora de um grupo permitido, mesmo com a chave certa.
- Numa chave com frase-passe, "the passphrase is wrong, or the key is damaged" significa que a frase-passe não a abriu.
- Uma palavra-passe guardada no cofre ou lida de um gestor de palavras-passe pode estar desatualizada: altere-a no editor do servidor.
- Os servidores desligam ao fim de algumas tentativas falhadas. Se depois vir "the server closed the connection", espere antes de tentar de novo.
- "(servidor) keeps asking": o servidor fez pergunta atrás de pergunta sem acabar; fale com o administrador.

Consulte [Adicionar e editar um servidor](#hosts-add) e [Chaves](#keys).

@index: falha ao iniciar sessão; autenticação falhada; palavra-passe errada; frase-passe; chave SSH; agente; permissão negada

## Ficheiros e transferências {#trouble-files}

As transferências aparecem na lista por baixo do explorador de ficheiros. Cada uma pode ser posta em pausa com **Pausar**, continuada com **Retomar**, repetida com **Tentar de novo** quando falhou, e parada ou limpa com **Parar ou limpar**. **Tentar de novo** mantém os ficheiros já terminados e continua os que estavam a meio.

Mensagens comuns:

- **Não permitido. the server doesn't let you do that**: o seu utilizador não tem permissão nesse sítio do servidor. Escolha outra pasta, ou fale com o administrador do servidor.
- **Não resultou. not found: there is no such file or folder**: foi movido ou apagado entretanto. Prima atualizar.
- **Não foi possível ligar. the connection was lost during the download** (ou upload): a ligação caiu. Use **Tentar de novo** quando voltar.
- "the file has changed meanwhile": um ficheiro a meio não pode ser continuado porque o original mudou. Comece-o de novo.
- "it isn't certain where that path leads": o Shellglow recusou um caminho cujo destino real no servidor não conseguiu verificar.

Se o Shellglow perguntar antes de substituir ficheiros, é a definição **Confirmar antes de substituir**; os ficheiros ocultos só aparecem com **Mostrar ficheiros ocultos**. Consulte [Definições de transferência de ficheiros](#settings-file-transfer) e [Ficheiros](#files).

@index: transferência falhada; enviar; transferir; permissão negada; repetir transferência; ficheiro não encontrado

## Uma porta de reencaminhamento está em uso {#trouble-port}

Um reencaminhamento escuta numa porta deste computador (ou do servidor, num reencaminhamento remoto). Só um programa de cada vez pode escutar numa porta, por isso iniciar um reencaminhamento pode falhar com:

- **Não foi possível ligar. can't listen on (endereço): port (número) is already in use by another program**: outro programa, ou outro reencaminhamento, já usa essa porta. Escolha outra porta, ou pare o outro programa.
- "the system or another program keeps port (número) for itself": no Windows, alguns intervalos de portas estão reservados pelo sistema. Escolha outra porta.
- "only the system may listen on ports below 1024": no Linux e no macOS, as portas abaixo de 1024 precisam de autorização. No Linux, a mensagem dá o comando exato para a dar; caso contrário, escolha uma porta acima de 1023.
- "(endereço) isn't an address of this computer": o endereço de escuta não pertence a este computador.
- **Não permitido. the server won't listen on port (número)**: num reencaminhamento remoto, o servidor recusou, talvez porque a porta está em uso lá ou as definições dele o proíbem.
- **Não permitido. forwards listen only on localhost until Allow forwards reachable from the network is turned on in Settings**: por predefinição, um reencaminhamento só escuta neste computador (ou no servidor, num reencaminhamento remoto). Deixe o endereço vazio, ou ative **Permitir reencaminhamentos acessíveis pela rede** em [Definições de reencaminhamento de portas](#settings-port-forwarding).
- **Não permitido. your organisation only allows forwards on this computer's own address**: consulte **Permitir reencaminhamentos acessíveis pela rede** em [Definições de reencaminhamento de portas](#settings-port-forwarding).

As mesmas mensagens "can't listen" podem aparecer ao iniciar um servidor local. Consulte [Reencaminhamento de portas](#forwards).

@index: porta em uso; endereço já em uso; reencaminhamento falhou; escutar; portas reservadas; portas abaixo de 1024

## O Shellglow fechou inesperadamente {#trouble-crash}

Se alguma vez o Shellglow fechar sozinho por causa de um erro, escreve primeiro um relatório de falha neste computador. Nada é enviado para lado nenhum.

Da vez seguinte que arranca, uma mensagem diz **O Shellglow fechou inesperadamente da última vez. Foi guardado um relatório.** com um botão **Abrir pasta** que abre a pasta dos relatórios.

Cada relatório é um ficheiro de texto com o nome da hora em que aconteceu. Contém:

- a versão do Shellglow, o sistema e o tipo de compilação;
- o que correu mal e em que parte do programa;
- as últimas linhas que o Shellglow anotou antes do erro.

As palavras-passe e outros segredos são retirados antes de qualquer coisa ser escrita. São guardados os dez relatórios mais recentes; os mais antigos são apagados.

Se o problema voltar, o relatório ajuda quem o corrigir: entregue-o ao seu apoio técnico, ou anexe-o a um relato na página GitHub do projeto depois de o ler. Quando um erro só faz parar uma tarefa, e não a janela, o relatório é escrito na mesma, mas não aparece nenhuma mensagem.

Os relatórios estão na pasta **crashes** da pasta de dados do Shellglow (consulte [Onde o Shellglow guarda os seus dados](#trouble-data)).

@index: falha; relatório de falha; fechou inesperadamente; abrir pasta; relatar erro

## Linux: o cofre precisa de um porta-chaves {#trouble-keyring}

No Linux, o cofre fica associado à sua conta para que o ficheiro não sirva de nada noutra conta ou noutro computador. Para isso, o Shellglow usa as credenciais do próprio systemd (systemd 256 ou mais recente) quando existem e, caso contrário, o porta-chaves do seu ambiente de trabalho através do Secret Service: **GNOME Keyring**, **KWallet** ou **KeePassXC** (com o Secret Service ativado).

Mensagens que pode ver:

- **Este computador não tem forma de associar o cofre à sua conta. Instale o GNOME Keyring, o KWallet ou o KeePassXC (com o Secret Service ativado) e tente de novo.** Aparece quando configura um cofre e nenhum dos dois está disponível. Instalações mínimas e alguns gestores de janelas em mosaico não têm porta-chaves: instale um destes, confirme que está a funcionar e configure o cofre de novo.
- **O porta-chaves da sua conta está bloqueado ou não está a funcionar.** Desbloqueie o porta-chaves (muitas vezes, ao iniciar sessão no ambiente de trabalho) e tente de novo.
- Ao arrancar, no ecrã de bloqueio: **Ainda não é possível verificar o cofre: o porta-chaves da sua conta pode estar bloqueado.** Desbloqueie o porta-chaves e escreva a palavra-passe mestra para tentar de novo. Se o cofre ainda não foi aberto nesta execução, **Continuar sem palavras-passe guardadas** deixa-o usar o Shellglow sem ele por agora.

Sem cofre, o Shellglow funciona na mesma, mas as palavras-passe que escreve não são guardadas. Se a sua organização tiver desligado a associação do cofre à sua conta, aparece antes **Este cofre não está associado à sua conta**. Consulte [O cofre](#vault).

@index: Linux; porta-chaves; Secret Service; GNOME Keyring; KWallet; KeePassXC; systemd-creds; não é possível verificar o cofre

## Um Shellglow de cada vez {#trouble-one}

Cada conta executa um só Shellglow. Se o iniciar outra vez, a janela aberta passa para a frente, mesmo a partir da área de notificação. O que pediu, como um anfitrião, um script ou uma pasta, abre nessa janela; enquanto estiver bloqueada, o pedido espera que a desbloqueie. No macOS, abrir o Shellglow outra vez ainda não traz de volta uma janela deixada na barra de menus: escolha **Mostrar o Shellglow** no menu do ícone do Shellglow na barra de menus.

Por vezes isso não é possível, e o Shellglow diz porquê:

- **O Shellglow já está aberto com outra pasta de dados.** Iniciou-o com outro **--profile**. Feche primeiro o que está aberto.
- **O Shellglow já está aberto noutra sessão iniciada com esta conta.** Está aberto noutro ambiente de trabalho, por exemplo através do Ambiente de Trabalho Remoto. Feche-o lá.
- **O Shellglow já está aberto como administrador.** Os programas sem esses direitos não lhe podem enviar nada. Use a janela dele, ou feche-o e inicie-o normalmente.
- **O Shellglow já está aberto, mas não responde.** Pode ainda estar a fechar. Aguarde um momento; se continuar assim, termine o Shellglow no gestor de tarefas do sistema.

Se uma mensagem disser que **O Shellglow foi atualizado, mas esta janela ainda é a versão anterior**, feche o Shellglow e abra-o novamente.

@index: uma janela; segunda janela; já aberto; já em execução; iniciar duas vezes; instância única

## Abrir o Shellglow pela linha de comandos {#trouble-command-line}

O Shellglow aceita opções quando o abre a partir de um terminal, de um atalho ou de um script. Se já estiver aberto, é a janela aberta que faz o que foi pedido. **shellglow --help** mostra esta lista no terminal.

Ligar ou abrir um ficheiro:

- **shellglow ssh user@host -p 2222**: liga-se. Também **sftp**, **ftp**, **telnet**, **rlogin**, **mosh**, **vnc**, **rdp** e **serial**.
- **shellglow ssh://user@host:2222**: o mesmo, escrito como ligação.
- **shellglow** e um script guardado: executa o script.
- **shellglow** e um ficheiro **.shellglow**: importa o servidor partilhado.

O que fazer, uma coisa de cada vez:

- **--open** e o nome de um servidor: abre um servidor guardado.
- **--connect** e um endereço: liga-se sem guardar um servidor.
- **--exec** e um comando: executa-o num separador local.
- **--new-tab** e um comando: abre um separador que o executa.
- **--open-folder** e uma pasta: abre aí um separador local.
- **--run-macro** e um nome: reproduz uma macro.
- **--edit** e um ficheiro: edita-o.
- **--view** e uma imagem: mostra-a.
- **--compare-files** e dois ficheiros: compara-os.
- **--compare-folders** e duas pastas: compara-as.
- **--import** e um ficheiro: importa servidores.
- **--export** e um ficheiro: exporta servidores.
- **--help** e **--version**: mostram esta lista ou a versão.

Opções que servem com qualquer uma:

- **--profile** e uma pasta: guarda tudo nessa pasta. Consulte [Onde o Shellglow guarda os seus dados](#trouble-data).
- **--hidden**: arranca sem mostrar a janela.
- **--dpi** e um número de 96 a 240: a densidade de ecrã a usar.
- **--screenshot** e um ficheiro .png: guarda uma imagem da janela, com servidores inventados, e sai.
- **--startup-probe**: mostra quanto tempo demorou a arrancar e sai.

Ponha entre aspas os nomes, comandos e pastas que tenham espaços: **shellglow --open "Web server"**.

@index: linha de comandos; opções; parâmetros; atalho; --open; --connect; --exec; --hidden; --import; --export; --run-macro; --profile

## Onde o Shellglow guarda os seus dados {#trouble-data}

O Shellglow guarda tudo neste computador, na sua pasta de dados (também chamada perfil):

- Windows: **%APPDATA%\Shellglow**
- Linux: **~/.config/Shellglow** (ou a pasta Shellglow em **$XDG_CONFIG_HOME**, quando está definida)
- macOS: **~/Library/Application Support/Shellglow**

Uma cópia portátil usa uma pasta chamada **Shellglow-Data** ao lado do programa, quando essa pasta existe. A variável de ambiente **SHELLGLOW_PROFILE**, ou a opção de linha de comandos **--profile**, indica ao Shellglow outra pasta.

Lá dentro:

- **shellglow.db** (um perfil anterior à mudança de nome do programa mantém **shellyard.db**): os seus servidores, grupos, excertos, definições, histórico e chaves de servidores conhecidos.
- **logs**: os registos de sessões e, a menos que tenha escolhido outra **Pasta dos registos do terminal**, os registos do terminal.
- **crashes**: os relatórios de falha.
- **audit.jsonl**: o registo do que os programas de IA fizeram (consulte [O registo da IA](#ai-record)). Nunca é encurtado nem apagado sozinho; para começar um novo, feche o Shellglow e apague o ficheiro.
- **transfers**: a fila de transferências e as transferências terminadas, durante o tempo indicado nas definições. **transfer-audit.jsonl**, ao lado, só existe se o utilizador ou a sua organização tiver ligado o registo de transferências.
- **editing**: cópias de ficheiros de servidores enquanto os edita.
- **assets**: as imagens e a lista de servidores da sua organização, se as tiver.

As palavras-passe e as chaves nunca ficam lá em texto simples. Estão no ficheiro cifrado do cofre, **vault.sgv**, que fica sempre na pasta da sua própria conta: **%APPDATA%\Shellglow** no Windows, **~/.local/share/shellglow** no Linux (ou a pasta shellglow em **$XDG_DATA_HOME**; uma pasta fora da sua pasta pessoal é ignorada). Uma cópia portátil não leva o cofre.

No macOS, o ficheiro do cofre também fica em **~/Library/Application Support/Shellglow**.

As políticas definidas pela sua organização ficam noutro sítio (consulte [Políticas](#policies)).

@index: pasta de dados; perfil; APPDATA; portátil; cópia de segurança; SHELLGLOW_PROFILE; ficheiro do cofre; onde estão as definições
