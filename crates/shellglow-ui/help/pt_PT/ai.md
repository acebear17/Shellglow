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

#### O que nunca pode fazer

- Ler as suas palavras-passe, chaves ou qualquer coisa do [cofre](#vault). Um pedido que nomeie um segredo guardado é recusado e, ao terceiro pedido desses, o acesso de IA desliga-se sozinho.
- Ler chaves privadas, gestores de palavras-passe e segredos do sistema num servidor: **Chaves privadas, gestores de palavras-passe e segredos do sistema são sempre recusados.**
- Fazer o que quer que seja enquanto o Shellglow está bloqueado.

Ligue o acesso de IA com **Ligar** no topo da página e depois [ligue um programa](#ai-connect) e [dê-lhe regras](#ai-rules).

@index: acesso de IA; programas de IA; MCP; assistentes; o que a IA pode fazer; Claude; Ligar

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

@index: regras; O que os programas de IA podem fazer; Só ver; Perguntar-me sempre; Perguntar uma vez por sessão; Permissão máxima de IA; Comandos que a IA nunca pode executar; expiração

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

Para manter os segredos fora do disco, o registo nunca guarda o texto que um programa de IA escreveu numa sessão, apenas o seu comprimento.

@index: registo; auditoria; Registo de auditoria da IA; filtro do registo de auditoria; audit.jsonl; registo dos pedidos de IA

## Parar tudo {#ai-kill}

Para parar o acesso de IA de imediato, prima **Parar tudo já** no topo da página **Acesso de IA**, ou escolha **Parar o acesso de IA** no menu da área de notificação (no macOS, o menu do ícone do Shellglow na barra de menus).

Isto para todos os pedidos em curso, recusa todos os novos e desliga o acesso de IA. As suas regras e os programas ligados mantêm-se. O acesso de IA fica desligado até premir **Ligar** de novo.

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
