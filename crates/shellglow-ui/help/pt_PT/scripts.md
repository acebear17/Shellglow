# Scripts {#scripts}

Um script é um pequeno programa, escrito em Lua, que o Shellglow executa por si. Pode ver os seus servidores, ligar-se aos que escolher, executar lá comandos, ler e copiar ficheiros, e pôr numa tabela o que encontrou. O Lua vem com o Shellglow: não há nada para instalar. Os scripts ficam na página **Scripts**, que abre a partir da barra à esquerda.

Há três coisas no Shellglow que se parecem, e cada uma serve para outra coisa:

- Um [excerto](#snippets) é um comando, ou alguns, guardado para que o Shellglow o escreva ou execute por si.
- Uma [macro](#snippets-macros) é uma gravação do que escreveu num terminal, escrita outra vez.
- Um script decide sozinho o que fazer a seguir. Pode comparar respostas, percorrer muitos servidores, pedir-lhe valores e construir um relatório.

A lista mostra primeiro **Os seus scripts**, depois **Primeiros passos** e **Exemplos**, que vieram com o Shellglow. Por baixo de cada nome está o que o script diz de si próprio. Escreva em **Procurar** para reduzir a lista. Clique num script para o abrir num separador. Abrir um script só o mostra: nada é executado enquanto não premir **Executar**.

Cada script tem botões à direita:

- **Executar** abre o script no separador dele e executa-o aí.
- **Mudar o nome** dá-lhe outro nome. O nome do ficheiro também muda.
- **Duplicar** faz uma cópia que é sua. Num script que veio com o Shellglow, o botão chama-se **Guardar como script meu**.
- **Exportar** guarda uma cópia num ficheiro.
- **Remover** elimina-o, depois de perguntar.

No topo da página, **Novo script** começa um script, **Importar** acrescenta um a partir de um ficheiro, **Guia** abre esta página, e **Parar todos** aparece enquanto um script está em execução.

A [paleta de comandos](#start-palette) oferece o mesmo: **Novo script**, **Importar um script**, **Guia de scripts**, **Abrir a pasta dos scripts**, e todos os scripts da lista pelo nome.

@index: scripts; Lua; página Scripts; automatização; biblioteca de scripts; scripts de primeiros passos; exemplos; diferença entre excertos, macros e scripts

## Escrever um script {#scripts-write}

Prima **Novo script**, dê-lhe um nome e escolha por onde começar: **Um script vazio** ou **Executar um comando nos servidores escolhidos**. Prima **Criar**. O script abre num separador, no mesmo editor que qualquer outro ficheiro: consulte [Editar ficheiros](#files-edit). Ctrl+S guarda-o.

Enquanto escreve, o Shellglow lê o script sem o executar. Um erro fica sublinhado e aparece em **Problemas**, por baixo do texto. Quando escreve shellglow. o editor sugere o que vem a seguir e diz para que serve cada função.

As primeiras linhas de um script são comentários que dizem o que ele é. Os mais usados:

- -- @name: como o script se chama na lista.
- -- @description: a linha mostrada por baixo do nome.
- -- @permission: algo que o script precisa que lhe seja permitido, como sessions.execute para executar comandos. Uma linha para cada.
- -- @parameter: um valor que o Shellglow pede antes de o script ser executado: texto, um número, sim ou não, ou um de uma lista.

Os scripts em **Primeiros passos** mostram cada um destes em poucas linhas, e nenhum deles se liga a nada. Não podem ser alterados: prima **Guardar como script meu** para ter uma cópia que pode alterar. Ctrl+Shift+S faz o mesmo com qualquer script, com o que está no editor.

Cada um dos seus scripts é um simples ficheiro .lua na pasta dos scripts do Shellglow. **Abrir a pasta dos scripts**, na paleta de comandos, mostra onde fica. Um ficheiro .lua que lá ponha por si aparece na lista como **Encontrado na pasta dos scripts** e é tratado como um script importado. Quando um ficheiro Lua de outro sítio está aberto num separador, **Adicionar aos meus scripts**, na paleta de comandos, importa-o.

Não escreva palavras-passe num script. O início de sessão de um servidor fica com o servidor: um script liga-se com ele e nunca o vê.

@index: novo script; escrever um script; editor Lua; cabeçalho do script; nome; descrição; permissão; parâmetro; Problemas; pasta dos scripts; ficheiro lua; Guardar como script meu; Adicionar aos meus scripts

## Executar um script {#scripts-run}

Com o separador do script à frente, prima **Executar script** na barra por cima do texto, ou F5. O que é executado é o que o editor tem nesse momento, guardado ou não. Se o script tiver um erro, a linha é mostrada e nada é executado.

Antes de começar, o Shellglow pede o que o script precisa:

- **Os valores**, quando o script tem parâmetros. Um valor que não serve, como um número fora dos limites, é recusado aí, com o motivo ao lado. A execução seguinte parte do que indicou da última vez.
- **Os servidores**, quando o script trabalha em servidores. Assinale-os como na página Excertos. O script só chega aos servidores assinalados para essa execução.

Depois, se o script precisar que lhe seja permitida alguma coisa, o Shellglow pergunta. Consulte [O que um script pode fazer](#scripts-allow).

O que o script escreve aparece em **Saída**, por baixo do texto, com os avisos e os erros assinalados. A linha por cima diz como está a execução: **Em execução**, até onde chegou quando o script o indica, e no fim **Concluído**, **Falhou** ou **Parado**, com o tempo que demorou. O que o script devolve é mostrado como **Resultado**. Uma tabela mostra as primeiras 200 linhas; **Guardar a tabela como CSV**, na paleta de comandos, guarda-a toda.

Quando uma execução falha, a saída diz que tipo de falha foi: um erro no script, um valor que não está certo, algo que não lhe foi permitido, algo desligado aqui, um limite que atingiu, ou que foi parado. Onde foi o próprio script a errar, a linha dele fica assinalada.

#### Parar

Prima **Parar script**, ou Shift+F5. O script termina onde está. Parar não anula o que um servidor já fez. Fechar o separador de um script em execução pergunta primeiro e depois faz parar o script, e fechar o Shellglow também. **Parar todos**, na página Scripts, faz parar todos os scripts.

Um script é executado uma vez de cada vez. Vários scripts podem estar em execução ao mesmo tempo, oito no máximo; os outros esperam pela vez. Um script para sozinho quando está em execução mais tempo, usa mais memória ou escreve mais do que as definições permitem: consulte [Definições dos scripts](#settings-scripting).

Quando o Shellglow está bloqueado, o que um script pergunta é fechado sem resposta, e nenhum script começa até o desbloquear.

@index: executar um script; Executar script; F5; parar um script; Shift+F5; Parar todos; saída do script; Saída; resultado; o script falhou; parâmetros; escolher servidores para um script; guardar a tabela; CSV

## O que um script pode fazer {#scripts-allow}

Um script que só faz contas não precisa de nenhuma permissão. Um que se liga a servidores, executa comandos, ou lê e escreve ficheiros di-lo nas primeiras linhas, e o Shellglow pergunta-lhe antes de algo dele ser executado. A pergunta chama-se **Permitir a execução de …?** e indica cada coisa que o script pede para fazer, os servidores e as pastas neste computador. O que merece um segundo olhar, como executar comandos, fica em destaque.

- **Permitir uma vez** deixa esta execução fazer o que está indicado.
- **Permitir sempre esta versão** faz o mesmo e não volta a perguntar enquanto o script ficar exatamente como está. Mude uma letra e volta a perguntar.
- **Não permitir** não executa nada.

O Shellglow limita o script ao que permitiu. Quando um script em execução tenta chegar a um servidor ou a uma pasta que não fazia parte disso, o Shellglow para aí e pergunta: **Permitir nesta execução**, **Permitir isto uma vez** ou **Não permitir**.

Um script também lhe pode perguntar alguma coisa enquanto está em execução: um valor, uma escolha, um ficheiro. Essa pergunta é desenhada pelo Shellglow e o título dela indica o script. Não escreva aí palavras-passe: o script lê o que responder.

Seja o que for que permita, um script nunca vê palavras-passe, chaves nem mais nada do cofre. Não pode iniciar programas neste computador, não chega às pastas do próprio Shellglow e só chega à rede através dos seus servidores.

Um script que importou, ou que foi encontrado na pasta de scripts, é sujeito às mesmas perguntas e só é executado num processo próprio que o sistema mantém afastado do resto deste computador. Onde o Shellglow tem esse processo, os seus próprios scripts também são executados nele. Num sistema em que o Shellglow não tem um processo assim, um script importado não é executado, e di-lo.

@index: permissões dos scripts; permitir um script; Permitir uma vez; Permitir sempre esta versão; Não permitir; o que os scripts podem fazer; perguntas dos scripts; segurança dos scripts; script importado; palavras-passe e scripts

## Importar e exportar {#scripts-share}

Prima **Importar** e escolha um ficheiro .lua. O Shellglow copia-o para os seus scripts, marca-o como **Importado** e abre-o para o ler. Nada dele é executado. Se já tiver um script com esse nome, o Shellglow pergunta; **Manter ambos** dá outro nome ao novo.

**Exportar** guarda uma cópia de um script onde escolher. A cópia é o texto do script e mais nada: sem respostas, sem aprovações, sem saída.

Um script é texto, até 1 MiB. Um ficheiro que não é texto é recusado.

@index: importar um script; exportar um script; partilhar um script; Manter ambos; Importado

## Definições e a sua organização {#scripts-rules}

Em **Definições**, a página **Scripts** indica quanto tempo um script pode estar em execução, quanto pode usar e o que se guarda das execuções terminadas. Consulte [Definições dos scripts](#settings-scripting).

A sua organização pode desligar os scripts, ou partes deles: escrever novos, alterá-los, importar, exportar, executar comandos em servidores, chegar a ficheiros. Também pode exigir que os scripts estejam assinados. O que está desligado di-lo no sítio onde o usaria. Consulte [Regras da sua organização](#policies).

@index: definições dos scripts; scripts desligados; scripts assinados; limites dos scripts
