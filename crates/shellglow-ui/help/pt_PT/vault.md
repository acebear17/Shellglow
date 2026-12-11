# O cofre {#vault}

O cofre é onde o Shellglow guarda os seus segredos: as palavras-passe que decide lembrar, as partes privadas das suas chaves e aquilo de que o Shellglow precisa para iniciar sessão num gestor de palavras-passe por si. Tudo o que lá está é cifrado e só abre com a sua **Palavra-passe mestra**.

O cofre é um único ficheiro, guardado na pasta de dados da sua própria conta:

- No Windows: **%APPDATA%\Shellglow\v2\vault.sgv**.
- No Linux: **~/.local/share/shellglow/v2/vault.sgv**, ou **$XDG_DATA_HOME/shellglow/v2/vault.sgv** se essa variável apontar para uma pasta absoluta cujo caminho não tenha **..** como uma das suas partes e que fique dentro da sua pasta pessoal depois de seguidas as ligações; caso contrário, usa-se a primeira.

Um cofre criado pelo Shellglow 0.1.0 fica uma pasta acima, sem **v2**, até escolher uma nova palavra-passe mestra ou um novo PIN.

Não há forma de apontar o Shellglow para outro ficheiro de cofre, e uma cópia portátil do Shellglow guarda a seu lado apenas as definições, nunca os seus segredos.

#### Ligado à sua conta

O cofre está ligado à conta com que iniciou sessão no computador. Parte daquilo que o abre é guardada pelo sistema só para a sua conta (no Windows pelo próprio Windows; no Linux pelo systemd ou pelo seu porta-chaves: GNOME Keyring, KWallet ou KeePassXC). Assim, uma cópia do ficheiro levada para outra conta ou outro computador não abre só com a palavra-passe mestra, e o Shellglow nunca pede a palavra-passe de um cofre que pertença a outra pessoa.

