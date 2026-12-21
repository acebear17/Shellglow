# Políticas da organização {#policies}

Uma organização pode preparar o Shellglow para as pessoas que o usam: escolher definições por elas, bloquear algumas, limitar o que os programas de IA podem fazer, dar uma lista de servidores e acrescentar o seu próprio nome e logótipo. Estas escolhas chamam-se políticas. São definidas por um administrador, nunca a partir do Shellglow.

Há dois tipos:

- As políticas **geridas** decidem uma definição. Esta mostra **Gerido pela sua organização** (ou **Gerido por** e o nome dela) e não pode ser alterada no Shellglow.
- As políticas **recomendadas** só escolhem o valor inicial. A definição mostra **Recomendado pela sua organização** e pode alterá-la na mesma em **Definições**. **Usar o recomendado** volta a ele.

As políticas podem ser definidas para o computador inteiro ou para uma pessoa. Quase todas as definições do Shellglow podem ser definidas por política, e algumas, como as regras do cofre e a lista de gestores de palavras-passe permitidos, só por política.

Uma organização também pode desativar funções inteiras: o reencaminhamento, os excertos, as macros, os scripts e a abertura de ficheiros por SFTP. Os botões ficam então a cinzento, e a página ou o botão diz isso mesmo e quem o decidiu. O que guardou mantém-se.

Um valor que o Shellglow não consegue usar (fora dos limites, mal escrito, um logótipo demasiado grande) é ignorado e indicado como tal. Nunca impede o Shellglow de arrancar.

