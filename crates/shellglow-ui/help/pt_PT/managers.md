# Gestores de palavras-passe {#managers}

Se já guarda as suas palavras-passe num gestor de palavras-passe, o Shellglow pode usá-las para iniciar sessão nos seus servidores. Funciona com o **1Password**, o **Proton Pass**, o **Passbolt**, o **Bitwarden** e o **KeePassXC**. O LastPass e o Keeper ainda não podem ser ligados: consulte [LastPass e Keeper](#managers-others).

- Os inícios de sessão correspondentes são propostos quando se liga a um servidor, e um servidor pode ficar associado a um deles. Consulte [Inícios de sessão propostos ao ligar](#managers-logins).
- As palavras-passe só são lidas quando são precisas, nunca são mostradas e nunca chegam aos programas de IA.
- Um servidor associado a um gestor de palavras-passe guarda apenas onde está a palavra-passe (uma referência), nunca a própria palavra-passe.

#### Ligar um gestor

Abra **Definições** e depois **Gestores de palavras-passe** (logo abaixo de **Cofre**). Cada gestor tem um interruptor e uma linha que diz em que estado está:

- **Pronto. Os seus inícios de sessão são propostos quando se liga a um anfitrião a que se destinam.**: funciona.
- **Não instalado**: o seu programa de linha de comandos não foi encontrado. Instale-o e volte aqui.
- **Instalado, mas sem sessão iniciada**: inicie sessão com esse programa e volte aqui.
- **Ainda não está ligado**: o Passbolt e o Bitwarden precisam da sua conta, e o KeePassXC da sua autorização. Prima **Ligar**.

As páginas seguintes dizem o que cada um precisa. Um gestor desligado fica de fora: o Shellglow não inicia nenhum dos seus programas, não contacta nenhum dos seus servidores e não lê nenhum dos seus ficheiros.

#### Durante quanto tempo as palavras-passe são mantidas

**Manter palavras-passe dos gestores de palavras-passe**, em **Definições**, **Cofre**, é o número de segundos que uma palavra-passe lida de um gestor fica em memória, para não ser pedida de novo. Com 0 (o valor inicial) é lida de cada vez. É apagada quando o Shellglow bloqueia ou fecha, e nunca é escrita em lado nenhum.

A sua organização pode escolher que gestores podem ser usados, ou exigir um.

@index: gestores de palavras-passe; 1Password; Proton Pass; Passbolt; Bitwarden; KeePassXC; Manter palavras-passe dos gestores de palavras-passe

## 1Password {#managers-1password}

O Shellglow lê do 1Password através do próprio programa de linha de comandos do 1Password, o **op**, que instala a partir do 1Password. O Shellglow não inicia sessão por si: quem o faz é o 1Password.

1. Instale o programa de linha de comandos do 1Password (op).
2. Na aplicação 1Password, abra **Definições**, **Programador** e ative **Integrar com a CLI do 1Password**. Ou execute **op signin** num terminal.
3. No Shellglow, abra **Definições**, **Gestores de palavras-passe** e ligue o **1Password**.

Quando a linha disser **Pronto**, os inícios de sessão do 1Password são propostos quando se liga a um servidor cujo endereço eles guardam. Também pode dar a um servidor uma referência escrita à mão, como **op://vault/item/password**.

O 1Password pode mostrar a sua própria aprovação quando o Shellglow lê uma palavra-passe. O Shellglow não guarda nada da sua conta do 1Password. A sua organização pode limitar que contas e cofres do 1Password podem ser usados.

O Shellglow não pode trazer o op consigo: os termos do 1Password não permitem redistribuir as suas ferramentas, e o SDK dele precisa de uma parte da aplicação 1Password que não é de código aberto. Por isso o op vem do 1Password, e a linha em **Definições** diz o que falta.

@index: 1Password; op; Integrar com a CLI do 1Password; op signin; op://

## Proton Pass {#managers-protonpass}

O Shellglow lê do Proton Pass através do seu programa de linha de comandos, o **pass-cli**, que instala a partir da Proton.

1. Instale o programa de linha de comandos do Proton Pass (pass-cli).
2. Execute **pass-cli login** num terminal e inicie sessão.
3. No Shellglow, abra **Definições**, **Gestores de palavras-passe** e ligue o **Proton Pass**.

O programa do Proton Pass não consegue listar os seus inícios de sessão, por isso estes não são propostos ao ligar. A sua linha diz **Pronto. Não consegue listar os seus inícios de sessão: dê a um anfitrião a respetiva referência (pass://…).** Escreva a referência no campo **Referência do gestor de palavras-passe** do servidor: consulte [Usar um gestor num servidor](#managers-hosts).

O Shellglow não guarda nada da sua conta do Proton Pass. A sua organização pode limitar que cofres podem ser usados.

#### Quando o pass-cli não é encontrado

O Shellglow procura o pass-cli no seu PATH, nas pastas que o instalador da Proton usa (**%LOCALAPPDATA%\Programs\ProtonPass** no Windows, **~/.local/bin** ou **/usr/local/bin** no Linux) e no PATH tal como a sua conta o guarda agora, para que um programa instalado depois de o Shellglow abrir seja encontrado sem o reiniciar.

Se ligar o Proton Pass e o pass-cli não for encontrado, abre **Instalar o programa do Proton Pass**. Mostra o comando da própria Proton para este computador, tal como a sua [página de instalação](https://protonpass.github.io/pass-cli/get-started/installation/) o dá:

- Windows: **Invoke-WebRequest -Uri https://proton.me/download/pass-cli/install.ps1 -OutFile install.ps1; .\install.ps1**
- Linux: **curl -fsSL https://proton.me/download/pass-cli/install.sh | bash**

**Copiar o comando** copia-o e **Página de instalação** abre a página da Proton no seu navegador. **Instalar por mim** pergunta primeiro e depois abre um novo separador de terminal que executa exatamente esse comando (no Windows PowerShell, no Windows; na sua própria shell, no Linux), para que veja tudo o que ele faz e responda ao que ele perguntar. Descarrega o instalador da Proton a partir de proton.me e executa-o com os direitos da sua conta. O Shellglow nunca o executa às escondidas. Quando o comando do separador termina, o Shellglow volta a procurar o pass-cli; **Verificar de novo** faz o mesmo a qualquer momento. Enquanto o pass-cli faltar, a linha do Proton Pass tem **Instalar** para abrir isto de novo.

A sua organização pode ocultar **Instalar por mim**; o comando e a página continuam a aparecer.

@index: Proton Pass; pass-cli; pass-cli login; pass://; referência; instalar pass-cli; Instalar por mim; pass-cli não encontrado

## Passbolt {#managers-passbolt}

O Passbolt não precisa de nada instalado: o próprio Shellglow inicia sessão no seu servidor Passbolt.

1. Em **Definições**, **Gestores de palavras-passe**, ligue o **Passbolt** e prima **Ligar**.
2. Em **Ligar o Passbolt**, escolha **Passbolt Cloud** ou **Alojado por si** e escreva o **Endereço** em que abre o Passbolt no navegador (começa por https://). Se a sua organização definiu o endereço, ele já vem preenchido.
3. Escolha o ficheiro da sua chave privada com **Escolher ficheiro**: **passbolt-recovery-kit.asc** (transferido quando configurou o Passbolt) ou **passbolt_private.asc** (transferido a partir das chaves do seu perfil). Não o kit da conta.
4. Escreva a **Frase-passe dessa chave** e prima **Ligar**. Premir de novo enquanto trabalha interrompe-o.

A chave e a sua frase-passe são guardadas no [cofre](#vault) cifrado do Shellglow e em mais lado nenhum. A sessão dura apenas enquanto o Shellglow está aberto e desbloqueado. Nada é escrito no seu servidor Passbolt.

As contas que pedem um segundo passo (MFA) ao iniciar sessão ainda não são suportadas. **Mudar de conta** liga outra.

@index: Passbolt; Ligar o Passbolt; chave privada; frase-passe; passbolt-recovery-kit.asc; MFA

## Bitwarden {#managers-bitwarden}

O Shellglow lê do Bitwarden através do próprio programa de linha de comandos do Bitwarden, o **bw**. Se não estiver instalado, **Obter o programa** na janela abre a página do Bitwarden sobre ele.

1. Em **Definições**, **Gestores de palavras-passe**, ligue o **Bitwarden** e prima **Ligar**.
2. Em **Ligar o Bitwarden**, escolha **Nuvem Bitwarden (EUA)**, **Nuvem Bitwarden (UE)** ou **Alojado por si**. Para o seu próprio servidor, escreva o **Endereço** (a começar por https://).
3. Escreva as duas partes da sua chave de API pessoal em **Chave de API: client_id** e **Chave de API: client_secret**. Encontra-as no cofre web do Bitwarden, em Account settings > Security > Keys > API key.
4. Escreva a sua **Palavra-passe mestra** do Bitwarden e prima **Ligar**.

A chave de API e a palavra-passe mestra são guardadas no [cofre](#vault) cifrado do Shellglow. A chave que abre o seu cofre do Bitwarden fica apenas em memória e é apagada quando o Shellglow bloqueia.

Se também usa o bw: ligar termina a sessão em qualquer outra conta e aponta-o para este servidor.

@index: Bitwarden; bw; chave de API; client_id; client_secret; Ligar o Bitwarden; alojado por si

## KeePassXC {#managers-keepassxc}

O KeePassXC não precisa de mais nada instalado: o Shellglow fala com a aplicação KeePassXC deste computador como a extensão de navegador dela, e o KeePassXC pergunta-lhe antes de dar seja o que for.

1. No KeePassXC, abra **Ferramentas > Definições > Integração com navegador** e ative **Ativar integração com navegador**. Não é preciso escolher nenhum navegador.
2. No Shellglow, abra **Definições**, **Gestores de palavras-passe** e ligue o **KeePassXC**. A ligação começa de imediato.
3. O KeePassXC abre a sua própria janela a perguntar se permite uma nova ligação. Dê-lhe um nome, como Shellglow, e permita-a.

Quando a linha disser **Pronto**, as entradas do KeePassXC cujo **URL** é o endereço de um servidor são propostas quando se liga a esse servidor: **ssh://10.0.0.5** para a porta 22, ou **ssh://10.0.0.5:2222** para outra porta. O KeePassXC pode perguntar mais uma vez, na sua própria janela **Pedido de acesso do navegador**, antes de dar uma entrada; pode lembrar-se da sua resposta. O Shellglow espera por essa resposta enquanto o início de sessão estiver aberto, e deixa de esperar quando fecha o início de sessão ou o separador dele.

- Premir **Ligar** de novo quando o Shellglow já está ligado só verifica a ligação: o KeePassXC não recebe um segundo pedido.
- O KeePassXC tem de estar aberto. Se a base de dados estiver bloqueada, os inícios de sessão não são listados e o início de sessão diz **O KeePassXC está bloqueado: desbloqueie-o para ver os inícios de sessão dele**; quando um servidor associado a uma entrada precisa da palavra-passe, o KeePassXC pede-lhe que a desbloqueie.
- O KeePassXC não consegue listar todas as entradas, por isso não podem ser procuradas pelo nome: são pedidas um servidor de cada vez.
- O que o KeePassXC deu ao Shellglow para o reconhecer é guardado no [cofre](#vault) cifrado do Shellglow e em mais lado nenhum. Desligar o **KeePassXC** esquece-o. Para retirar o acesso do Shellglow também no KeePassXC, remova a ligação nas definições da base de dados do KeePassXC, em **Integração com navegador**.

O KeePassXC também pode entregar chaves SSH ao agente SSH do computador (nas definições **Agente SSH** dele). O Shellglow usa essas chaves sem estar ligado ao KeePassXC: ligue **Usar o agente SSH** no servidor. Consulte [Iniciar sessão](#hosts-sign-in).

@index: KeePassXC; Integração com navegador; Ativar integração com navegador; ssh://; Agente SSH; KeePassXC bloqueado

## LastPass e Keeper {#managers-others}

Estes ainda não podem ser ligados.

- **LastPass**: a interface do LastPass para aplicações gere os utilizadores de uma empresa, não os inícios de sessão dos seus cofres. O programa de linha de comandos do próprio LastPass lê inícios de sessão, mas não no Windows. Entretanto, dê a palavra-passe a um servidor no [cofre](#vault) do Shellglow, ou passe os seus inícios de sessão SSH para um dos gestores acima.
- **Keeper**: o Keeper Secrets Manager, de onde as aplicações leem, é só para contas Keeper Business, e um administrador tem de o configurar primeiro. Poderá chegar mais tarde para essas contas.

@index: LastPass; Keeper; Keeper Secrets Manager

## Inícios de sessão propostos ao ligar {#managers-logins}

Quando um servidor pergunta com que utilizador iniciar sessão, o Shellglow procura nos gestores de palavras-passe ligados os inícios de sessão guardados para o endereço desse servidor. Se encontrar alguns, a pergunta de início de sessão mostra-os, por exemplo **Do Passbolt: Servidor web (admin)**, com primeiro os do nome de utilizador do servidor.

- Escolha um para iniciar sessão com ele. A palavra-passe é lida e entregue à ligação sem ser mostrada.
- Ative **Associar este anfitrião ao início de sessão que eu escolher** para que o servidor o use sozinho da próxima vez. Só é guardado onde está a palavra-passe, nunca a palavra-passe.
- Ou escreva o nome de utilizador e a palavra-passe, por baixo de **Ou escreva-os:**.

Os endereços são comparados apenas pelo nome do servidor ou pelo endereço IP: o nome de utilizador, a porta e o caminho no endereço guardado não importam, e 10.0.0.1 nunca corresponde a 10.0.0.10.

O 1Password, o Passbolt e o Bitwarden conseguem listar os seus inícios de sessão; o Proton Pass não. Ao KeePassXC só é pedido o próprio endereço do servidor, como acima. As listas têm apenas nomes, são mantidas no máximo um minuto e são esquecidas quando o Shellglow bloqueia.

@index: inícios de sessão; iniciar sessão com um gestor de palavras-passe; Associar este anfitrião ao início de sessão que eu escolher; inícios de sessão correspondentes; Do Passbolt

## Usar um gestor num servidor {#managers-hosts}

No editor de servidores (consulte [Adicionar um servidor](#hosts-add)), um servidor sem palavra-passe pode ir buscá-la a um gestor de palavras-passe:

- Prima **Usar um início de sessão de um gestor de palavras-passe**. São listados os inícios de sessão guardados para o endereço do servidor. Para encontrar outro, escreva em **Procurar todos os inícios de sessão pelo nome**. Escolha um e depois guarde o servidor.
- Ou, em **Como lá chegar**, escreva uma referência em **Referência do gestor de palavras-passe**, como **op://vault/item/password** para o 1Password ou **pass://share/item/field** para o Proton Pass.

A partir daí, o servidor inicia sessão com esse início de sessão sozinho. Se alterar a palavra-passe no gestor, o Shellglow usa a nova da próxima vez.

Os servidores geridos pela sua organização não podem ser associados. A sua organização também pode permitir apenas alguns gestores para os servidores.

@index: Referência do gestor de palavras-passe; Usar um início de sessão de um gestor de palavras-passe; Procurar todos os inícios de sessão pelo nome; palavra-passe do servidor; referência
