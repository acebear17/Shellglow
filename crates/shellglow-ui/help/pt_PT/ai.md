# Acesso de IA {#ai}

O acesso de IA permite que um programa de IA, como o Claude Code, o Claude Desktop, o Codex, o Cursor ou o VS Code, trabalhe com os seus servidores através do Shellglow. Está desligado até o ligar, e o controlo é sempre seu: nada é permitido até criar uma regra, e pode parar tudo de uma vez.

Abra a página **Acesso de IA** na barra da esquerda. Quando está ligado, a barra diz **Acesso de IA: ligado**, com o número de perguntas à sua espera.

#### O que um programa de IA pode fazer

Com a sua autorização, um programa de IA pode:

- listar os seus servidores e as sessões abertas, e ler o que um terminal mostra;
- executar um comando, escrever numa sessão ou executar um excerto;
- abrir e fechar sessões, e iniciar ou parar reencaminhamentos de portas;
- listar, ler, escrever, enviar, buscar e apagar ficheiros num servidor.

Estas ações são de três tipos: ferramentas que só veem, ferramentas que agem (comandos, escrita, sessões, reencaminhamentos) e ferramentas que movem ou apagam ficheiros. Um separador que um programa de IA usou fica marcado com **Usado por** e o nome do programa.

#### Três coisas que define

São três coisas separadas, e nenhuma altera outra:

