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

1. Abra, num lado, a pasta para onde quer copiar.
2. No outro lado, escolha os ficheiros ou pastas a copiar.
3. Clique em **Copiar →** (no lado esquerdo) ou **← Copiar** (no lado direito). Também pode clicar com o botão direito e escolher **Copiar**.

Também pode arrastar ficheiros do seu computador (do Explorador do Windows, por exemplo) e largá-los num lado: são copiados para a pasta que esse lado mostra, seja um servidor ou este computador. No Windows, o lado debaixo do ponteiro acende-se antes de largar. Onde o sistema não diz onde está o ponteiro, o Shellglow pergunta, depois de largar, para que lado copiar. Se esse lado ainda estiver a abrir a pasta, ou mostrar outra pasta quando escolher, nada é copiado e o Shellglow diz porquê.

#### A lista de transferências

As transferências aparecem numa lista por baixo dos dois lados. Cada uma diz o que copia, de que sítio para qual, o que está a fazer (**À espera da sua vez**, **A copiar**, **A verificar a cópia**, **Em pausa**, **Interrompida**, **Concluída**, **Ignorado**, **Falhou** ou **Parou antes do fim**), quanto já foi copiado, a que velocidade e quanto tempo falta. Vários ficheiros são copiados ao mesmo tempo (quatro, salvo indicação em contrário nas definições), e as datas de modificação são mantidas.

- **Pausar** e **Retomar** param e continuam uma transferência.
- **Iniciar a seguir** (a seta de uma transferência à espera da sua vez) passa-a para a frente das outras que esperam.
- **Tentar de novo** recomeça uma transferência que falhou ou foi parada. Os ficheiros já copiados são mantidos.
- **Parar** (a cruz de uma transferência ainda em curso) para-a e remove o ficheiro que estava a meio. Fica na lista.
- **Remover da lista** (a cruz de uma transferência terminada) retira só essa transferência, e nenhuma outra. Se falhou, o ficheiro copiado a meio que deixou é eliminado com ela.

Por cima da lista, **Pausar todas**, **Retomar todas**, **Tentar todas de novo** e **Parar todas** atuam em todas as transferências de uma vez; o Shellglow pergunta antes de parar todas. **Limpar concluídas** retira todas as transferências que terminaram bem ou foram ignoradas. As que falharam ou foram paradas ficam, para que as possa tentar de novo.

Retirar uma transferência da lista nunca elimina os ficheiros que copiou.

