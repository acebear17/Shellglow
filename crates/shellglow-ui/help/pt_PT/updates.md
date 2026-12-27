# Atualizações {#updates}

O Shellglow consegue encontrar, verificar e instalar sozinho as versões novas, a partir das versões publicadas do projeto no GitHub. Nada é aberto no navegador.

- Uma vez por dia, a começar cerca de vinte segundos depois de o Shellglow abrir, procura uma versão nova. O arranque nunca fica à espera disso.
- Quando há uma, aparece na barra de título um botão **Atualizar para** com o número da versão nova.
- As versões de teste e as versões mais antigas do que a sua nunca são propostas.

A única coisa enviada é o nome e a versão do Shellglow. Para desligar a verificação diária, abra **Definições**, **Atualizações** e desligue **Procurar atualizações**; a partir daí o Shellglow nunca pergunta nada ao GitHub.

#### Verificado antes de ser usado

Cada versão vem com uma lista das somas de verificação dos seus ficheiros, assinada pelo projeto. O Shellglow só mantém um ficheiro transferido se corresponder a essa lista, e recusa uma versão cuja assinatura não confira. Uma transferência danificada ou trocada nunca é instalada. Uma compilação do Shellglow que não consiga verificar a assinatura apenas propõe a transferência, para a instalar por si.

@index: atualizações; versão nova; Procurar atualizações; GitHub; versão publicada; Atualizar para

## Verificar e instalar {#updates-install}

Para verificar agora, abra **Definições**, depois **Acerca**, e prima **Procurar atualizações**. **Esta é a versão mais recente.** quer dizer que não há nada mais recente.

Quando é proposta uma atualização, prima **Atualizar para** (na barra de título ou na página **Acerca**). Uma janela mostra a versão que tem, o que há de novo e o ficheiro que iria buscar. Escolha:

- **Instalar (fecha o Shellglow)**: transfere, verifica e instala. O Shellglow fecha e abre de novo já na versão nova.
- **Transferir**: guarda o ficheiro na sua pasta Transferências, para o instalar por si. **Mostrar na pasta** abre-a.
- **Ignorar esta versão**: esta versão não volta a ser proposta; uma posterior será.
- **Lembrar mais tarde**: pergunta de novo dentro de um dia.

Enquanto trabalha, a janela mostra **A transferir e verificar…** com uma barra de progresso; **Cancelar** interrompe.

#### Com sessões abertas

Se ainda houver sessões ligadas, o Shellglow não as fecha sem perguntar. Propõe **Fechar sessões e instalar**, ou **Agora não** para continuar a trabalhar e instalar mais tarde. Se o Shellglow estiver bloqueado, a atualização espera até desbloquear.

#### Como é instalada

- No Windows, o instalador do Windows substitui o Shellglow e depois volta a abri-lo. Se o Windows precisar de reiniciar para terminar, o Shellglow avisa. Se a atualização precisar de uma versão do Visual C++ da Microsoft mais recente do que a do computador, não é instalada e continua com a versão que tinha. O Shellglow avisa, e **Transferir** obtém o Visual C++ da Microsoft com o seu navegador. A instalação precisa de um administrador.
- No Debian, Ubuntu, Fedora, RHEL e openSUSE, o gestor de pacotes do sistema instala-a, depois de pedir a palavra-passe do sistema.
- No macOS, o Shellglow não se consegue substituir a si próprio. **Transferir** guarda a nova imagem de disco depois de verificada; saia do Shellglow, abra a imagem de disco e arraste o Shellglow para **Aplicações**. O macOS pode voltar a pedir que o autorize, e pede uma vez a sua palavra-passe de início de sessão para o cofre.
- No Flatpak, o Shellglow também não se consegue substituir a si próprio. **Transferir** guarda o novo pacote depois de verificado; instale-o com **flatpak install --user** seguido do ficheiro; depois feche o Shellglow, também a partir da área de notificação se lá ficar, e abra-o de novo.
- Uma cópia que não foi instalada por um instalador (descompactada à mão, por exemplo) não se consegue substituir a si própria: transfira o ficheiro e atualize-a da forma como a instalou.

Se a instalação falhar, fica com a versão que tinha.

#### Instalar com o Shellglow aberto

Se executar um instalador do Windows (MSI) com o Shellglow aberto, ele pergunta se deve fechar o Shellglow e voltar a abri-lo depois. Se ainda houver sessões, transferências ou servidores em curso, o Shellglow pergunta-lhe antes de se fechar. Se o deixar aberto, o Windows pode precisar de reiniciar para terminar.

@index: instalar atualização; Transferir; Ignorar esta versão; Lembrar mais tarde; Fechar sessões e instalar; Agora não

## Atualizações geridas pela sua organização {#updates-managed}

Quando a sua organização gere o Shellglow, é ela que decide quando o atualizar, por isso o Shellglow não se atualiza sozinho. A página **Acerca** diz então **As atualizações são geridas pela sua organização**, e nada é verificado nem transferido.

Isto acontece quando:

- uma política gerida da sua organização desliga **Procurar atualizações** (consulte [Políticas da organização](#policies)), ou
- o Shellglow foi instalado para todos os utilizadores de um computador Windows.

As outras políticas, sobre qualquer outra coisa, deixam as atualizações como estão. Peça ao seu apoio técnico quando precisar de uma versão mais recente.

@index: atualizações geridas; As atualizações são geridas pela sua organização; organização; instalação para todo o computador