Isto também significa que copiar o ficheiro do cofre não é, por si só, uma cópia de segurança. Guarde também o [código de recuperação](#vault-recovery) num local seguro.

#### A palavra-passe mestra

Escolhe-a quando o cofre é criado: pelo menos 10 caracteres (a sua organização pode pedir mais). Um cofre cuja palavra-passe mestra seja mais curta continua a abrir; só uma nova ou alterada precisa de 10. Ninguém a pode recuperar por si, por isso escolha uma de que se vá lembrar, ou guarde o código de recuperação. Pode alterá-la mais tarde em **Definições**, **Cofre**: consulte [Definições do cofre](#vault-settings).

As letras acentuadas de uma nova palavra-passe mestra ou de um novo PIN contam como iguais, seja qual for a forma como o teclado as produz. As maiúsculas, os espaços e os carateres parecidos continuam a contar. Uma palavra-passe mestra ou um PIN escolhido no Shellglow 0.1.0 é usado exatamente como foi escrito, até o alterar. Enquanto um dos dois ainda for do Shellglow 0.1.0, um novo com muitas letras acentuadas pode ser recusado, porque não é possível distinguir os dois com certeza: altere primeiro o mais antigo, ou escolha um com menos letras acentuadas.

#### Um cofre criado pelo Shellglow 0.1.0

Escolher uma nova palavra-passe mestra ou um novo PIN, ou restaurar com o código de recuperação, muda um cofre assim para a pasta **v2**. Saia primeiro de todas as outras instâncias do Shellglow, incluindo as da área de notificação: o que uma cópia antiga guardar depois não aparece aqui. Depois da mudança, o Shellglow 0.1.0 não consegue abrir o cofre. Não use uma versão anterior do Shellglow depois da mudança: o que ela guardar não aparece aqui. Se parte do cofre antigo não puder ser removida, é avisado, e é feita nova tentativa no próximo arranque; até lá, o Shellglow 0.1.0 pode ainda conseguir abrir a cópia antiga.

Depois da mudança, o cofre é apenas o da pasta **v2**. Se essa pasta se perder ou for apagada, o Shellglow indica que o cofre está danificado e nunca volta a uma cópia antiga deixada uma pasta acima: reponha a pasta a partir de uma cópia de segurança, ou crie um novo cofre.

@index: cofre; palavra-passe mestra; cifrado; segredos; vault.sgv; ligado à sua conta; cópia de segurança

## Criar o cofre {#vault-create}

O Shellglow funciona sem cofre: os servidores simplesmente pedem a palavra-passe de cada vez. Precisa de um cofre para que as palavras-passe sejam lembradas.

Para criar um:

1. Abra **Definições** e depois **Cofre**. A primeira linha diz **Ainda não há cofre**. Prima **Configurar**.
2. Escreva uma palavra-passe mestra em **Escolha uma palavra-passe mestra** e prima **Continuar**.
3. Escreva-a de novo em **Escreva de novo a palavra-passe mestra** e prima **Criar cofre**.
4. O Shellglow mostra **O seu código de recuperação**. Anote-o ou guarde-o num gestor de palavras-passe e depois prima **Já o guardei**. Consulte [O código de recuperação](#vault-recovery).
5. O Shellglow propõe **Desbloquear com um PIN**. Escolha um, ou feche a pergunta para continuar sem PIN. Consulte [O PIN](#vault-pin).

Premir **Bloquear** quando ainda não há cofre também o leva por estes passos e depois bloqueia.

No Linux, se o computador não tiver forma de ligar o cofre à sua conta, o Shellglow avisa: instale o GNOME Keyring, o KWallet ou o KeePassXC (com o Secret Service ativado) e tente de novo.

@index: criar um cofre; configurar o cofre; Criar cofre; Ainda não há cofre

## O PIN {#vault-pin}

Um PIN é um código curto que desbloqueia o Shellglow em vez da longa palavra-passe mestra. É opcional e pertence à sua conta neste computador.

- Precisa de pelo menos 4 caracteres (letras, algarismos ou ambos), ou mais se a sua organização pedir mais (até 12). Não pode ser igual à palavra-passe mestra.
- Escreve-o duas vezes. Se os dois não coincidirem, o Shellglow pergunta de novo.
- O PIN em si nunca é guardado. O que o verifica é guardado dentro do cofre, por isso só pode ser lido com o cofre aberto, e continua a funcionar depois de o Shellglow reiniciar.

O Shellglow propõe um PIN logo depois de o cofre ser criado: **Desbloquear com um PIN**. Também pode escolher um a qualquer momento em **Definições**, **Cofre**, na linha **PIN**, com **Ligar**. Com um PIN, a linha **PIN** tem **Alterar**, e **Desligar o PIN** termina-o de imediato. Tudo isto precisa do cofre aberto.

#### Quando é pedida a palavra-passe mestra

- Da primeira vez que o Shellglow abre, enquanto **Pedir a palavra-passe mestra da primeira vez que o Shellglow abre** estiver ligado (está de início). Desligado, o PIN também abre o Shellglow no arranque.
- Depois de passarem as horas em **Pedir de novo a palavra-passe mestra após (horas)** desde a última vez que escreveu a palavra-passe mestra (12 de início). Escrever o PIN não as recomeça. Ligue **Nunca expirar** para o PIN continuar a funcionar; as horas ficam esbatidas enquanto estiver ligado.
- Depois de demasiados PINs errados seguidos (5, a menos que a sua organização defina menos). O ecrã diz **Demasiados PINs errados: escreva a palavra-passe mestra.** Fechar o Shellglow não dá mais tentativas.
- Quando o PIN é desligado, ou a sua organização não o permite.

Quando o PIN pode abrir o Shellglow no arranque, o Shellglow guarda um ficheiro ao lado do cofre que só a sua conta neste computador pode usar. Alguém que conseguisse agir como a sua conta poderia experimentar PINs contra ele sem limite, por isso um PIN mais longo é mais seguro. Com a palavra-passe mestra pedida primeiro, esse ficheiro não é guardado.

@index: PIN; desbloqueio rápido; Desbloquear com um PIN; Pedir de novo a palavra-passe mestra após; Nunca expirar; Pedir a palavra-passe mestra da primeira vez que o Shellglow abre; PIN errado; Ligar; Desligar o PIN; Alterar

## O ecrã de bloqueio {#vault-lock}

Quando o Shellglow está bloqueado, todas as janelas ficam tapadas pelo ecrã de bloqueio, que diz **O Shellglow está bloqueado**. Nada por trás dele pode ser visto, escrito ou alcançado com o teclado ou um leitor de ecrã. Se abrir a ajuda a partir do ecrã de bloqueio, ela começa nesta página.

#### Bloquear

- O Shellglow bloqueia-se sozinho ao fim de um tempo sem uso: **Bloquear o cofre ao fim de (minutos)** em **Definições**, **Cofre** (15 de início, ou **Nunca**). Só conta o que o utilizador faz: as ligações que leem uma palavra-passe não o mantêm aberto.
- Para bloquear já, escolha **Bloquear** em **Ir para ou executar…** (**Ctrl+K**), ou **Bloquear** no menu da área de notificação no Windows.

Bloquear apaga da memória o cofre aberto e as palavras-passe lidas dos gestores de palavras-passe.

#### Desbloquear

Escreva o **PIN** ou a **Palavra-passe mestra** no campo e prima **Desbloquear** (ou Enter). Quando o campo pede um PIN, **Usar a palavra-passe mestra** muda para a palavra-passe mestra. Se se esqueceu da palavra-passe mestra, **Esqueceu-a? Use o código de recuperação**: consulte [O código de recuperação](#vault-recovery). As tentativas erradas fazem-no esperar um pouco mais de cada vez.

#### O que continua enquanto está bloqueado

As ligações, os reencaminhamentos e os servidores que já estão em funcionamento continuam. Os programas de IA ficam sem acesso a tudo até desbloquear. Os ecrãs remotos em janelas próprias também ficam tapados. O que a linha de comandos pediu ao Shellglow para abrir fica à espera até voltar a entrar.

#### Sair do ecrã de bloqueio

Os botões da barra de título continuam a funcionar, por isso a janela pode ser movida, minimizada ou fechada. Onde o cofre não pode ser aberto aqui, ou não há área de notificação, o ecrã de bloqueio mostra **Sair do Shellglow**. Se ainda houver sessões em curso, pergunta uma segunda vez (**Ainda há sessões em curso: selecione Sair do Shellglow de novo para as terminar.**), para que um só clique nunca as termine por engano.

Só ao arrancar, se o cofre ainda não puder ser verificado (por exemplo, o seu porta-chaves ainda está bloqueado), **Continuar sem palavras-passe guardadas** deixa-o entrar sem ele. **Bloquear** volta a tentar o cofre mais tarde.

@index: ecrã de bloqueio; bloquear; desbloquear; bloqueio automático; Bloquear o cofre ao fim de; Sair do Shellglow; bloqueado; Continuar sem palavras-passe guardadas

## O código de recuperação {#vault-recovery}

O código de recuperação é a sua forma de voltar a entrar no cofre se se esquecer da palavra-passe mestra, ou se se perder aquilo que ligava o cofre à sua conta (um computador novo, uma palavra-passe do Windows reposta, um perfil perdido). Tem 52 letras e algarismos e abre o cofre em qualquer computador.

#### Quando é mostrado

O Shellglow mostra **O seu código de recuperação** uma vez, quando o cofre é criado, e de novo sempre que cria um novo. Nunca volta a ser mostrado e o Shellglow nunca o guarda. A janela só fecha com **Já o guardei**, para que um clique ou tecla por engano não o faça perder.

Guarde-o em papel, num local seguro, ou num gestor de palavras-passe. O Shellglow não se oferece para o guardar num ficheiro: quem tivesse esse ficheiro e uma cópia do seu cofre poderia abri-lo. Também não há botão Copiar, porque a área de transferência é partilhada com todos os programas.

#### Usá-lo no ecrã de bloqueio

1. Prima **Esqueceu-a? Use o código de recuperação**.
2. Escreva o código em **Código de recuperação** e prima **Continuar**. Espaços, hífenes e maiúsculas ou minúsculas não importam.
3. Escolha uma **Nova palavra-passe mestra** e escreva-a de novo em **Confirme a nova palavra-passe mestra**.

O cofre abre, de novo ligado a esta conta, com a nova palavra-passe mestra. **Voltar** regressa à palavra-passe mestra. Uma recuperação deixada a meio é esquecida ao fim de dois minutos.

Onde o cofre não pode ser aberto (porque pertence a outra conta, por exemplo), **Restaurar com um código de recuperação** faz o mesmo a partir da mensagem que o Shellglow mostra.

#### Criar um novo

Em **Definições**, **Cofre**, prima **Novo código** na linha **Código de recuperação** e escreva a palavra-passe mestra. O código antigo deixa de funcionar e o conteúdo do cofre é cifrado de novo com uma chave nova, para que uma cópia antiga do ficheiro com o código antigo não consiga ler o que guardar daqui em diante.

A sua organização pode desligar os códigos de recuperação. Nesse caso nenhum é mostrado, e uma palavra-passe mestra perdida não pode ser recuperada.

@index: código de recuperação; esqueci a palavra-passe mestra; Já o guardei; Novo código; restaurar; Restaurar com um código de recuperação

## Definições do cofre {#vault-settings}

Abra **Definições** e depois **Cofre**. Com o cofre aberto, a página começa com:

- **Palavra-passe mestra**, com **Alterar**: escreva a palavra-passe mestra que usa agora e depois a nova, duas vezes. A nova substitui a antiga de imediato.
- **Código de recuperação**, com **Novo código**: consulte [O código de recuperação](#vault-recovery).
- **PIN**, com **Ligar**, ou **Alterar** e **Desligar o PIN**: consulte [O PIN](#vault-pin).

Por baixo:

- **Bloquear o cofre ao fim de (minutos)**: quanto tempo sem uso até o Shellglow se bloquear sozinho, ou **Nunca**.
- **Pedir de novo a palavra-passe mestra após (horas)**: durante quanto tempo depois da palavra-passe mestra o PIN continua a funcionar, e **Nunca expirar** para continuar a funcionar.
- **Pedir a palavra-passe mestra da primeira vez que o Shellglow abre**: ligado de início. Desligado, o PIN também abre o Shellglow no arranque.
- **Manter palavras-passe dos gestores de palavras-passe**: consulte [Gestores de palavras-passe](#managers).
- **Guardar palavras-passe**: se as palavras-passe escritas ao ligar são guardadas no cofre: **Perguntar sempre**, **Sempre** ou **Nunca**. Quando pergunta, a pergunta de início de sessão mostra **Lembrar este início de sessão**.

Uma definição decidida pela sua organização indica-o e não pode ser alterada. Onde a organização impõe um tempo de bloqueio, **Nunca** não é oferecido.

@index: definições do cofre; alterar a palavra-passe mestra; Bloquear o cofre ao fim de; Guardar palavras-passe; Lembrar este início de sessão

## Quando o cofre não pode ser aberto {#vault-problems}

O Shellglow verifica o cofre antes de pedir o que quer que seja. Quando algo está mal, diz o quê, mantém o ficheiro como está e mostra os caminhos possíveis.

- **Este cofre pertence a outra conta**: foi criado para outra conta ou noutro computador, ou aquilo que o ligava à sua conta foi reposto. O Shellglow nunca pede a sua palavra-passe. Escolha **Restaurar com um código de recuperação** para o abrir aqui, ou **Criar um cofre novo**. Um cofre novo nunca apaga o antigo: este é posto de parte, e o seu código de recuperação ainda o pode trazer de volta mais tarde.
- **Não é possível ler o ficheiro do cofre**: foi alterado ou danificado. São oferecidas as mesmas duas escolhas.
- **Este cofre foi criado por um Shellglow mais recente**: atualize o Shellglow para o abrir.
- **Não foi possível verificar o cofre**: no Linux, o seu porta-chaves pode ainda estar bloqueado; no Windows, o sistema não conseguiu responder naquele momento. Desbloqueie o porta-chaves e depois escreva a palavra-passe mestra ou prima **Tentar de novo** em **Definições**, **Cofre**.
- **O ficheiro do cofre desapareceu.** enquanto o Shellglow estava bloqueado: volte a pô-lo no lugar e depois escreva a palavra-passe mestra, ou use o código de recuperação.

Se o problema persistir, consulte [Resolução de problemas](#trouble).

@index: outra conta; cofre danificado; não foi possível verificar o cofre; Shellglow mais recente; porta-chaves bloqueado; problemas do cofre
