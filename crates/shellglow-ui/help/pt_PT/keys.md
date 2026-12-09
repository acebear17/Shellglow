# Chaves e credenciais {#keys}

A página **Chaves**, com o título **Chaves e credenciais** no topo, reúne tudo o que o Shellglow usa para provar quem é o utilizador, e os servidores que já aprendeu a reconhecer. Abra-a a partir da barra à esquerda.

Tem quatro partes:

- **Chaves**: as suas chaves SSH. Uma chave inicia sessão sem palavra-passe. Consulte [Criar uma chave](#keys-make) e [Importar uma chave](#keys-import).
- **Credenciais**: nomes de utilizador guardados com as respetivas palavras-passe, que vários servidores podem partilhar. Consulte [Credenciais](#keys-signins).
- **Servidores conhecidos**: os servidores cuja identidade aceitou. Consulte [Servidores conhecidos](#keys-known).
- **Gestores de palavras-passe**: se os gestores de palavras-passe que usa estão acessíveis. Consulte [Gestores de palavras-passe nesta página](#keys-managers).

As partes secretas, como chaves privadas e palavras-passe, ficam no cofre cifrado do Shellglow ou no seu gestor de palavras-passe. Nunca são mostradas nesta página. Consulte [O cofre](#vault).

@index: chaves; chaves SSH; credenciais; Chaves e credenciais; servidores conhecidos; identidades

## Criar uma chave {#keys-make}

Para criar uma nova chave SSH:

1. Prima **Nova chave** no topo da página **Chaves**.
2. Escreva um **Nome**, para a reconhecer mais tarde (por exemplo, Portátil do trabalho).
3. Escolha um **Tipo**: **Ed25519** (o primeiro, e uma boa escolha para quase toda a gente), **ECDSA P-256**, **ECDSA P-384**, **ECDSA P-521** ou **RSA 4096**. Escolha RSA só para um servidor antigo que não aceite mais nada.
4. Se quiser, escreva uma **Frase-passe (opcional)**. Ela tranca a chave, para que uma cópia não sirva de nada sem a frase-passe.
5. Prima **Criar chave**.

A nova chave aparece na lista **Chaves**, com o tipo e a impressão digital (um código curto que a identifica). A parte privada vai para o cofre; só a parte pública fica à vista.

A seguir, coloque a chave nos servidores onde quer iniciar sessão: consulte [Colocar uma chave num servidor](#keys-send). Depois escolha-a no campo **Chave** do servidor: consulte [Adicionar um servidor](#hosts-add).

Para eliminar uma chave, prima **Remover** ao lado dela. Uma mensagem permite anular durante alguns instantes.

@index: nova chave; criar chave; gerar chave; Ed25519; RSA; ECDSA; frase-passe; impressão digital

## Importar uma chave {#keys-import}

Se já tem um ficheiro de chave privada SSH, por exemplo criado com o ssh-keygen, pode trazê-lo para o Shellglow.

1. Prima **Importar chave** no topo da página **Chaves**.
2. Escolha o ficheiro da chave privada (não o que termina em .pub).

A chave fica com o nome do ficheiro e a parte privada é guardada no cofre. O ficheiro original fica onde estava.

Uma chave protegida por frase-passe continua protegida: o Shellglow pede a frase-passe quando a chave é usada. Como a chave está trancada, o Shellglow não consegue ler a parte pública ao importá-la, por isso a linha dela na lista não mostra impressão digital, e copiar a chave pública ou colocá-la num servidor não funciona. Para uma chave assim, use o ficheiro .pub que veio com ela.

@index: importar chave; ficheiro de chave privada; ssh-keygen; id_ed25519; id_rsa; frase-passe

## Copiar a chave pública {#keys-copy}

A parte pública de uma chave pode ser partilhada sem perigo: é o que um servidor precisa para deixar entrar a chave.

Para a copiar, prima **Copiar chave pública** ao lado da chave, ou simplesmente clique na linha da chave. A chave pública fica na área de transferência como uma linha de texto, pronta a colar no ficheiro authorized_keys de um servidor, num painel de controlo web ou numa mensagem para quem gere o servidor.

Para que seja o Shellglow a colocar a chave num servidor, consulte [Colocar uma chave num servidor](#keys-send).

@index: copiar chave pública; chave pública; authorized_keys; área de transferência; partilhar chave

## Colocar uma chave num servidor {#keys-send}

O Shellglow pode acrescentar uma chave a um servidor por si, para que daí em diante inicie sessão com ela.

1. Prima **Colocar num servidor** ao lado da chave.
2. Na caixa que se abre (com o título **Ligar**), escreva o nome de um servidor guardado, exatamente como aparece na sua lista, ou o endereço dele.
3. Prima OK.

O Shellglow liga-se a esse servidor da forma habitual (com a palavra-passe, por exemplo) e acrescenta a chave pública ao ficheiro .ssh/authorized_keys da sua pasta pessoal nesse servidor. Cria a pasta e o ficheiro se for preciso, com permissões que só o utilizador pode ler, e não acrescenta a chave duas vezes. No fim aparece **Chave adicionada a** seguido do nome do servidor.

Se o nome não corresponder a nenhum servidor guardado, nada acontece. Funciona com servidores que usam uma shell do tipo Unix, como Linux, BSD ou macOS.

@index: colocar num servidor; instalar chave; copiar chave para o servidor; ssh-copy-id; authorized_keys

## Credenciais {#keys-signins}

Uma credencial é um nome de utilizador com a respetiva palavra-passe, guardado uma vez e usado por quantos servidores quiser. Quando a palavra-passe muda, altera-a num só sítio.

Para adicionar uma, prima **Nova credencial** e preencha:

- **Nome**: como aparece nas listas. Se ficar vazio, é usado o nome de utilizador.
- **Nome de utilizador**: o nome com que inicia sessão.
- **Palavra-passe ou referência como op://vault/item/password**: a própria palavra-passe, que vai para o cofre do Shellglow, ou uma referência para o sítio onde ela está no seu gestor de palavras-passe. Pode deixá-lo vazio.

Prima **Guardar**. A credencial aparece em **Credenciais**, com o nome de utilizador. Para a usar, escolha-a no campo **Credencial** de um servidor (consulte [Adicionar um servidor](#hosts-add)).

Prima **Remover** ao lado de uma credencial para a eliminar; uma mensagem permite anular. Para os gestores de palavras-passe, consulte [Gestores de palavras-passe](#managers).

@index: credenciais; nova credencial; identidades; palavra-passe guardada; nome de utilizador; referência de palavra-passe

## Servidores conhecidos {#keys-known}

Da primeira vez que se liga a um servidor, o Shellglow mostra a impressão digital dele e pergunta se confia nele. Se responder que sim, o servidor é acrescentado a **Servidores conhecidos**, com o nome e a impressão digital. Da próxima vez, o Shellglow confirma que o servidor continua a ter a mesma chave, o que o protege de alguém que se faça passar por ele.

Se a chave de um servidor conhecido mudar, o Shellglow avisa e não se liga sem a sua concordância. Uma chave pode mudar por um bom motivo (o servidor foi reinstalado) ou por um mau motivo, por isso confirme com quem o gere. Consulte [Problemas ao ligar](#trouble-connect).

Prima **Esquecer** ao lado de um servidor para o retirar da lista; uma mensagem permite anular. A ligação seguinte volta a perguntar, como na primeira visita. Faça isto quando souber que um servidor foi refeito e a chave dele mudou.

@index: servidores conhecidos; known hosts; chave do servidor; chave de anfitrião; impressão digital; esquecer servidor

## Gestores de palavras-passe nesta página {#keys-managers}

O painel **Gestores de palavras-passe**, em baixo à direita, mostra cada gestor de palavras-passe ativo, com um visto quando o Shellglow lhe consegue chegar e um sinal de aviso quando não consegue, mais uma nota curta a explicar porquê.

Se nenhum estiver configurado, diz **Nenhum configurado.** e oferece **Configurar nas Definições**. Caso contrário, o botão diz **Alterar nas Definições**. Ambos abrem as definições dos gestores de palavras-passe.

A forma de ligar o 1Password, o Bitwarden, o Passbolt e outros está explicada em [Gestores de palavras-passe](#managers).

@index: gestores de palavras-passe; 1Password; Bitwarden; Passbolt; Alterar nas Definições