- As [regras](#ai-rules) dizem o que um programa de IA pode fazer: em que servidores, com que ferramentas, que comandos e que ficheiros.
- Um [perfil](#ai-profile) diz quantas vezes lhe é perguntado dentro dessas regras. Nunca permite nada que as regras não permitam.
- [Onde trabalham os programas de IA](#ai-where) diz o que vê disso: um separador que pode acompanhar, ou apenas o registo.

O programa de IA planeia o que fazer. O Shellglow decide se cada passo pode acontecer, pergunta-lhe quando deve e deixa-o escrito. Isto não é o Assistente IA, que só sugere o que escrever: consulte [Assistente IA](#settings-assist).

#### O que nunca pode fazer

- Ler as suas palavras-passe, chaves ou qualquer coisa do [cofre](#vault). Um pedido que nomeie um segredo guardado é recusado e, ao terceiro pedido desses, o acesso de IA desliga-se sozinho.
- Ler chaves privadas, gestores de palavras-passe e segredos do sistema num servidor: **Chaves privadas, gestores de palavras-passe e segredos do sistema são sempre recusados.**
- Fazer o que quer que seja enquanto o Shellglow está bloqueado.

Ligue o acesso de IA com **Ligar** no topo da página e depois [ligue um programa](#ai-connect) e [dê-lhe regras](#ai-rules).

@index: acesso de IA; programas de IA; MCP; assistentes; o que a IA pode fazer; Claude; Ligar; três coisas que define

## Ligar um programa de IA {#ai-connect}

1. Na página **Acesso de IA**, prima **Adicionar um programa de IA**.
2. Em **Encontrado neste computador**, prima **Ligar** ao lado do programa. O Shellglow inscreve-se nas definições desse programa.
3. Deixe o programa carregar o Shellglow, como o Shellglow lhe indica a seguir.

O que cada programa precisa antes de carregar o Shellglow:

- O **Claude Desktop** e o **LM Studio** precisam de ser reiniciados: feche-os completamente e abra-os de novo. Fechar a janela não chega nos programas que ficam na área de notificação, como o Claude Desktop: feche-o também a partir daí. No macOS, é a barra de menus.
- O **Cursor**, o **Windsurf** e o **VS Code** precisam de recarregar a janela (no VS Code, o comando **Developer: Reload Window**), ou de a fechar e abrir de novo.
- O **Claude Code**, o **Codex** e o **Gemini CLI** precisam de uma sessão nova: uma que já esteja a correr não vê o Shellglow.

O Shellglow encontra o Claude Code, o Claude Desktop, o Codex, o Cursor, o Gemini CLI, o LM Studio, o VS Code e o Windsurf. Para qualquer outro programa, use **Outro programa**: **Copiar comando** copia o comando que ele deve executar, para colar nas definições desse programa.

Os programas que ligou aparecem em **Programas de IA**, cada um com o ponto em que está:

- **Configurado, ainda não ligado**: o Shellglow está nas definições dele, mas ainda não entrou desde que o Shellglow arrancou. Reinicie o programa, recarregue a janela ou comece uma sessão nova, como a linha indica.
- **Ligado**: entrou e pode usar o Shellglow.

A página acompanha enquanto está aberta: um programa que entra passa a **Ligado** de imediato, e as entradas novas aparecem no **Registo de auditoria da IA**, sem ter de sair da página e voltar.

O Claude Code, o Codex e o Gemini CLI são encontrados pela pasta de definições ou pelo próprio programa: no PATH, onde o npm e as suas próprias instalações põem os programas, ou (Codex) dentro da aplicação Codex da Microsoft Store. O Assistente IA encontra-os da mesma forma.

**Desligar** retira o Shellglow das definições desse programa; a chave antiga deixa então de abrir o que quer que seja.

Ligar um programa que já está ligado dá-lhe uma chave nova. Se anular isso enquanto está a ser feito, o programa continua ligado, mas com a chave nova: o Shellglow diz **Continua ligado, com uma chave nova**.

#### Uma chave para cada programa

**Cada programa recebe uma chave própria, para poder ter regras próprias.** O Shellglow guarda apenas uma impressão digital da chave. Um programa configurado à mão, sem chave, recebe apenas as regras criadas para **Todos os programas de IA**.

Só os programas que correm com a sua conta neste computador conseguem chegar ao Shellglow: no Windows, no Linux e no macOS, as outras contas do mesmo computador são recusadas pelo próprio sistema.

Os assistentes que usa num navegador ligam-se de outra forma: consulte [Assistentes na web](#ai-web).

@index: ligar um programa de IA; Adicionar um programa de IA; Claude Code; Claude Desktop; Cursor; VS Code; Codex; Desligar

## Perguntas de aprovação {#ai-approvals}

Quando um programa de IA quer fazer algo sobre o qual as suas regras dizem para perguntar, aparece uma pergunta em **À sua espera** na página **Acesso de IA**. Se estiver noutra página, uma faixa mostra-a aí, com **Abrir Acesso de IA**. Se o Shellglow não estiver à frente, o sistema mostra uma notificação (desligue-a com **Avisar quando um programa de IA está à espera** em **Definições**, **Acesso de IA**). A notificação indica o programa de IA, pelo nome que o Shellglow lhe conhece pela chave (nunca um nome que o programa dê a si próprio; **Um programa de IA** quando o Shellglow não o sabe), e o servidor, tal como está guardado no Shellglow, mas nunca o que quer executar. Nunca responde a nada: apenas traz o Shellglow para a frente.

Cada pergunta diz quem pede e onde (por exemplo **Claude Code quer fazer isto em web-1**), porque é feita, e mostra o comando inteiro, por mais longo que seja. Quem pede é o nome pelo qual o Shellglow conhece o programa, pela chave dele; se o programa se chamar a si próprio outra coisa, isso vem a seguir, como em **Claude Code (diz: …)**, e o registo de atividade escreve-o entre aspas, como em Claude Code ("…"), cortado a 64 caracteres. Quando o servidor já não está guardado, não é nomeado nenhum. Leia-o e depois:

- **Não** recusa.
- **Permitir uma vez** permite desta vez.
- **Permitir sempre**, oferecido só para um comando completo num servidor guardado, permite **este comando exato, neste servidor, a partir deste programa, daqui em diante**. Um comando que difira num só carácter volta a ser perguntado.

Quando a lista de perguntas muda, os botões esperam um momento antes de poderem ser premidos, para não permitir algo por engano.

Quantas vezes surge uma pergunta depende do [perfil](#ai-profile). Uma pergunta também pode querer saber onde um comando deve ser mostrado: consulte [Onde trabalham os programas de IA](#ai-where).

#### Sempre permitidos

Os comandos que permitiu de vez aparecem em **Sempre permitidos** na mesma página, cada um com **Retirar**.

As perguntas com mais de 16 KB ou 400 linhas são recusadas sem perguntar, porque ninguém as consegue verificar.

@index: aprovação; À sua espera; Permitir uma vez; Permitir sempre; Sempre permitidos; Retirar; notificação; perguntas

## Regras {#ai-rules}

As regras dizem o que os programas de IA podem fazer. Estão na página **Acesso de IA**, em **O que os programas de IA podem fazer**. Enquanto não houver nenhuma, nada é partilhado.

Para adicionar uma regra, escolha:

- **Onde**: **Todos os servidores**, um grupo (e os grupos dentro dele) ou um servidor.
- **Quanto**: **Só ver** (nada é alterado), **Perguntar-me sempre** (cada alteração é perguntada), **Perguntar uma vez por sessão** (pergunta uma vez e depois o mesmo programa pode usar a mesma ferramenta nesse servidor até a sessão fechar ou o Shellglow sair) ou **Permitir**.
- **Para**: **Todos os programas de IA**, ou um programa.

Depois prima **Adicionar**. Remova uma regra com o botão do caixote do lixo.

Ganha a regra mais próxima: a de um servidor vem antes da do seu grupo, e a de um grupo antes de **Todos os servidores**. No mesmo sítio, uma regra para um programa vem antes de uma para todos os programas. Algumas coisas são sempre perguntadas, seja qual for a regra: programas iniciados fora das pastas do sistema e comandos que leem pastas inteiras.

#### Limites nas Definições

**Definições**, **Acesso de IA** tem limites que valem acima de todas as regras:

- **Permissão máxima de IA**: o máximo que uma regra pode dar. Começa em **Perguntar sempre**, por isso uma regra definida como **Permitir** continua a ser perguntada até a subir.
- **Programas de IA permitidos**, **Servidores a que a IA pode chegar**, **Ferramentas de IA permitidas** e **Tipos de ferramentas de IA permitidas**. Um programa que a sua organização exclui não é oferecido em **Adicionar um programa de IA**, e as suas chamadas são recusadas.
- **Comandos que a IA nunca pode executar**: um asterisco representa qualquer texto. Um comando é verificado inteiro e parte a parte, para não poder ser escondido dentro de outro.
- **Pastas deste computador de onde a IA pode enviar e para onde pode buscar**: vazio quer dizer nenhuma.
- **Desligar o acesso de IA ao fim de (minutos)**: o acesso de IA desliga-se sozinho ao fim deste tempo.

A sua organização só pode tornar estes limites mais rigorosos.

O que um programa faz sem lhe ser perguntado tem limites próprios: consulte [Limites e pausa](#ai-limits).

@index: regras; O que os programas de IA podem fazer; Só ver; Perguntar-me sempre; Perguntar uma vez por sessão; Permissão máxima de IA; Comandos que a IA nunca pode executar; expiração

## Perfis: quantas vezes lhe é perguntado {#ai-profile}

Um perfil diz quantas vezes o Shellglow lhe pergunta antes de um programa de IA alterar alguma coisa. Funciona dentro das suas regras: nunca dá a um programa um servidor, uma ferramenta, um comando ou um ficheiro que as suas regras não lhe deem. As ferramentas que só veem não são afetadas, e o que é sempre recusado ou sempre perguntado continua a sê-lo.

Escolha o perfil em **Definições**, **Acesso de IA**, em **Quanto os programas de IA fazem sozinhos**:

- **Assistido**: Revê e aprova as ações antes de a IA fazer alterações. Cada alteração que as suas regras permitem é perguntada. Um sim que deu antes não volta a ser usado, nem **Permitir sempre** nem um sim para a sessão. Ambos ficam guardados e voltam a contar com outro perfil.
- **Semiautónomo**: A IA pode executar sozinha ações de rotina aprovadas e pergunta antes de fazer o que esteja fora dessas permissões. Os comandos que permitiu sempre, e um sim dado para a sessão, voltam a ser usados. Uma regra definida como **Permitir** conta como **Perguntar uma vez por sessão**.
- **Totalmente autónomo**: A IA pode agir sozinha dentro das suas permissões e dos limites de segurança configurados. As regras contam tal como estão escritas. Os [limites](#ai-limits) dizem quanto um programa pode fazer antes de ficar em pausa.

Um exemplo: o Claude Code tem uma regra definida como **Permitir** em web-01, e a **Permissão máxima de IA** é **Permitir**. Com **Assistido**, cada comando é perguntado. Com **Semiautónomo**, a primeira utilização de uma ferramenta nesse servidor é perguntada, e as seguintes nessa sessão não. Com **Totalmente autónomo**, nenhuma é perguntada. Se a **Permissão máxima de IA** ficar em **Perguntar sempre**, a regra conta como **Perguntar-me sempre** com os três perfis.

Antes de **Totalmente autónomo** ser escolhido, o Shellglow pergunta e mostra o que passaria a avançar sem perguntar, o que continuaria a ser perguntado, o que continua recusado, e os limites. Onde uma regra sua é para um só servidor, grupo ou programa, diz o que o perfil dá aí. O primeiro perfil que escolher é perguntado da mesma forma, seja qual for.

A mesma página resume, em **Permissões**, o que cada programa de IA pode fazer em cada servidor. Enquanto o acesso de IA está desligado, esse resumo e a pergunta acima continuam a dizer o que as suas regras dão, e dizem primeiro que está desligado. Onde **Servidores a que a IA pode chegar** ou **Programas de IA permitidos** nomeia só alguns, dizem que as linhas contam apenas para esses.

#### O perfil que conta

Para um programa num servidor, conta o perfil que escolheu, com três exceções:

- Uma regra que abranja esse servidor e esse programa pode indicar um perfil próprio. Conta então o mais baixo dos dois, mesmo quando uma regra mais próxima não indica nenhum.
- Elevou-o durante algum tempo (ver abaixo).
- A sua organização pode definir o perfil mais alto. Nada passa acima dele.

Um terminal que um programa de IA tem mostra, em baixo, que perfil conta aí. A pergunta feita antes de partilhar um terminal também o mostra.

#### Elevar um perfil durante algum tempo

**Elevar durante algum tempo…** dá a um programa um perfil mais alto num servidor guardado, durante alguns minutos. O tempo mais longo é o de **Elevar um perfil no máximo durante (minutos)** em **Definições**, **Acesso de IA**: 15 minutos de início, e nunca mais de 60.

- Continua a não dar nada que as suas regras não deem, e nunca passa acima do perfil mais alto da sua organização. Onde as suas regras não dão ao programa nada para alterar nesse servidor, não há nada para elevar, e o Shellglow diz isso.
- Elevar de novo para o mesmo programa e o mesmo servidor substitui a elevação anterior.
- Termina sozinha quando o tempo acaba. Termina também quando prime **Terminar já**, quando o Shellglow é bloqueado, com **Parar tudo já**, quando o acesso de IA é desligado ou ligado, quando o programa é desligado ou ligado de novo com uma chave nova, quando as suas regras deixam de dar ao programa algo para alterar nesse servidor, quando o servidor é eliminado, e quando o Shellglow é fechado.
- **Terminar já** interrompe também os pedidos que só avançaram por causa dela.

A sua organização pode proibir a elevação.

#### Se já usava o acesso de IA

Se já usava o acesso de IA antes de haver perfis, nada muda sozinho. As suas regras contam como contavam: sem perfil, sem limites, e com os comandos a correr fora da vista (**Gestão das sessões de IA** fica em **Em segundo plano**). O Shellglow di-lo até escolher um perfil. Assim que escolhe um perfil, tudo conta como para qualquer pessoa: o perfil e os [limites](#ai-limits) com os valores das **Definições**. Até lá, um limite só conta quando o define. O que a sua organização limita conta sempre. Escolher um perfil acaba com isto de vez, por isso o Shellglow pergunta antes da primeira escolha: pode mudar de perfil mais tarde, mas não voltar a ficar sem nenhum.

Uma coisa vale para todos, mesmo que já usasse o acesso de IA: um programa de IA só escreve num terminal que abriu depois de o [partilhar](#ai-share).

Se começar a usar o acesso de IA agora, começa com **Assistido**, os limites nos valores predefinidos e os comandos mostrados num separador.

@index: perfil; autonomia; Assistido; Semiautónomo; Totalmente autónomo; Quanto os programas de IA fazem sozinhos; Elevar durante algum tempo; Terminar já; menos perguntas

## Limites e pausa {#ai-limits}

Os limites definem quanto um programa de IA faz sem si. Só contam as alterações sobre as quais não lhe foi perguntado: uma alteração a que disse que sim não é contada. Ver nunca é contado, limitado nem posto em pausa.

Cada programa é contado à parte, enquanto o Shellglow estiver a correr. Os programas configurados à mão, sem chave, são contados em conjunto.

Os limites estão em **Definições**, **Acesso de IA**, em **Limites**. Prima **Alterar…** ao lado de **Limites para trabalhar sozinho** para os ver e definir:

- **Tempo que um programa de IA pode trabalhar sozinho (minutos)**: 15 de início. Começa com a primeira alteração sobre a qual não lhe foi perguntado. Quando acaba, o programa fica em pausa na alteração seguinte desse género.
- **Alterações que um programa de IA pode fazer nesse tempo**: 50 de início. Depois dessas, o programa fica em pausa na seguinte.
- **Alterações que um programa de IA pode fazer num minuto**: 20 de início. As que passarem disso são recusadas até o minuto voltar a ter espaço. O programa não fica em pausa.
- **Alterações falhadas seguidas até um programa de IA ser posto em pausa**: 3 de início. Conta uma alteração que não pôde ser feita. Um comando que correu e devolveu um erro não conta. Também não conta um programa a quem foi dito para tentar de novo daí a pouco, por exemplo enquanto o terminal dele ainda está a ligar: isso não gasta nada.
- **Servidores que um programa de IA pode alterar ao mesmo tempo**: 1 de início. Enquanto altera algo nesse número de servidores, uma alteração noutro servidor é recusada. Para este limite, as alterações a que disse que sim também contam. Um terminal neste computador não está em nenhum servidor: escrever nele nunca é recusado por este limite, e não ocupa o lugar de nenhum servidor.

A sua organização só pode tornar estes limites mais rigorosos.

#### Em pausa

Um programa em pausa não pode alterar nada: cada alteração é recusada antes de lhe ser perguntada, e o programa fica a saber porquê. Pode continuar a ver. O que já iniciou num servidor continua lá.

Um programa fica em pausa quando atinge um limite, quando prime **Pausar**, ou quando prime **Parar** para ele num servidor. Fica em pausa até premir **Retomar**, mesmo depois de fechar e abrir o Shellglow. **Retomar** não é possível enquanto o acesso de IA está desligado ou o Shellglow está bloqueado.

Depois de **Retomar**, a alteração seguinte do programa é avaliada pelas suas regras tal como estiverem nesse momento, e o tempo e a contagem recomeçam do zero. As contagens também recomeçam quando o Shellglow volta a abrir; uma pausa não termina dessa forma.

@index: limites; em pausa; Pausar; Retomar; tempo que um programa de IA pode trabalhar sozinho; alterações num minuto; alterações falhadas; servidores ao mesmo tempo

## Onde trabalham os programas de IA {#ai-where}

**Gestão das sessões de IA**, em **Definições**, **Acesso de IA**, pergunta **Onde devem trabalhar os agentes de IA?** A sua escolha decide o que vê quando um programa de IA executa um comando ou um excerto. Não altera o que o programa pode fazer: todas as verificações são feitas primeiro, seja onde for que o comando é mostrado, e os limites contam da mesma forma.

- **Em segundo plano**: não abre nenhum separador. O comando fica no [registo](#ai-record).
- **Terminal dedicado** (a predefinição): o que o comando escreve aparece, à medida que chega, num separador com o nome do servidor e do programa, como **web-01 · Claude Code**.
- **Perguntar-me**: uma pergunta quer saber onde o comando deve trabalhar, num separador ou em segundo plano. Quando o comando já é perguntado de qualquer forma, é a mesma pergunta. A resposta pode ficar guardada para esse programa nesse servidor, e ser retirada mais tarde em **Opções dos terminais de IA**, **Respostas guardadas**, na mesma página. Uma resposta guardada só conta enquanto **Perguntar-me** estiver escolhido. Desaparece quando o programa é desligado ou o servidor é eliminado.

A sua organização pode retirar formas de trabalhar, por exemplo para que todos os comandos sejam mostrados.

#### Uma vista não é um terminal

O separador que mostra os comandos de um programa de IA é uma vista. Mostra; não é uma shell.

- Não se pode escrever nela, e não tem linha de comandos.
- Cada comando corre uma vez, sozinho, e o programa de IA recebe a mesma resposta que receberia sem nada ser mostrado: a saída, a saída de erros e o código de saída. Nada passa de um comando para o seguinte.
- Mostra o texto e as cores que o servidor enviou. Um título ou algo semelhante que um comando começa e nunca termina acaba no fim da sua linha, e o texto marcado como oculto é mostrado: nenhum dos dois esconde o que o comando escreve. As linhas do próprio Shellglow, que dizem que programa executa o quê e como terminou, são mais esbatidas e ficam separadas. Um comando pode escrever texto parecido com elas: o que realmente correu, e como terminou, está no [registo](#ai-record).
- O que vê é o que o servidor enviou. Na cópia do programa de IA, tudo o que pareça um segredo é substituído, como sempre.
- Não pode ser partilhada nem assumida. Um programa de IA não a encontra entre as sessões abertas.
- Um comando que devia ser mostrado e não pode ser não é executado.

Com **Voltar a usar o mesmo terminal de IA** ligado, um programa mantém uma vista por servidor; pode ter oito no máximo. Para um nono servidor, a vista que está há mais tempo sem atividade fecha para dar lugar. Com **Manter as vistas de IA abertas depois** desligado, uma vista fecha cinco minutos depois de o último comando terminar.

#### Um terminal próprio do programa

Quando um programa de IA abre uma sessão, recebe um terminal verdadeiro num separador próprio, seja qual for a escolha acima. O programa escreve lá; do seu lado, pode acompanhá-lo e [assumir o controlo](#ai-step-in). Um programa pode ter oito no máximo. Com **Voltar a usar o mesmo terminal de IA** ligado, recebe o que já tem nesse servidor. Se os registos de sessão estiverem ligados, esse terminal é gravado como qualquer outro: consulte [Registos de sessão](#logs).

Com **Perguntar-me**, a pergunta sobre uma sessão nova oferece também os terminais que tem abertos nesse servidor e que podem ser [partilhados](#ai-share). Cada um é oferecido como **Partilhar o meu terminal “…” com ele**: escolher um partilha-o. O programa lê o que esse terminal mostra, e só ele escreve lá; para voltar a escrever, assuma o controlo. Dois terminais com o mesmo nome dizem também em que separador estão. Um terminal escolhido assim nunca fica guardado como resposta.

Um separador novo de um programa de IA abre ao lado dos seus e o teclado fica onde está, a menos que **Mudar para um novo terminal de IA quando abre** esteja ligado.

@index: onde trabalham os programas de IA; Em segundo plano; Terminal dedicado; Perguntar-me; vista; terminal de IA; acompanhar um programa de IA; Manter as vistas de IA abertas depois; Voltar a usar o mesmo terminal de IA

## A quem um terminal obedece {#ai-share}

Um terminal obedece a um lado de cada vez: a si, ou a um programa de IA. Quando um programa tem um terminal, o separador diz qual.

Enquanto um programa tem um terminal, o que escreve, cola ou envia para lá não é enviado, nem fica guardado para ser enviado mais tarde. O mesmo vale para excertos, macros, scripts e a escrita em vários painéis. O Shellglow avisa-o e oferece **Assumir o controlo**. Pode continuar a deslocar, selecionar, copiar e procurar. O que um servidor escreve sozinho ao ligar (**Executar ao ligar** e **Macro ao ligar**) é escrito na mesma, e o programa espera até isso acabar.

Um programa de IA só escreve num terminal que tem: um que ele próprio abriu, ou um que foi partilhado com ele por si. Não pode escrever num terminal de outro programa, nem fechá-lo. Só fecha sem pergunta um terminal que ele próprio abriu; fechar um terminal seu é sempre perguntado, mesmo que o tenha partilhado com ele.

#### Partilhar um terminal

Para deixar um programa de IA escrever num terminal que abriu, escolha **Partilhar com agente de IA…** no menu do separador, e confirme. O Shellglow pergunta de cada vez. O que o programa ainda tinha pedido para escrever aí é descartado: ele envia de novo.

Um programa também pode pedir. Quando quer escrever num terminal seu, a pergunta diz que um sim partilha o terminal com ele, e mostra o que quer escrever. O sim dela é **Partilhar e escrever**. Isto é perguntado seja o que for que as suas regras permitam, e **Permitir sempre** não é oferecido.

A partilha dá ao programa esse terminal e mais nenhum. O que lá escreve continua a ser verificado pelas suas regras, linha a linha, e as suas regras têm de deixar esse programa escrever nesse servidor.

Um terminal não pode ser partilhado:

- enquanto pede uma palavra-passe;
- enquanto tem aberto um programa de ecrã inteiro, como um editor;
- enquanto algo que escreveu ainda não foi enviado;
- enquanto não está ligado, ou só mostra;
- enquanto **Escrever em todos os painéis** está ligado, em qualquer separador;
- enquanto outro programa de IA o tem;
- quando **Permitir-me partilhar os meus terminais com programas de IA** está desligado em **Definições**, **Acesso de IA**.

Nada é escrito no terminal para saber isto. Depois de ter recuperado um terminal, o programa não pode voltar a pedi-lo: partilhe-o de novo a partir do menu do separador.

@index: partilhar um terminal; Partilhar com agente de IA; a quem um terminal obedece; um programa de IA tem um terminal; o que escrevo não é enviado; Permitir-me partilhar os meus terminais com programas de IA

## Pausar, assumir o controlo e parar {#ai-step-in}

Pode intervir em qualquer momento:

- **Pausar**: um programa, em todo o lado. Não altera nada até premir **Retomar**. Pode continuar a ver. Um programa é reconhecido pela sua chave: se se ligar sem ela, conta como um programa configurado à mão, não fica em pausa com o primeiro e só recebe as regras feitas para **Todos os programas de IA**.
- **Retomar**: deixa um programa em pausa continuar. A alteração seguinte dele é avaliada como qualquer outra. Um botão **Retomar** que acabou de aparecer, onde **Pausar** estava um momento antes ou numa lista que acabou de mudar, não atua à primeira pressão: o Shellglow diz isso, e prime de novo. Consulte [Limites e pausa](#ai-limits).
- **Assumir o controlo**: um terminal. Volta a obedecer-lhe de imediato. Os pedidos do programa sobre esse terminal são cancelados, com qualquer pergunta sobre eles. O programa só volta a ter o terminal quando o partilhar de novo.
- **Parar**: um programa num servidor. Os pedidos dele nesse servidor são cancelados, os terminais que ele lá tem voltam a ser seus, e o programa fica em pausa. Num terminal neste computador, que não tem servidor, **Parar** para o programa em todo o lado.
- **Parar tudo já**: todos os programas. Consulte [Parar tudo](#ai-kill).

Onde os encontrar:

- No fundo de um terminal que um programa tem: **Pausar** ou **Retomar**, **Assumir o controlo** e **Parar**. Quando há pouco espaço, estão no menu ao fim dessa linha, que também permite elevar o perfil do programa durante algum tempo ou terminar um perfil elevado. Com um pouco mais de espaço, os botões estão lá mas o nome do perfil e o tempo restante não; as três barras continuam a mostrar o perfil.
- No menu do separador: **Assumir o controlo**.
- Na paleta de comandos, para o terminal em primeiro plano.
- Na página **Acesso de IA**, na lista do que está a decorrer: **Retomar** ao lado de um programa em pausa, **Pausar** ao lado da contagem de alterações de um programa, **Assumir o controlo** ao lado de um terminal, **Terminar já** ao lado de um perfil elevado, e **Parar** ao lado de um pedido que nenhum separador mostra.

#### O que isto não faz

- Nenhum destes termina ou desfaz o que um servidor já está a executar. O Shellglow fecha a sua própria ligação a um comando que cancela; se o comando termina depois, depende do servidor.
- **Assumir o controlo** não escreve nada e deixa como está o que corre no terminal. Para terminar um programa que lá corre, faça-o por si, por exemplo com **Ctrl+C**.
- Nenhum destes altera as suas regras nem desliga o programa.

#### O que mais devolve terminais

- **O acesso de IA é desligado**, por si ou por ter estado ligado durante o tempo que a sua organização permite: todos os terminais que um programa tem voltam a ser seus. Os perfis elevados e os sins da sessão terminam.
- **Permitir-me partilhar os meus terminais com programas de IA** é desligado: os terminais partilhados voltam a ser seus. Um terminal que um programa abriu continua a ser dele.
- **Um programa é desligado, ou ligado de novo com uma chave nova**: os pedidos dele param e os terminais que tinha voltam a ser seus de imediato.
- **Um programa deixa de estar ligado durante um minuto**: os terminais que tinha voltam a ser seus. Um programa que apenas reinicia a ligação nesse tempo mantém-nos. Um terminal que partilhou com um programa que não está a correr volta da mesma forma.
- **O Shellglow é fechado**: quando volta a abrir, todos os terminais são seus. Uma pausa mantém-se, e também uma resposta guardada sobre onde os comandos são mostrados. Os perfis elevados não.

Bloquear o Shellglow recusa todos os pedidos de IA, interrompe os que estão a correr e termina os perfis elevados. Um terminal que um programa tem continua com ele: nada é escrito nele enquanto o Shellglow está bloqueado, e o programa volta a tê-lo depois de desbloquear, a menos que assuma o controlo.

@index: Pausar; Retomar; Assumir o controlo; Parar; intervir; recuperar um terminal; parar um programa de IA

## O registo {#ai-record}

Cada pedido que um programa de IA faz, e a resposta que recebeu, fica escrito num registo. A página **Acesso de IA** mostra as linhas mais recentes em **Registo de auditoria da IA**: um visto para o que avançou, uma cruz para o que foi recusado ou falhou, e em cada linha quando foi, que programa, que tipo de entrada é, e o comando ou caminho.

A lista ao lado do título escolhe que tipos de entrada são mostrados; ao início são todos. Marque ou desmarque:

- **Chegou**: um programa de IA pediu algo, antes de qualquer decisão.
- **Permitido**: deixou-se passar, pelas suas regras ou porque disse que sim.
- **Perguntou-lhe**: o Shellglow perguntou-lhe primeiro.
- **Recusado**: as suas regras disseram que não, ou foi o próprio a dizê-lo (ou não respondeu a tempo).
- **Concluído**: o que foi permitido terminou.
- **Falhou ou foi cancelado**: correu mal, ou foi parado.
- **Acesso de IA ligado, desligado ou parado**: o acesso de IA foi ligado ou desligado, ou foi premido **Parar tudo já**.

Desmarcar só muda o que a página mostra: tudo continua a ser escrito no registo.

O registo é o ficheiro **audit.jsonl** na pasta de dados do Shellglow. Cada linha leva uma impressão digital da anterior, por isso uma linha alterada ou retirada a meio é detetada. O Shellglow verifica o registo quando a página **Acesso de IA** abre; se tiver sido adulterado ou movido, o Shellglow mostra um aviso e recusa os pedidos de IA.

Para manter os segredos fora do disco, o registo nunca guarda o texto que um programa de IA escreveu numa sessão, apenas o seu comprimento. O que um terminal ou uma vista mostra nunca é escrito nele.

#### O que faz também fica registado

O que faz em relação a um programa de IA fica no mesmo registo, entre as entradas **Acesso de IA ligado, desligado ou parado**: pôr um programa em pausa e deixá-lo continuar, pará-lo, recuperar um terminal, partilhar um, elevar um perfil e o fim dessa elevação, e alterar o perfil, os limites, onde os programas trabalham ou se os terminais podem ser partilhados. Um programa posto em pausa por um limite também fica lá registado, com o motivo. O que o Shellglow faz por si, como recuperar os terminais de um programa que já não está ligado ou terminar um perfil elevado cujo tempo acabou, fica registado com o nome Shellglow. Um programa não consegue passar por si nem pelo Shellglow no registo: se der a si próprio um nome desses, o nome fica registado entre aspas.

As entradas do que avançou dizem que perfil contou, e se o comando foi mostrado no separador do programa ou se a sessão foi aberta num terminal que partilhou.

@index: registo; auditoria; Registo de auditoria da IA; filtro do registo de auditoria; audit.jsonl; registo dos pedidos de IA

## Parar tudo {#ai-kill}

Para parar o acesso de IA de imediato, prima **Parar tudo já** no topo da página **Acesso de IA**, ou escolha **Parar o acesso de IA** no menu da área de notificação (no macOS, o menu do ícone do Shellglow na barra de menus).

Isto para todos os pedidos em curso, recusa todos os novos e desliga o acesso de IA. Termina também todos os perfis elevados e devolve-lhe todos os terminais que um programa de IA tem. As suas regras e os programas ligados mantêm-se. O acesso de IA fica desligado até premir **Ligar** de novo.

Funciona com o Shellglow bloqueado. Não termina o que um servidor já está a executar: consulte [Pausar, assumir o controlo e parar](#ai-step-in).

Se o Shellglow não conseguir guardar que a utilização de IA está desligada, por exemplo porque o disco está cheio, ela fica desligada na mesma e um aviso permanece no ecrã. O Shellglow continua a tentar guardar. Se fechar o Shellglow antes disso, a utilização de IA pode voltar a estar ligada no próximo arranque.

**Desligar** no topo da página também desliga o acesso de IA, sem a paragem de emergência. Bloquear o Shellglow também recusa todos os pedidos de IA, até desbloquear.

@index: interruptor de emergência; Parar tudo já; Parar o acesso de IA; desligar o acesso de IA; paragem de emergência

## Assistentes na web {#ai-web}

Os assistentes que usa num navegador não conseguem chegar diretamente aos programas do seu computador. O Shellglow pode abrir-lhes uma porta, que torna acessível com um túnel. Os programas deste computador não precisam disto.

1. Em **Definições**, **Acesso de IA**, ative **Permitir assistentes na web** (desligado de início; a sua organização pode proibi-lo).
2. Na página **Acesso de IA**, prima **Adicionar um programa de IA** e depois **Ligar** ao lado de **Assistentes na web**.
3. Se o cloudflared estiver instalado, prima **Abrir um túnel**. A linha diz então o endereço, para adicionar como conector no seu assistente na web. Caso contrário, aponte o seu próprio túnel para a porta indicada (47821, a menos que altere **Porta para assistentes na web**).
4. **Copiar endereço** copia o endereço a dar ao assistente.

O endereço leva uma chave que é nova sempre que isto é ligado, por isso um endereço dado antes deixa de funcionar. As outras contas deste computador também conseguem chegar à porta, mas só com essa chave. Os assistentes na web passam pelas mesmas regras e perguntas que qualquer programa. **Desligar** fecha a porta.

@index: assistentes na web; assistentes no navegador; túnel; cloudflared; Copiar endereço; conector
