# Reencaminhamento de portas {#forwards}

O reencaminhamento de portas envia tráfego de rede através de uma ligação SSH. Permite-lhe **aceder a um serviço remoto como se estivesse aqui**: uma base de dados que só o servidor vê, uma página Web numa rede interna, ou o contrário.

Na página **Reencaminhamento**, cada reencaminhamento fica guardado como uma regra, pronta a iniciar com um clique. Escolha **Nova regra** para criar uma. A regra pede:

- o tipo de reencaminhamento: **Local**, **Remota** ou **Dinâmica** (explicados nas páginas seguintes);
- um **Nome**, para a reconhecer;
- **Através de**: o servidor SSH por onde passa o tráfego;
- os endereços e portas, que dependem do tipo;
- **Iniciar com o Shellglow**, para arrancar sozinha (consulte [Iniciar automaticamente](#forwards-auto)).

Escolha **Guardar**. A regra aparece na lista, descrita numa linha curta como **localhost:8080 → web → db.internal:5432**.

Clique em **Iniciar** para abrir o túnel. O Shellglow liga-se ao servidor se ainda não estiver ligado, pedindo uma palavra-passe se precisar. Enquanto um reencaminhamento está ativo, tem um ponto verde e diz **À escuta na porta** seguido da porta. Clique em **Parar** para o fechar. Um reencaminhamento também para quando a ligação ao servidor termina.

Cada regra tem também os botões **Duplicar** e **Remover**. Clique numa regra para a alterar.

Também pode criar reencaminhamentos ao ligar: a ligação rápida entende **-L**, **-R** e **-D**, como em **ssh -L 8080:db.internal:5432 anna@web**.

@index: reencaminhamento de portas; túnel; túnel SSH; regra de reencaminhamento; Nova regra; Iniciar; Parar

## Reencaminhamento local {#forwards-local}

Escolha **Local: abrir aqui um serviço remoto** quando um serviço se alcança a partir do servidor, mas não a partir do seu computador.

Por exemplo, uma base de dados em **db.internal**, porta 5432, só se alcança a partir do servidor **web**:

1. Escolha **Nova regra** e depois **Local: abrir aqui um serviço remoto**.
2. Em **Através de**, escolha **web**.
3. Em **Endereço neste computador**, deixe o endereço vazio e escreva uma **Porta** livre, como 5432 ou 15432.
4. Em **Destino**, escreva **db.internal** e a respetiva **Porta**, 5432.
5. Escolha **Guardar** e depois **Iniciar**.

Agora aponte o seu programa para **localhost** e para a porta que escolheu no passo 3. O Shellglow leva o tráfego através de **web** até à base de dados.

Com **Endereço neste computador** vazio, só este computador pode usar o reencaminhamento. Escrever outro endereço deste computador deixaria outros computadores da sua rede usá-lo também, e a sua organização pode não o permitir (consulte [O que a sua organização pode limitar](#forwards-policy)).

@index: reencaminhamento local; -L; chegar a uma base de dados; localhost; Destino; Endereço neste computador

## Reencaminhamento remoto {#forwards-remote}

Escolha **Remota: abrir um serviço daqui ao outro lado** para fazer o contrário: deixar o servidor chegar a um serviço do seu lado.

Por exemplo, para deixar o servidor **web** chegar a um site de teste que está a funcionar no seu computador na porta 3000:

1. Escolha **Nova regra** e depois **Remota: abrir um serviço daqui ao outro lado**.
2. Em **Através de**, escolha **web**.
3. Em **Endereço no servidor**, deixe o endereço vazio e escreva a **Porta** em que o servidor deve ficar à escuta, como 8080. Uma porta 0 deixa o servidor escolher uma.
4. Em **Destino**, escreva **localhost** e **3000**.
5. Escolha **Guardar** e depois **Iniciar**.

Os programas no servidor podem agora abrir **localhost:8080** e chegar ao seu site.

Com **Endereço no servidor** vazio, a porta só fica aberta para o próprio servidor. Se outros computadores lhe podem chegar depende também da configuração do servidor SSH.

@index: reencaminhamento remoto; túnel inverso; -R; Endereço no servidor; expor um serviço local

## Reencaminhamento dinâmico {#forwards-dynamic}

Escolha **Dinâmica: um proxy SOCKS** para criar no seu computador um proxy que envia todas as ligações através do servidor. É útil para navegar numa rede interna como se estivesse sentado junto ao servidor.

1. Escolha **Nova regra** e depois **Dinâmica: um proxy SOCKS**.
2. Em **Através de**, escolha o servidor.
3. Em **Endereço neste computador**, deixe o endereço vazio e escreva uma **Porta**, como 1080.
4. Escolha **Guardar** e depois **Iniciar**.

Aqui não há **Destino**: cada programa decide para onde vai. Configure o seu navegador ou outro programa para usar um proxy SOCKS5 em **localhost**, porta 1080. Os nomes são procurados do outro lado, por isso os nomes internos também funcionam.

Um programa que se liga ao proxy e depois não diz nada é largado ao fim de alguns segundos.

@index: reencaminhamento dinâmico; proxy SOCKS; SOCKS5; -D; navegar através do servidor

## Iniciar automaticamente {#forwards-auto}

Ligue **Iniciar com o Shellglow** numa regra, e esse reencaminhamento arranca sozinho sempre que o Shellglow inicia. Se não conseguir arrancar, por exemplo porque não se chega ao servidor, o Shellglow avisa-o com uma mensagem com o nome da regra.

Os reencaminhamentos continuam a funcionar com a janela fechada se o Shellglow ficar na área de notificação (consulte [A área de notificação e fechar](#start-tray)).

Um reencaminhamento precisa da sua ligação ao servidor. Se o servidor pedir a palavra-passe sempre, o Shellglow pergunta-lhe quando o reencaminhamento arranca. Para arrancar sem perguntas, guarde a palavra-passe [no cofre](#vault) ou use uma chave (consulte [Iniciar sessão](#hosts-sign-in)).

A sua organização pode impedir que os reencaminhamentos arranquem sozinhos. Nesse caso, inicie-os com **Iniciar**, como habitualmente.

@index: iniciar automaticamente; Iniciar com o Shellglow; arranque automático; reencaminhamentos no arranque

## O que a sua organização pode limitar {#forwards-policy}

Se a sua organização gerir o Shellglow, pode limitar o reencaminhamento de portas (consulte [Políticas da empresa](#policies)):

- Pode desligar o reencaminhamento de portas. Iniciar um reencaminhamento diz então que a sua organização desligou o reencaminhamento de portas.
- Pode permitir reencaminhamentos só no endereço do próprio computador. Uma regra que fique à escuta noutro endereço é recusada, com a indicação de que a sua organização só permite reencaminhamentos no endereço deste computador. Deixe o endereço vazio, ou use 127.0.0.1, e funciona.
- Pode impedir que os reencaminhamentos arranquem sozinhos com o Shellglow.

Os programas de IA também podem iniciar e parar reencaminhamentos, mas só se lhes permitir agir (consulte [Acesso de IA](#ai)).

@index: política; organização; reencaminhamento desligado; só no próprio computador; definições geridas
