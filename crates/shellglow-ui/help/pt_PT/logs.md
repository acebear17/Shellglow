# Registos de sessão {#logs}

Um registo de sessão é um ficheiro com o que apareceu no ecrã de um terminal: as respostas dos comandos, as linhas de comandos, as mensagens. É útil quando precisa de rever o que um servidor disse ou de mostrar a alguém o que aconteceu.

O que escreve nunca é gravado enquanto tal, por isso as palavras-passe que escreve num pedido não ficam no registo. Só fica o que o servidor devolve ao ecrã.

A página **Registos**, com o título **Registos de sessão** no topo, mostra cada registo com o nome da sessão e a data em que começou, do mais recente para o mais antigo. Clique num registo para o ler no painel da direita.

Aqui pode:

- gravar uma sessão: consulte [Gravar uma sessão](#logs-record);
- procurar em todos os registos de uma vez: consulte [Ler e procurar](#logs-find);
- impedir que um registo seja apagado: consulte [Guardar um registo para sempre](#logs-keep);
- eliminar registos e escolher quanto tempo são guardados: consulte [Remover registos](#logs-remove) e [Quanto tempo os registos são guardados](#logs-retention).

@index: registos de sessão; registos; saída do terminal; gravação; página Registos

## Gravar uma sessão {#logs-record}

Há três formas de gravar a saída de um terminal.

- **Agora, para um separador.** Prima **Gravar a saída** na barra por cima do terminal. Uma mensagem diz **A gravar esta sessão** e aparece uma pequena marca vermelha no canto superior direito do terminal. Prima o botão outra vez para parar: **Gravação parada**.
- **Sempre, para um servidor.** Ligue **Gravar a saída** nas definições do servidor. Todas as sessões com esse servidor são gravadas desde o início. Consulte [Adicionar um servidor](#hosts-add).
- **Sempre, para todos os terminais.** Ligue **Registar a saída do terminal** nas [Definições](#settings).

Cada gravação é um ficheiro novo, com o nome feito da data, da hora e da sessão. Os registos vão para a pasta de dados do Shellglow, a menos que escolha outra em **Pasta dos registos do terminal**. Com **Hora nos registos do terminal** ligado (está ligado de início), cada linha começa com a hora a que apareceu.

Se o espaço para registos estiver cheio e não for possível apagar mais nada, a gravação para sozinha. Consulte [Quanto tempo os registos são guardados](#logs-retention).

@index: gravar a saída; começar a gravar; registar a saída do terminal; pasta dos registos; hora nos registos; marca vermelha

## Ler e procurar {#logs-find}

Clique num registo da lista para o ler à direita. As cores e outros códigos de ecrã são retirados, por isso vê texto simples. Num registo muito longo é mostrada a parte final, que costuma ser a que interessa.

Para procurar, escreva em **Procurar em todos os registos**, no topo da página. A partir de duas letras, o Shellglow percorre todos os registos e mostra à direita cada linha encontrada assim:

nome da sessão, número da linha: a própria linha

A lista da esquerda reduz-se aos registos que contêm o texto. Maiúsculas e minúsculas não contam. São mostradas até 200 linhas; escreva mais palavras para afinar a procura. Esvazie a caixa de procura para voltar a ver todos os registos.

Também pode ler os ficheiros de registo em qualquer editor de texto: são ficheiros de texto comuns na pasta dos registos.

@index: procurar registos; encontrar nos registos; Procurar em todos os registos; ler registo; texto do registo

## Guardar um registo para sempre {#logs-keep}

Os registos são apagados passado algum tempo (consulte [Quanto tempo os registos são guardados](#logs-retention)). Para guardar um registo importante, prima **Guardar para sempre**, a estrela ao lado dele. A estrela acende-se e o ícone do registo na lista passa também a ser uma estrela.

Um registo assim marcado nunca é apagado por ser antigo, nem para abrir espaço quando o espaço para registos está cheio. Continua a poder eliminá-lo manualmente.

Prima a estrela outra vez para tirar a marca. O registo volta a seguir as regras habituais.

@index: guardar para sempre; marcar registo; estrela; favorito; proteger registo

## Remover registos {#logs-remove}

Para eliminar um registo, prima **Remover** ao lado dele. O Shellglow pergunta **Eliminar … definitivamente?** com o nome do registo e lembra que **Não é possível anular.** Prima **Eliminar** para confirmar: o ficheiro é apagado do disco e o registo sai da lista.

A sua organização pode exigir que os registos sejam guardados durante um número mínimo de dias. Um registo mais recente do que isso não pode ser eliminado, nem por si nem por ninguém, e o Shellglow avisa se tentar. Consulte [Regras da sua organização](#policies).

@index: remover registo; eliminar registo; não consigo eliminar registo; dias mínimos

## Quanto tempo os registos são guardados {#logs-retention}

O Shellglow arruma os registos sempre que arranca, segundo estas definições nas [Definições](#settings):

- **Apagar registos ao fim de (dias)**: os registos mais antigos do que isto são removidos. De início são 90 dias; 0 guarda-os para sempre.
- **Guardar registos pelo menos (dias)**: os registos mais recentes do que isto nunca são apagados, nem à mão, nem por serem antigos, nem para abrir espaço. De início é 0, ou seja, podem ser apagados a qualquer momento.
- **Espaço para todos os registos (MB)**: quanto podem ocupar todos os registos juntos. De início são 2048 MB; 0 quer dizer sem limite.
- **Quando o espaço estiver cheio**: **Apagar os registos mais antigos** (a primeira opção) abre espaço removendo os mais antigos; **Parar de gravar** para a gravação em vez disso.

Há registos que são sempre poupados:

- os registos marcados com **Guardar para sempre**;
- o registo mais recente de cada servidor, que nunca é apagado por ser antigo.

Se não for possível abrir espaço, a gravação para até eliminar alguns registos ou lhes dar mais espaço.

@index: conservação; apagar registos ao fim de; guardar registos pelo menos; espaço para registos; limpeza de registos; 90 dias
