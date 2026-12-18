# Ferramentas {#tools}

A página **Ferramentas** reúne pequenas verificações de rede e ajudas para ficheiros. Abra-a a partir da barra à esquerda. As ferramentas estão listadas à esquerda; clique numa para a usar.

A maioria funciona da mesma forma:

1. Preencha o campo ou os campos no topo. O texto cinzento de cada campo diz o que ele espera.
2. Prima **Iniciar** (ou Enter num campo).
3. Leia a resposta na caixa grande por baixo, onde **Os resultados aparecem aqui.**

Enquanto uma ferramenta trabalha, o botão diz **Parar**: prima-o para desistir. Iniciar outra ferramenta também para a anterior. Pode selecionar e copiar os resultados como qualquer texto.

Algumas ferramentas funcionam de outra forma: a [Calculadora de sub-redes](#tools-subnet) tem o seu próprio botão **Calcular**, e [Comparar ficheiros](#tools-compare-files) e [Comparar pastas](#tools-compare-folders) têm um botão **Comparar** e chegam a ficheiros nos seus servidores.

A sua organização pode desligar o analisador de portas, o analisador de rede e o Wake-on-LAN. Se o fez, a ferramenta é recusada com uma mensagem. Consulte [Regras da sua organização](#policies).

Analise apenas computadores e redes que sejam seus ou que tenha autorização para verificar.

@index: ferramentas; ferramentas de rede; ferramentas de ficheiros; página Ferramentas; Parar; Iniciar

## Análise de portas {#tools-ports}

A **Análise de portas** descobre que portas de um computador aceitam ligações, ou seja, que serviços ele oferece.

- No primeiro campo, escreva o **Servidor**: um nome ou um endereço.
- No segundo, escreva as portas a experimentar. Deixe-o vazio para experimentar todas (1-65535), ou indique uma lista como 22,80,443 ou um intervalo como 8000-8100. Pode misturar os dois: 22,80,8000-8100.

A resposta começa com o endereço e o tempo que demorou, e depois quantas portas estavam abertas (open), fechadas (closed) ou silenciosas (silent; nada respondeu, normalmente porque uma firewall descarta a tentativa). A seguir lista cada porta aberta com o nome habitual do serviço, quando é conhecido, e a rapidez com que respondeu.

Uma análise completa de todas as portas pode demorar; prima **Parar** quando já tiver visto o suficiente.

@index: análise de portas; portas abertas; analisador de portas; serviços; analisar servidor

## Análise da rede {#tools-network}

A **Análise da rede** procura os computadores e dispositivos ligados numa rede.

Escreva os endereços a percorrer, por exemplo:

- uma rede inteira: 192.168.1.0/24;
- um intervalo: 10.0.0.1-10.0.0.50, ou a forma curta 10.0.0.1-50;
- um só endereço, ou vários destes separados por vírgulas.

É possível cobrir até 65 536 endereços de uma vez. Para saber quem está lá, o Shellglow faz ping a cada endereço com o ping do próprio sistema e, ao mesmo tempo, experimenta algumas portas comuns (como 22, 80, 443, 445 e 3389). Um computador que responda de uma das formas está **ligado** (up), mesmo que recuse a ligação: uma recusa também prova que está lá.

Ao lado dos endereços, escolha o **Tipo de análise**:

- **Análise por ping**: só descobre que computadores estão ligados. Não experimenta portas.
- **Análise rápida**: experimenta também as 100 portas TCP mais comuns em cada computador encontrado, depressa.
- **Análise normal** (a escolhida de início): experimenta 1000 portas TCP comuns em cada computador encontrado, a um ritmo normal.
- **Análise intensa**: experimenta todas as portas TCP (1-65535) depressa, pergunta a 13 serviços UDP comuns (como DNS, NTP, SNMP, NetBIOS, SSDP e mDNS), lê o que cada porta aberta diz de si e adivinha o sistema de cada computador. Um pequeno aviso por baixo dos endereços lembra que pode demorar muito tempo.

A resposta diz quantos endereços responderam e depois lista cada um com o endereço físico (MAC) e o fabricante da placa de rede, quando são conhecidos. Exceto na análise por ping, seguem-se as portas abertas de cada computador, com o nome habitual do serviço, e quantas portas estavam fechadas (closed) ou silenciosas (silent). Enquanto uma análise trabalha, a caixa de resultados mostra até onde chegou; prima **Parar** quando quiser.

Sobre o UDP: o Shellglow envia a cada serviço UDP uma pergunta a que ele normalmente responde. Uma porta só é dada como aberta (open) quando chega uma resposta. Quando o computador diz que nada escuta ali, a porta está fechada e não é listada. Quando não chega nada, a porta é listada como **open|filtered (no answer)**: pode estar aberta, ou uma firewall pode ter descartado a pergunta. As outras portas UDP não são experimentadas, porque sem resposta não é possível distingui-las.

O palpite sobre o sistema vem da resposta ao ping (o Linux e o macOS respondem normalmente com um tempo de vida de 64, o Windows com 128, muitos routers e impressoras com 255) ou, sem ela, de portas que só o Windows abre. É uma pista, não uma prova.

@index: análise da rede; encontrar dispositivos; intervalo de IP; analisar sub-rede; endereço MAC; quem está na rede; análise por ping; análise rápida; análise normal; análise intensa; análise UDP; tipo de análise

## Teste de alcance {#tools-reach}

O **Teste de alcance** verifica se é possível chegar a um computador numa determinada porta e com que rapidez ele responde.

- No primeiro campo, escreva o **Servidor**.
- No segundo, escreva a porta. Deixe-o vazio para usar a 443 (páginas web seguras); use a 22 para testar o SSH.

O Shellglow tenta ligar-se quatro vezes, com um segundo de intervalo. Uma ligação que o computador recusa conta na mesma como resposta: quer dizer que o computador está lá. A resposta diz quantas tentativas tiveram resposta e os tempos mais rápido, médio e mais lento, em milissegundos.

Este teste usa ligações normais em vez das mensagens de ping que algumas redes bloqueiam, por isso funciona mesmo onde o ping não funciona.

@index: teste de alcance; ping; latência; o servidor está ligado; tempo de resposta

## Consulta de nomes {#tools-lookup}

A **Consulta de nomes** pergunta ao sistema de nomes (DNS) sobre um nome ou um endereço.

Escreva um **Nome ou endereço** e prima **Iniciar**.

- Para um nome, como example.org, vê os endereços para onde aponta, seguidos de outros registos que tenha: nomes alternativos (CNAME), servidores de correio (MX), servidores de nomes (NS), registos de texto (TXT) e os dados da zona (SOA). Cada um vem com o tempo de vida, em segundos.
- Para um endereço, vê o nome a que pertence (PTR), se tiver.

As perguntas vão para o primeiro servidor DNS que este computador está configurado para usar.

@index: consulta de nomes; DNS; nslookup; dig; registo MX; consulta inversa

## Tempos Web {#tools-web}

Os **Tempos Web** medem quanto tempo um servidor web demora a responder, passo a passo.

Escreva um endereço como http://example.org (ou só example.org) e prima **Iniciar**. O Shellglow pergunta quatro vezes e cada linha mostra:

- o código de estado da resposta (200 quer dizer que está tudo bem);
- lookup: o tempo para encontrar o endereço do servidor;
- connect: o tempo para ligar;
- first byte: o tempo até o servidor começar a responder;
- total: o tempo completo.

Para endereços que começam por https://, só são medidos a procura do servidor e a ligação.

@index: tempos web; HTTP; tempo de resposta; velocidade do site; primeiro byte

## Whois {#tools-whois}

O **Whois** diz a quem está registado um nome de domínio ou um endereço, e quando, tal como os registos o indicam.

Escreva um **Domínio**, como example.org, ou um endereço, e prima **Iniciar**. A resposta mostra o texto devolvido por cada servidor whois, por baixo de uma linha começada por # com o nome do servidor. Algumas consultas passam por mais de um servidor, por isso pode ver várias partes.

O que cada registo mostra varia muito: muitos escondem os dados pessoais do titular.

@index: whois; titular do domínio; entidade de registo; registo de domínio

## Acordar um computador {#tools-wake}

**Acordar um computador** envia uma mensagem Wake-on-LAN para ligar um computador que está em suspensão ou desligado, se estiver preparado para isso.

- No primeiro campo, escreva o endereço físico (MAC) do computador, como AA:BB:CC:DD:EE:FF.
- No segundo, pode escrever o endereço de difusão da rede, como 192.168.1.255. Deixe-o vazio para usar 255.255.255.255.

Prima **Iniciar**. A resposta confirma para onde foi a mensagem. O Shellglow não consegue saber se o computador acordou mesmo: experimente um [Teste de alcance](#tools-reach) um minuto depois.

O computador tem de ter o Wake-on-LAN ligado nas suas próprias definições e, normalmente, tem de estar na mesma rede que o seu.

@index: wake on LAN; WOL; acordar computador; pacote mágico; endereço MAC; ligar à distância

## Calculadora de sub-redes {#tools-subnet}

A **Calculadora de sub-redes** calcula os dados de uma rede a partir do endereço dela.

- Em **Endereço IP ou CIDR**, escreva um endereço com o tamanho, como 10.0.0.0/22, ou apenas um endereço.
- Se escreveu um tamanho depois da barra, a **Máscara de sub-rede** preenche-se sozinha e fica a cinzento. Caso contrário, escreva a máscara, como 255.255.252.0.

Prima **Calcular**. A resposta mostra a rede na forma CIDR, a máscara de sub-rede, o endereço da rede, o primeiro e o último endereço que os dispositivos podem usar, o endereço de difusão e quantos endereços utilizáveis tem. As redes muito pequenas (um só endereço ou um par) mostram apenas o que se lhes aplica.

Também funciona com endereços IPv6.

@index: calculadora de sub-redes; CIDR; máscara de sub-rede; máscara de rede; endereço de difusão; intervalo de IP

## Portas abertas aqui {#tools-listening}

**Portas abertas aqui** lista as ligações de rede deste computador, incluindo as portas em que está à escuta.

Não há nada a preencher: prima **Iniciar**. Cada linha mostra o protocolo (TCP ou UDP), o endereço e a porta locais, o endereço do outro lado numa ligação ativa, o estado da ligação e o número do programa a que pertence.

Para saber a que programa pertence um número, procure-o em [Programas em execução](#tools-programs).

@index: portas abertas aqui; netstat; portas à escuta; ligações; portas locais

## Programas em execução {#tools-programs}

**Programas em execução** lista os programas que estão a correr neste computador.

Escreva parte de um nome em **Filtrar** para ver só os programas correspondentes, ou deixe vazio para ver todos, e depois prima **Iniciar**. Cada linha mostra o número do programa (o identificador do processo), o nome, quanta memória usa e o utilizador com que corre.

Mostra apenas os programas deste computador. Para ver os de um servidor, use o terminal dele.

@index: programas em execução; processos; lista de tarefas; identificador do processo; uso de memória

## Este computador {#tools-computer}

**Este computador** mostra um resumo do computador onde o Shellglow está a correr. Prima **Iniciar**; não há nada a preencher.

Vê o nome, o sistema operativo e a versão, o tipo de máquina, o processador, a memória (com quanto está livre) e há quanto tempo está ligado desde o último arranque, seguidos de mais pormenores que o sistema indica.

É útil quando alguém que o está a ajudar pergunta que computador tem.

@index: este computador; informação do sistema; hardware; processador; memória; tempo ligado

## Comparar ficheiros {#tools-compare-files}

**shellglow --compare-files "a 1" "b 2"** · **shellglow --compare-folders a b**

Ambos os caminhos são locais. Os caminhos relativos partem da pasta onde executou o comando. **--compare-files** mostra os dois ficheiros lado a lado num separador (consulte [Comparar ficheiros lado a lado](#files-compare)); **--compare-folders** abre [Comparar pastas](#tools-compare-folders).

**Comparar ficheiros** mostra as diferenças entre dois ficheiros de texto, que podem estar neste computador ou nos seus servidores.

Para cada lado:

1. Escolha onde está o ficheiro na lista por cima do campo: **Este computador**, ou um dos seus servidores SSH, SFTP, FTP, S3, WebDAV, Azure Blob Storage ou Google Cloud Storage guardados.
2. Escreva o caminho do ficheiro, ou prima **Procurar** (o botão da pasta) para o escolher.

Prima **Comparar**. Se os ficheiros forem iguais, a resposta é um simples =. Caso contrário, vê as linhas alteradas na forma unificada habitual: as linhas começadas por - só existem no primeiro ficheiro e as começadas por + só no segundo, com algumas linhas iguais à volta de cada alteração para dar contexto.

É possível comparar ficheiros até 16 MB. Quando os ficheiros diferem demasiado, uma nota avisa que algumas alterações aparecem como blocos maiores do que realmente são.

**Lado a lado** abre os mesmos dois ficheiros num separador, um ao lado do outro, com as linhas diferentes assinaladas e teclas para ir de alteração em alteração. Consulte [Comparar ficheiros lado a lado](#files-compare).

@index: comparar ficheiros; diff; diferenças; comparação de texto; ficheiro no servidor; lado a lado

## Comparar pastas {#tools-compare-folders}

**Comparar pastas** mostra que ficheiros diferem entre duas pastas, neste computador ou nos seus servidores.

Escolha um local e uma pasta para cada lado, como em [Comparar ficheiros](#tools-compare-files), e prima **Comparar**. Cada ficheiro que não é igual nos dois lados aparece com uma marca:

- ≠ o ficheiro está nas duas pastas mas é diferente;
- ← só está na primeira pasta;
- → só está na segunda pasta;
- ? o Shellglow não conseguiu saber.

Os ficheiros iguais não aparecem. Se tudo coincidir, a resposta é um simples =.

Para ver o que mudou dentro de um ficheiro, compare-o com [Comparar ficheiros](#tools-compare-files).

@index: comparar pastas; diferenças entre pastas; verificar sincronização; ficheiros em falta

## Ficheiros duplicados {#tools-duplicates}

**Ficheiros duplicados** encontra ficheiros com exatamente o mesmo conteúdo numa pasta e nas suas subpastas, mesmo que os nomes sejam diferentes.

Escreva a **Pasta** (neste computador), ou prima **Procurar** (o botão da pasta) para a escolher, e prima **Iniciar**. Cada grupo de ficheiros idênticos aparece com o tamanho, seguido dos ficheiros que o compõem, um por linha.

Os ficheiros vazios e tudo o que estiver dentro de pastas .git ficam de fora. O Shellglow limita-se a listar os duplicados: nunca apaga nada. Cabe-lhe a si decidir que cópias manter.

@index: ficheiros duplicados; encontrar duplicados; ficheiros idênticos; libertar espaço em disco

## Procurar em ficheiros {#tools-find}

**Procurar em ficheiros** procura no texto de todos os ficheiros de uma pasta e das suas subpastas.

- No primeiro campo, escreva a **Pasta** neste computador, ou prima **Procurar** (o botão da pasta) para a escolher.
- No segundo, escreva o **Texto** a procurar.

Prima **Iniciar**. Cada correspondência aparece com o caminho do ficheiro e o número da linha, seguidos da própria linha. Maiúsculas e minúsculas não contam, e o texto é procurado tal como foi escrito (não é um padrão).

@index: procurar em ficheiros; procurar texto; grep; procurar na pasta

## Converter texto {#tools-convert}

**Converter texto** mostra um texto em várias formas de uma vez. Escreva o **Texto** e prima **Iniciar** para ver:

- base64: o texto codificado em Base64. Se o que escreveu já era Base64, a linha de baixo mostra-o descodificado;
- hex: cada byte como dois algarismos hexadecimais;
- url: o texto preparado para ir num endereço web;
- md5, sha1 e sha256: somas de verificação do texto;
- uuid: um novo identificador único aleatório, diferente de cada vez.

@index: converter texto; base64; hexadecimal; codificar URL; soma de verificação; SHA-256; MD5; UUID