Só uma política gerida que desliga as atualizações impede o Shellglow de se atualizar sozinho; as outras políticas deixam as atualizações como estão. Consulte [Atualizações geridas pela sua organização](#updates-managed).

@index: políticas; organização; gerida; recomendada; administrador; Gerido pela sua organização; Política de Grupo

## Que valor se aplica {#policies-order}

O Shellglow usa o primeiro destes que estiver definido:

1. Política gerida para o computador.
2. Política gerida para a pessoa.
3. A sua própria definição.
4. Política recomendada para o computador.
5. Política recomendada para a pessoa.
6. O valor predefinido do Shellglow.

#### O acesso de IA é diferente

No acesso de IA, todas as políticas geridas definidas se aplicam ao mesmo tempo, e cada uma só pode tornar as coisas mais rigorosas do que a sua própria definição: uma **Permissão máxima de IA** mais baixa, menos programas de IA, servidores, ferramentas ou pastas, mais comandos que a IA nunca pode executar, ou menos tempo até o acesso de IA se desligar sozinho. Uma política pode desligar o acesso de IA, mas nunca ligá-lo: só o utilizador o pode ligar. Uma regra que não possa ser lida desliga o acesso de IA. Consulte [Regras](#ai-rules).

O mesmo vale para o que os programas de IA fazem sozinhos:

- **Quanto os programas de IA fazem sozinhos** (ai_access.autonomy): como política, é o perfil mais alto que as pessoas podem usar, também quando elevam um durante algum tempo. Os valores são **assisted**, **semi** e **full**.
- Elevar um perfil durante algum tempo (ai_access.elevation_allowed, não aparece nas Definições): uma política pode proibi-lo, nunca permiti-lo. **Elevar um perfil no máximo durante (minutos)** (ai_access.elevation_minutes) só pode ficar mais curto.
- Os limites (ai_access.window_minutes, ai_access.max_changes_per_window, ai_access.max_changes_per_minute, ai_access.max_failures e ai_access.max_hosts): cada um só pode ficar mais baixo.
- Formas como os programas de IA podem trabalhar (ai_access.session_handling_allowed, não aparece nas Definições): quais de **background**, **dedicated** e **ask** as pessoas podem escolher em **Gestão das sessões de IA**. Deixe **background** de fora para que todos os comandos sejam mostrados. Deixe só **dedicated** para dar a cada programa um separador próprio. Quando a escolha de uma pessoa não está na lista, é usada a forma mais visível que lá esteja: dedicated, depois ask, depois background. Indique **background** ou **dedicated** com **ask**: **ask** sozinho não deixa nada para escolher, e os programas de IA deixam de poder executar comandos ou excertos.
- **Permitir-me partilhar os meus terminais com programas de IA** (ai_access.share_terminals): uma política pode desligá-lo, nunca ligá-lo.

As outras definições dos terminais de IA (ai_terminals.handling, ai_terminals.focus_new, ai_terminals.reuse, ai_terminals.keep_open e ai_terminals.activity_marks) seguem a ordem habitual acima. Consulte [Perfis](#ai-profile), [Limites e pausa](#ai-limits) e [Onde trabalham os programas de IA](#ai-where).

Quem já usava o acesso de IA antes de haver perfis, e ainda não escolheu nenhum, trabalha sem perfil e sem limites. Para essas pessoas, o perfil mais alto de uma política aplica-se de imediato, e um limite de uma política gerida aplica-se sempre. Um limite recomendado só se aplica quando escolherem um perfil.

Uma política recomendada só torna mais rigoroso o valor inicial, e pode alterá-lo.

Algumas listas de segurança funcionam da mesma forma, como os algoritmos SSH que o Shellglow pode propor: uma política só pode retirar elementos delas.

#### Os valores têm de ser exatos

Os valores têm de ser escritos exatamente como a explicação da política os mostra: a ortografia, os hífenes, os traços inferiores e as maiúsculas e minúsculas contam. Numa lista com valores fixos, uma única entrada errada faz o Shellglow ignorar toda a política, e não só essa entrada. A política fica então sem efeito: o que devia limitar não é limitado por ela. As outras políticas e as suas próprias definições continuam a aplicar-se, e o Shellglow abre na mesma.

É com o Claude que é mais fácil errar:

- **Programas de IA permitidos** (ai_access.allowed_programs): **claude-code** é o Claude Code e **claude** é o Claude Desktop.
- Aplicações de IA que o Assistente IA pode usar (ai_assist.allowed_providers): **claude_code** é o Claude Code. O Claude Desktop não está disponível aí.

Por exemplo, para que só o Claude Code e o Codex possam aceder ao Shellglow através de MCP, defina **Programas de IA permitidos** como **claude-code** e **codex**, cada um na sua linha, e desligue **Permitir assistentes na web** (ai_access.web_allowed): a lista não limita os assistentes na web. Depois confirme que ambas as políticas estão **Em vigor** e não **Ignorada**: consulte [Ver as políticas em vigor](#policies-see).

Isso não limita o Assistente IA, que tem a sua própria lista (ai_assist.allowed_providers) e pode ser desligado (ai_assist.enabled). Os programas distinguem-se por uma chave nas suas próprias definições, que outro software executado por si pode ler: a lista afasta programas não aprovados, mas não protege contra software malicioso.

O perfil e as formas como os programas de IA podem trabalhar também têm valores fixos: **assisted**, **semi** e **full** em ai_access.autonomy, e **background**, **dedicated** e **ask** em ai_access.session_handling_allowed. Um valor escrito de outra forma, como semi-autonomous, faz o Shellglow ignorar essa política, e então ela não limita nada.

@index: precedência; que valor se aplica; política do computador; política do utilizador; política de acesso de IA; só torna mais rigoroso; valores exatos; política mal escrita; claude-code; claude_code; perfil mais alto; política dos limites de IA; ai_access.autonomy; ai_access.session_handling_allowed

## No Windows {#policies-windows}

No Windows, as políticas ficam no registo:

- Geridas, para o computador: **HKEY_LOCAL_MACHINE\SOFTWARE\Policies\Shellglow**.
- Geridas, para a pessoa: **HKEY_CURRENT_USER\SOFTWARE\Policies\Shellglow**.
- Recomendadas: a chave **Recommended** dentro de cada uma destas.

Cada valor tem o nome da chave da definição (por exemplo **updates.check**). Ligado e desligado, e os números, são valores DWORD (1 é ligado, 0 é desligado); o texto é REG_SZ; uma lista é REG_MULTI_SZ.

O Shellglow traz um modelo administrativo, **shellglow.admx** com o respetivo **.adml** em inglês, para que as políticas possam ser definidas com a Política de Grupo ou o Microsoft Intune sem editar o registo.

#### Valores iniciais a partir do instalador

Quando o instalador do Windows instala para todos os utilizadores do computador, aceita três propriedades, SHELLGLOW_UPDATES_CHECK, SHELLGLOW_AI_ACCESS e SHELLGLOW_LANGUAGE, e escreve-as como política recomendada para o computador: cada pessoa pode escolher outra coisa. Quando instala para uma só pessoa, ignora-as, porque uma conta normal não pode escrever políticas: defina-as antes pela Política de Grupo. Uma instalação silenciosa é só para uma pessoa, a não ser que a linha de comandos tenha ALLUSERS=1.

@index: registo do Windows; ADMX; ADML; Política de Grupo; Intune; HKEY_LOCAL_MACHINE; propriedades do MSI; ALLUSERS

## No Linux e no macOS {#policies-linux}

No Linux e no macOS, as políticas são ficheiros JSON:

- Geridas: **/etc/shellglow/policies/managed/**, qualquer ficheiro terminado em **.json**.
- Recomendadas: **/etc/shellglow/policies/recommended/**, qualquer ficheiro terminado em **.json**.

Cada ficheiro contém um objeto JSON cujos nomes são as chaves das definições, como **"updates.check": false**. Os ficheiros são lidos por ordem do nome, e um ficheiro posterior ganha a um anterior. Os limites são a exceção: um ficheiro posterior pode apertá-los, nunca alargá-los. As listas de pastas são comparadas nome a nome, por isso indique as mesmas pastas em cada uma. O Shellglow traz um esquema JSON para estes ficheiros, para os verificar antes de serem distribuídos.

Estas pastas só devem poder ser alteradas por administradores, para que as pessoas não possam mudar as suas próprias políticas geridas. As pastas e os ficheiros têm de pertencer ao root, e nem o grupo nem os outros utilizadores podem escrever neles. O Shellglow assinala tudo o resto e não o utiliza.

O Flatpak lê as mesmas pastas, do computador em que corre. Uma pessoa pode retirar esse acesso ao seu próprio Flatpak com **flatpak override**: o Shellglow indica então que as políticas não podem ser lidas, mas não as consegue aplicar. Onde as políticas tenham de ser cumpridas, instale o `.deb` ou o `.rpm`.

@index: políticas no Linux; políticas no macOS; JSON; /etc/shellglow/policies; pasta managed; pasta recommended

## Ver as políticas em vigor {#policies-see}

Para ver o que a sua organização decidiu:

1. Abra **Definições** e depois **Acerca**.
2. Prima **Políticas**. O botão só aparece quando há pelo menos uma política definida.

**Políticas** lista todos os valores definidos por uma política: a chave e o valor, de onde vem (**Gerida para este computador**, **Gerida para si**, **Recomendada para este computador** ou **Recomendada para si**) e o que lhe aconteceu:

- **Em vigor**: o Shellglow usa-a.
- **Sem efeito: uma política mais forte decide**, com a origem que ganha.
- **Sem efeito: escolheu outro valor**, para um valor recomendado que alterou.
- **Ignorada**, com o motivo, quando o valor não pode ser usado.

Prima **Voltar** para regressar a **Acerca**. As definições decididas por uma política também o indicam nas próprias páginas das **Definições**.

@index: Políticas; Acerca; políticas em vigor; Em vigor; Ignorada; Gerida para este computador

## O nome e o logótipo da sua organização {#policies-branding}

Uma organização pode tornar o Shellglow seu. Cada um destes elementos só aparece quando está definido:

- O seu **nome**: o Shellglow passa a dizer **Gerido por** e esse nome onde diria **Gerido pela sua organização**. O título da janela também o tem (**Shellglow para** a sua organização).
- Uma **cor de destaque**, em vez da escolhida nas **Definições**. Uma cor demasiado ténue para se ler é ajustada.
- Um **logótipo** no topo da barra da esquerda, em vez do do Shellglow (um quadrado é o que fica melhor), um logótipo mostrado por um momento enquanto o Shellglow abre, e outro na página **Acerca**.
- Algo acrescentado ao título da janela.
- Um **aviso** mostrado sempre que o Shellglow arranca, com o título **Um aviso da sua organização**. Quando tem de ser aceite, fica à vista até escolher **Aceitar** ou **Recusar e sair**, que fecha o Shellglow; fechar a janela também o recusa.
- Uma mensagem de boas-vindas, mostrada uma vez em cada arranque e na página **Acerca**.
- Os contactos do apoio técnico na página **Acerca**: um nome, um endereço de email, um número de telefone e um **Site de apoio**, e ainda ligações úteis.

A página **Acerca** mantém sempre as linhas próprias do Shellglow, com **Com tecnologia Shellglow**.

Uma organização também pode dar a todos uma lista de servidores, mostrada em **Gerido pela sua organização** na lista de servidores: consulte [Servidores](#hosts).

@index: personalização; nome da empresa; logótipo; cor de destaque; apoio técnico; aviso; mensagem de boas-vindas; Com tecnologia Shellglow