Uma transferência que termina como **Ignorado** não copiou nada, porque o ficheiro já lá estava e escolheu ignorá-lo. Quando as cópias são verificadas (consulte [as definições de transferência de ficheiros](#settings-file-transfer)), uma transferência concluída diz que a cópia foi verificada, ou **Tamanho verificado**, e uma cópia que não coincide conta como falhada. Se uma transferência falhar enquanto está noutra página, o Shellglow avisa, com **Mostrar** para vir aqui.

#### Quando um ficheiro já lá está

Quando já existe um ficheiro com o mesmo nome onde a cópia vai ficar, o Shellglow pergunta antes de o substituir. A pergunta diz a pasta e o ficheiro, e o tamanho e a data dos dois: o que está a ser copiado e o que já lá está.

- **Substituir** põe o ficheiro novo no lugar do antigo.
- **Manter ambos** mantém o ficheiro antigo e dá ao novo um nome livre, como `nome (1)`.
- **Ignorar** deixa este ficheiro de fora.
- **Parar** para a transferência toda. Nada do que já lá está é alterado.

Quando se copia uma pasta, **Substituir tudo**, **Manter ambos em todos** e **Ignorar tudo** respondem também pelos restantes ficheiros. Uma pasta que já lá está nunca é substituída por um ficheiro: escolha **Manter ambos** ou **Ignorar**. Para lhe perguntarem sempre, mantenha **Confirmar antes de substituir** ligado nas [Definições](#settings-file-transfer).

#### Depois de reiniciar

As transferências por terminar ficam na lista quando fecha o Shellglow. Da vez seguinte que o abrir, o Shellglow diz quantas voltaram, e elas esperam na lista: clique em **Retomar** para continuar. Antes de acrescentar a um ficheiro copiado a meio, o Shellglow volta a abrir os dois sítios, confirma que são o mesmo servidor e a mesma conta, e que o ficheiro e o que já foi copiado não mudaram. Se o ficheiro mudou, pergunta: **Recomeçar** copia o ficheiro outra vez desde o início, **Manter ambos** copia-o com um nome livre, **Ignorar** deixa-o de fora.

Se um servidor já não for o mesmo servidor ou a mesma conta, a transferência diz isso e não continua sozinha: **Retomar mesmo assim…** pergunta primeiro. Parar uma transferência que voltou abre os seus sítios para remover o ficheiro por terminar que deixou; se isso não for possível, o Shellglow pergunta antes de a parar e deixar o ficheiro.

As transferências com um anfitrião que não está guardado (aberto com a ligação rápida) não podem continuar depois de reiniciar. Se fechar o Shellglow enquanto houver transferências destas, ele avisa primeiro.

Se as alterações à lista não puderem ser guardadas, por exemplo porque o disco está cheio, fica um aviso no ecrã até serem guardadas. Entretanto as transferências continuam. Se fechar o Shellglow antes disso, a lista pode estar desatualizada no próximo arranque.

#### Histórico de transferências

Clique em **Histórico** por cima da lista, ou em **Histórico de transferências** quando a lista está vazia, para ver as transferências concluídas que o Shellglow guarda: o que foi copiado, de onde para onde, como terminou, o tamanho e quando. Escreva em **Filtrar** para encontrar uma. **Limpar histórico** esquece-as todas, depois de perguntar. Não elimina nenhum ficheiro copiado nem para nada do que está em curso, à espera ou interrompido. Quantos dias as transferências concluídas são guardadas define-se nas [Definições](#settings-file-transfer).

Ainda não é possível arrastar ficheiros do Shellglow para o ambiente de trabalho: use **Copiar** para este computador.

@index: copiar ficheiros; transferência; enviar; transferir; arrastar e largar; Substituir; Ignorar; Manter ambos; lista de transferências; pausar todas; parar todas; histórico de transferências; limpar histórico; transferência interrompida; retomar; verificação

## Editar ficheiros {#files-edit}

Para editar um ficheiro, faça duplo clique nele, ou escolha-o e clique em **Editar** (o botão do lápis). Abre num separador, ao lado dos seus terminais, quer esteja neste computador quer num servidor.

O separador tem o nome do ficheiro, com o do servidor quando o ficheiro está num servidor, para que dois ficheiros com o mesmo nome em servidores diferentes não se confundam. O mesmo nome está à direita na barra de ferramentas do documento. Um ficheiro que já está aberto é mostrado onde está, não é aberto duas vezes. Um ponto antes do nome assinala alterações por guardar.

Um documento é texto simples. Pode escrever, selecionar, copiar e colar, anular e refazer, procurar (**Ctrl+F**), substituir (**Ctrl+H**) e ir para uma linha (**Ctrl+G**). A barra de ferramentas do documento tem as mesmas ações, e a linha ao fundo mostra onde está o cursor, a codificação do ficheiro e os seus fins de linha. O Shellglow mantém a codificação e os fins de linha que o ficheiro tinha, por isso guardar só muda o que alterou.

Clique com o botão direito num ficheiro para ver as outras formas de o abrir:

- **Editar**: num separador, para o alterar.
- **Ver como texto**: num separador, só para ler.
- **Ver como bytes**: o que o ficheiro contém, byte a byte, para ficheiros que não são texto. Aí nada pode ser alterado.
- **Abrir noutro programa**: num programa do seu computador (veja abaixo).

Um ficheiro que não parece ser texto diz isso e oferece **Mostrar os bytes**. Abrir um ficheiro nunca o executa.

Para começar um documento vazio, ou para abrir um ficheiro deste computador sem a página **Ficheiros**, abra a paleta de comandos e escolha **Novo documento** ou **Abrir um ficheiro para editar**. Numa linha de comandos, **shellglow --edit** seguido de um ficheiro abre-o da mesma forma.

Se preferir que um duplo clique abra os ficheiros nos seus próprios programas, desligue **Abrir ficheiros no Shellglow** em [Definições › Documentos](#settings-documents). **shellglow --edit** passa então a abrir também o ficheiro no programa dele.

#### Guardar

**Ctrl+S** guarda o documento onde está o seu ficheiro: um ficheiro de um servidor volta para o seu servidor. **Ctrl+Shift+S** guarda-o com outro nome neste computador, e o separador passa a pertencer a esse ficheiro. Um documento novo pergunta onde guardar da primeira vez. Não se pode guardar por cima de um ficheiro que está aberto para editar noutro separador.

Se não for possível guardar, uma linha por cima do texto diz porquê e as suas alterações ficam no separador. Escolha **Tentar de novo**, ou **Guardar como** para as guardar neste computador.

#### Quando o ficheiro foi alterado noutro sítio

Antes de guardar, o Shellglow verifica se o ficheiro ainda é o que leu. Se encontrar uma alteração, não guarda: uma linha por cima do texto diz isso e oferece:

- **Substituir o ficheiro**: guarda o seu texto por cima do ficheiro como está agora.
- **Ler de novo**: fica com o ficheiro como está agora. As suas alterações aqui perdem-se.
- **Comparar**: mostra o ficheiro como está guardado ao lado do seu texto, noutro separador, para poder ver antes de escolher (consulte [Comparar ficheiros lado a lado](#files-compare)).
- **Guardar como**: guarda o seu texto noutro ficheiro neste computador.

A cruz fecha a linha e deixa tudo como está. Se o ficheiro já não existir, a linha oferece **Guardar** e **Guardar como**.

Esta verificação pode não detetar uma alteração. E uma alteração que outra pessoa faça depois dela, enquanto o seu texto está a ser guardado, pode ser substituída sem aviso. Isto aplica-se a todos os servidores, incluindo WebDAV, Azure Blob Storage e Google Cloud Storage.

#### Fechar com alterações por guardar

Ao fechar um separador, uma janela ou o Shellglow, aparece primeiro a pergunta **Guardar as alterações a** com o nome do documento: **Guardar**, **Não guardar** ou **Cancelar**. Com vários documentos pergunta uma só vez, por todos: **Guardar tudo**, **Não guardar** ou **Cancelar**. Se não for possível guardar, nada se fecha.

O texto que não está guardado só existe no seu separador, nunca num ficheiro próprio, por isso não pode ser recuperado se o Shellglow parar inesperadamente. Uma área de trabalho guardada lembra-se de que ficheiros estavam abertos, não do que foi escrito neles. Um ficheiro num anfitrião que não está guardado (aberto com a ligação rápida) não é lembrado.

Enquanto o Shellglow está bloqueado, os documentos ficam escondidos, e nada é aberto, guardado ou fechado. Sair nessa altura faz perder o que não está guardado: consulte [O ecrã de bloqueio](#vault-lock).

#### O que a sua organização decide

Abrir um ficheiro de um servidor lê-o, e guardar envia-o de volta. Onde a sua organização desligou as transferências para este computador, os envios ou a alteração de ficheiros em servidores, o ficheiro não é aberto ou não é guardado, e uma mensagem diz isso. Onde é mantido um registo de transferências, cada leitura e cada gravação de um ficheiro de um servidor fica lá.

#### Abrir noutro programa

**Abrir noutro programa** vai buscar uma cópia de um ficheiro de um servidor e abre-a num programa do seu computador. Sempre que a guarda nesse programa, o Shellglow envia as suas alterações para o servidor através da lista de transferências e diz **Alterações enviadas para** o ficheiro.

As edições ativas aparecem no painel **Edições abertas** na página **Ficheiros** e no painel de ficheiros do terminal, mostrando o anfitrião, a pasta e o estado de cada ficheiro. A partir daí pode voltar a abrir o ficheiro no editor, reenviar alterações pendentes ou falhadas, guardar uma cópia neste computador ou fechar a sessão de edição.

Se o Shellglow detetar que alguém alterou ou removeu o ficheiro no servidor enquanto o editava, deixa o ficheiro do servidor como está. Escolha **Resolver…** para decidir entre **Substituir ficheiro do servidor** (ou **Recriar no servidor**), **Manter versão do servidor e recarregar**, **Guardar como novo ficheiro no servidor**, **Guardar uma cópia neste computador** ou **Decidir mais tarde**. Também aqui, a verificação pode não detetar uma alteração, e uma feita depois dela pode ser substituída sem aviso.

A cópia é removida quando fecha a sessão de edição. Se o Shellglow for fechado enquanto existem alterações ainda não enviadas, pergunta antes de sair; as cópias não enviadas ficam na pasta **editing** da [pasta de dados do Shellglow](#trouble-data) e voltam a aparecer em **Edições abertas** no arranque seguinte para que as possa reabrir, enviar, guardar uma cópia ou descartar.

Que programa o abre:

- Os ficheiros simples abrem no programa que o sistema usa para eles.
- Os scripts e outros ficheiros que seriam executados ao abrir (como .bat, .ps1, .sh ou páginas Web) abrem antes num editor de texto simples: o Bloco de Notas, no Windows.
- Os programas nunca são abertos: o Shellglow diz que o ficheiro é um programa, por isso não é aberto aqui.

Os ficheiros deste computador abrem diretamente, da mesma forma.

@index: editar ficheiro; editor de texto; documento; edição remota; guardar no servidor; abrir ficheiro; ver como texto; ver como bytes; hexadecimal; alterações por guardar; ficheiro alterado no servidor; substituir o ficheiro; ler de novo; Bloco de Notas; abrir noutro programa

## Comparar ficheiros lado a lado {#files-compare}

O Shellglow mostra dois ficheiros de texto lado a lado num separador, com as linhas diferentes assinaladas. Os ficheiros podem estar neste computador, num servidor, ou um em cada. Comparar não altera nenhum dos ficheiros.

- Dois ficheiros na mesma pasta: escolha os dois, clique com o botão direito e escolha **Comparar lado a lado**.
- Dois ficheiros em sítios diferentes: clique com o botão direito no primeiro e escolha **Escolher para comparar**. Depois clique com o botão direito no outro, em qualquer dos lados ou noutro servidor, e escolha **Comparar com**: o menu diz o nome do ficheiro que escolheu primeiro.
- Na página **Ferramentas**, [Comparar ficheiros](#tools-compare-files) tem um botão **Lado a lado** para os dois ficheiros indicados nos seus campos.
- Numa linha de comandos, **shellglow --compare-files** seguido de dois ficheiros deste computador.
- Num documento, **Comparar com o que está guardado**, na barra de ferramentas, mostra as suas alterações ao lado do ficheiro tal como está guardado.

O primeiro ficheiro fica à esquerda e o segundo à direita, cada um por baixo do seu nome. A linha por cima deles diz onde estão os dois.

- **F8** ou **Alt+Baixo** vai para a alteração seguinte, **Shift+F8** ou **Alt+Cima** para a anterior. Os botões de seta por cima dos ficheiros fazem o mesmo, ao lado de **Alteração 2 de 5** e dos números de linhas acrescentadas, retiradas e alteradas.
- **Ignorar espaços**, **Ignorar maiúsculas** e **Ignorar fins de linha** deixam essas diferenças de fora.
- **Numa só lista** mostra os dois ficheiros numa só coluna; **Lado a lado** volta a pô-los um ao lado do outro.
- **Copiar esta alteração** e **Copiar toda a comparação** copiam o que vê como texto.
- **Trocar os lados** põe o ficheiro da esquerda à direita.
- **Ler de novo os dois ficheiros** compara os ficheiros como estão agora.

Quando não há nada para mostrar, o separador diz **Sem diferenças**. Um ficheiro que não é texto, ou que é demasiado grande, não é comparado, e o separador diz qual.

Comparar um ficheiro de um servidor lê-o: onde a sua organização desligou as transferências para este computador, não é comparado.

@index: comparar ficheiros; lado a lado; diff; diferenças; alteração seguinte; alteração anterior; trocar os lados; comparar com o que está guardado; F8

## Permissões, mudar o nome e eliminar {#files-permissions}

Clique com o botão direito num ficheiro ou pasta para ver um menu: **Abrir**, **Editar**, **Copiar**, **Mudar o nome**, **Permissões**, **Nova pasta** e **Eliminar**. Um ficheiro tem também **Ver como texto**, **Ver como bytes**, **Abrir noutro programa** e **Escolher para comparar** (consulte [Editar ficheiros](#files-edit) e [Comparar ficheiros lado a lado](#files-compare)).

#### Permissões

A coluna **Permissões** mostra quem pode ler, escrever e executar cada ficheiro, como no Linux (por exemplo **rw-r--r--**). Só aparece nos sítios que têm permissões: servidores SFTP e FTP, e este computador no Linux e no macOS. S3, WebDAV, Azure e Google Cloud Storage não têm, nem as pastas do Windows, por isso aí não há a coluna nem a ação **Permissões**.

Para as alterar, escolha um ou mais ficheiros, clique com o botão direito, escolha **Permissões** e escreva o novo valor com três ou quatro algarismos de 0 a 7. A caixa começa com as permissões atuais dos ficheiros, quando todos têm as mesmas:

- **644**: o dono pode ler e escrever; todos os outros só podem ler.
- **755**: como 644, e todos podem também executá-lo (ou abrir a pasta).
- **600**: só o dono pode ler e escrever.

Só mudam os ficheiros escolhidos, não o que está dentro de uma pasta, e nada mais muda neles: nem o dono, nem as datas. **Cancelar** não muda nada. A sua organização pode proibir alterar permissões em servidores.

#### Mudar o nome e novas pastas

**Mudar o nome** pede o novo nome. **Nova pasta** (também um botão no fundo de cada lado) pede o nome da pasta a criar.

#### Eliminar

Escolha os ficheiros e clique em **Eliminar** (o botão do caixote do lixo), ou escolha **Eliminar** no menu. O Shellglow pergunta se os quer eliminar definitivamente, porque **Não é possível anular.** Os ficheiros que o filtro ou o botão do olho esconde na lista não estão escolhidos, por isso não são eliminados. Quando uma pasta é eliminada, tudo o que está dentro dela também é eliminado, incluindo os ficheiros que não são mostrados.

@index: permissões; chmod; 644; 755; mudar o nome; nova pasta; eliminar ficheiros

## Ficheiros ocultos, filtros e ordenação {#files-hidden}

#### Ficheiros ocultos

No Linux e em sistemas semelhantes, os ficheiros cujo nome começa por um ponto (como **.bashrc**) ficam ocultos. Clique em **Mostrar ficheiros ocultos** (o botão do olho) para os mostrar; aparecem um pouco esbatidos. Clique de novo para os esconder. Cada lado lembra-se da sua escolha. Se os ficheiros ocultos aparecem logo de início é definido nas [Definições](#settings).

#### Filtrar

Escreva parte de um nome na caixa **Filtrar** para mostrar só os ficheiros cujo nome o contém. Limpe a caixa para voltar a ver tudo. Quando o filtro ou o botão do olho esconde um ficheiro escolhido, este deixa de estar escolhido, mesmo depois de voltar a aparecer.

#### Ordenar

Clique no título de uma coluna, **Nome**, **Alterado** ou **Tamanho**, para ordenar por ela. Clique de novo no mesmo título para inverter a ordem. Uma seta ao lado do título mostra como a lista está ordenada.

Numa janela estreita, as colunas **Alterado** e **Permissões** ficam de fora, para dar espaço aos nomes.

@index: ficheiros ocultos; ficheiros com ponto; filtrar; ordenar; colunas; mostrar ficheiros ocultos
