# Ficheiros {#files}

A página **Ficheiros** é um explorador de ficheiros com dois lados, para copiar ficheiros entre o seu computador e um servidor, ou entre dois servidores.

Cada lado pode mostrar este computador ou qualquer dos seus servidores que ofereça ficheiros: servidores SSH, SFTP, FTP, S3, WebDAV, Azure Blob Storage e Google Cloud Storage. Para abrir logo os ficheiros de um servidor, escolha **Ficheiros neste servidor** no menu do servidor, na página **Servidores**; o servidor abre no lado direito.

Também pode ver os ficheiros de um servidor ao lado do seu terminal (consulte [Ficheiros ao lado de um terminal](#terminal-files)).

A sua organização pode desligar o explorador de ficheiros.

@index: ficheiros; explorador de ficheiros; SFTP; FTP; S3; WebDAV; Azure; Google Cloud Storage; gestor de ficheiros

## Os dois lados {#files-sides}

No topo de cada lado há uma lista de sítios: **Este computador** e os seus servidores. Escolha um para ver os ficheiros dele. Se o servidor pedir uma palavra-passe ou uma chave de servidor, o Shellglow pergunta-lhe, como faz para um terminal.

Por baixo da lista:

- **Subir** vai para a pasta acima, e **Atualizar** volta a ler a pasta.
- **Mostrar ficheiros ocultos** mostra ou esconde os ficheiros ocultos (consulte [Ficheiros ocultos, filtros e ordenação](#files-hidden)).
- A caixa **Pasta** mostra onde está. Escreva outra pasta e prima **Enter** para lá ir.
- A caixa **Filtrar** mostra só os nomes que contêm o que escrever.

Faça duplo clique numa pasta para a abrir, e duplo clique num ficheiro para o editar (consulte [Editar ficheiros](#files-edit)). As ligações levam ao sítio para onde apontam.

Clique num ficheiro para o escolher. Mantenha **Ctrl** premido e clique para escolher vários, ou **Shift** para escolher uma sequência. O fundo do lado mostra quantos itens há, ou quantos estão escolhidos.

Com o teclado, prima **Tab** até uma lista ter o teclado. As setas, **Home**, **End**, **Page Up** e **Page Down** movem-se na lista e escolhem o ficheiro onde está. Mantenha **Shift** premido para escolher uma sequência, ou **Ctrl** para se mover sem escolher e prima **Espaço** para juntar um. **Enter** abre, **Delete** elimina (o Shellglow pergunta primeiro) e a tecla **Menu** ou **Shift+F10** abre o menu. Os títulos das colunas também se alcançam com **Tab**.

Se uma pasta não puder ser lida, o lado diz **Não foi possível abrir esta pasta**, com o motivo e **Tentar de novo**.

@index: dois lados; sítios; Este computador; Subir; Atualizar; Pasta; escolher ficheiros

## Copiar e transferências {#files-transfers}

Para copiar ficheiros de um lado para o outro:

1. Abra, num dos lados, a pasta para onde quer copiar.
2. No outro lado, escolha os ficheiros ou pastas a copiar.
3. Clique em **Copiar →** (no lado esquerdo) ou **← Copiar** (no lado direito). Também pode clicar com o botão direito e escolher **Copiar**.

Também pode arrastar ficheiros do seu computador (do Explorador do Windows, por exemplo) e largá-los na janela: são copiados para o lado que mostra um servidor. Se nenhum dos lados mostrar um, o Shellglow pede para abrir primeiro um servidor num dos lados.

#### A lista de transferências

As transferências aparecem numa lista por baixo dos dois lados, cada uma com uma barra de progresso. São copiados vários ficheiros ao mesmo tempo (quatro, a não ser que as definições digam outra coisa), e as datas de modificação são mantidas.

- **Pausar** e **Retomar** param e continuam uma transferência.
- **Tentar de novo** recomeça uma que falhou.
- **Parar** (a cruz de uma transferência ainda em curso) para-a. Ela fica na lista.
- **Remover da lista** (a cruz de uma transferência que terminou) tira essa transferência, e nenhuma outra. Se falhou, o ficheiro meio copiado que deixou é apagado com ela.
- **Limpar concluídas**, no topo da lista, tira todas as transferências que terminaram bem. As que falharam ou foram paradas ficam, para as poder tentar de novo.

Tirar uma transferência da lista nunca apaga os ficheiros que ela copiou.

As transferências por terminar ficam na lista quando fecha o Shellglow. Da próxima vez que o abrir, estão em pausa: clique em **Retomar** para continuar. Antes de completar um ficheiro copiado a meio, o Shellglow verifica se o ficheiro e o servidor ainda são os mesmos. Se não forem, pergunta: **Recomeçar** copia o ficheiro de novo desde o início, **Ignorar** deixa-o de fora.

Se não for possível guardar as alterações à lista, por exemplo porque o disco está cheio, um aviso permanece no ecrã até serem guardadas. Entretanto, as transferências continuam. Se fechar o Shellglow antes disso, a lista pode estar desatualizada no próximo arranque.

Quando já existe um ficheiro com o mesmo nome, o Shellglow pergunta: **Substituir**, **Manter ambos** (o novo passa a chamar-se `nome (1)`) ou **Ignorar**. Quando são copiados vários ficheiros, **Substituir tudo** e **Ignorar tudo** respondem também pelos restantes.

Também pergunta quando uma pasta tem o nome de um ficheiro que já lá está, ou o contrário. Uma pasta que já lá está nunca é substituída por um ficheiro: escolha **Manter ambos** ou **Ignorar**.

Ainda não é possível arrastar ficheiros do Shellglow para o seu ambiente de trabalho: use antes **Copiar** para este computador.

@index: copiar ficheiros; transferência; enviar; transferir; arrastar e largar; Substituir; Ignorar; lista de transferências

## Editar ficheiros {#files-edit}

Para editar um ficheiro num servidor, faça duplo clique nele, ou escolha-o e clique em **Editar** (o botão do lápis).

O Shellglow vai buscar uma cópia e abre-a num programa do seu computador. Sempre que a guarda nesse programa, o Shellglow envia as suas alterações para o servidor através da lista de transferências e diz **Alterações enviadas para** o ficheiro.

As edições ativas aparecem no painel **Edições abertas** na página **Ficheiros** e no painel de ficheiros do terminal, mostrando o anfitrião, a pasta e o estado de cada ficheiro. A partir daí pode voltar a abrir o ficheiro no editor, reenviar alterações pendentes ou falhadas, guardar uma cópia neste computador ou fechar a sessão de edição.

Se alguém alterou ou removeu o ficheiro no servidor enquanto o editava, a sua gravação não é enviada, para que nenhuma das versões se perca. Escolha **Resolver…** para decidir entre **Substituir ficheiro do servidor** (ou **Recriar no servidor**), **Manter versão do servidor e recarregar**, **Guardar como novo ficheiro no servidor**, **Guardar uma cópia neste computador** ou **Decidir mais tarde**.

A cópia é removida quando fecha a sessão de edição. Se o Shellglow for fechado enquanto existem alterações ainda não enviadas, pergunta antes de sair; as cópias não enviadas ficam na pasta **editing** da [pasta de dados do Shellglow](#trouble-data) e voltam a aparecer em **Edições abertas** no arranque seguinte para que as possa reabrir, enviar, guardar uma cópia ou descartar.

#### Que programa o abre

- Os ficheiros simples abrem no programa que o sistema usa para eles.
- Os scripts e outros ficheiros que seriam executados ao abrir (como .bat, .ps1, .sh ou páginas Web) abrem antes num editor de texto simples: o Bloco de Notas, no Windows.
- Os programas nunca são abertos: o Shellglow diz que o ficheiro é um programa, por isso não é aberto aqui.

Os ficheiros deste computador abrem diretamente, da mesma forma.

@index: editar ficheiro; edição remota; Bloco de Notas; editor de texto; guardar no servidor; abrir ficheiro

## Permissões, mudar o nome e eliminar {#files-permissions}

Clique com o botão direito num ficheiro ou pasta para ver um menu: **Abrir**, **Editar**, **Copiar**, **Mudar o nome**, **Permissões**, **Nova pasta** e **Eliminar**.

#### Permissões

A coluna **Permissões** mostra quem pode ler, escrever e executar cada ficheiro, como no Linux (por exemplo **rw-r--r--**). Para as alterar, escolha o ficheiro, clique com o botão direito, escolha **Permissões** e escreva o novo valor com três algarismos:

- **644**: o dono pode ler e escrever; todos os outros só podem ler.
- **755**: como 644, e todos podem também executá-lo (ou abrir a pasta).
- **600**: só o dono pode ler e escrever.

#### Mudar o nome e novas pastas

**Mudar o nome** pede o novo nome. **Nova pasta** (também um botão no fundo de cada lado) pede o nome da pasta a criar.

#### Eliminar

Escolha os ficheiros e clique em **Eliminar** (o botão do caixote do lixo), ou escolha **Eliminar** no menu. O Shellglow pergunta se os quer eliminar definitivamente, porque **Não é possível anular.**

@index: permissões; chmod; 644; 755; mudar o nome; nova pasta; eliminar ficheiros

## Ficheiros ocultos, filtros e ordenação {#files-hidden}

#### Ficheiros ocultos

No Linux e em sistemas semelhantes, os ficheiros cujo nome começa por um ponto (como **.bashrc**) ficam ocultos. Clique em **Mostrar ficheiros ocultos** (o botão do olho) para os mostrar; aparecem um pouco esbatidos. Clique de novo para os esconder. Cada lado lembra-se da sua escolha. Se os ficheiros ocultos aparecem logo de início é definido nas [Definições](#settings).

#### Filtrar

Escreva parte de um nome na caixa **Filtrar** para mostrar só os ficheiros cujo nome o contém. Limpe a caixa para voltar a ver tudo.

#### Ordenar

Clique no título de uma coluna, **Nome**, **Alterado** ou **Tamanho**, para ordenar por ela. Clique de novo no mesmo título para inverter a ordem. Uma seta ao lado do título mostra como a lista está ordenada.

Numa janela estreita, as colunas **Alterado** e **Permissões** ficam de fora, para dar espaço aos nomes.

@index: ficheiros ocultos; ficheiros com ponto; filtrar; ordenar; colunas; mostrar ficheiros ocultos
