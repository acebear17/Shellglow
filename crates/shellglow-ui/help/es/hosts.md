# Hosts {#hosts}

La página **Hosts** es tu libreta de direcciones. Cada host es un lugar al que te conectas: un servidor, un router, una máquina virtual, un escritorio remoto o un shell en este equipo.

En la parte superior de la página:

- el cuadro **Busca un host, o escribe ssh usuario@host** busca en tus hosts mientras escribes, y se conecta a lo que escribiste al pulsar **Intro** (consulta [Conectar por primera vez](#start-quick));
- **Conectar**, **Nuevo host** y **Nuevo grupo**;
- las etiquetas que usas, una opción de orden (**Por nombre**, **Por último uso**, **Por dirección**).

Mientras no tengas hosts, la página ofrece **Importar** para traerlos. Cuando ya tengas algunos, **Importar** y **Exportar** están en **Ajustes** › **Hosts**.

Debajo, la página lista tus **Grupos**, tus **Hosts**, los shells de **Este equipo** y tu **Historial**.

Haz clic en un host para conectarte. El punto de un host es el mismo que el de su pestaña: verde cuando está conectado ahora, ámbar mientras se conecta o vuelve a intentarlo, y rojo cuando su sesión no pudo conectarse o la conexión se cortó. Un icono en gris indica que el host no responde (consulta [Hosts desconectados](#hosts-offline)), y una estrella indica que es un favorito. El botón del lápiz abre el editor de hosts, y el botón **Más** (o un clic con el botón derecho) abre un menú con **Conectar**, **Archivos de este host**, **Editar**, **Duplicar**, **Favorito**, **Copiar enlace** y **Eliminar**. Un host eliminado puede recuperarse con **Deshacer** durante unos segundos.

Con el teclado, **Tab** lleva a una lista de tarjetas y las teclas de flecha se mueven entre ellas. **Intro** conecta, y la tecla **Menú** o **Mayús+F10** abre el menú.

También puedes pulsar **Ctrl+Mayús+H** desde cualquier sitio para volver a esta página.

@index: hosts; lista de hosts; libreta de direcciones; servidores; Ctrl+Mayús+H

## Añadir y editar un host {#hosts-add}

Elige **Nuevo host** para abrir el editor de hosts. Se desliza desde la derecha. Para cambiar un host más tarde, pulsa su botón del lápiz (**Editar**).

Los campos comunes van primero:

- **Tipo**: el tipo de conexión, SSH salvo que elijas otro (consulta [Tipos de conexión](#hosts-protocols)).
- **Etiqueta**: el nombre que se muestra en tu lista. Es opcional; si no hay, se usa la dirección.
- **Dirección** y **Puerto**: dónde está el host. Deja el puerto vacío para usar el habitual.
- **Grupo**: dónde va el host en tu lista (consulta [Grupos](#hosts-groups)).
- **Nombre de usuario** y **Contraseña**: consulta [Iniciar sesión](#hosts-sign-in).
- **Clave** e **Inicio de sesión**: consulta [Claves de un host](#hosts-keys).
- **Etiquetas**: palabras separadas por comas, como **prod, web**.

Más abajo hay secciones que abres pulsando sus nombres:

- **Cómo llegar**: hosts de salto, proxies, **Mantener activo cada (segundos)** y una **Referencia del gestor de contraseñas** (consulta [Hosts de salto y proxies](#hosts-jump)).
- **SSH**: **Usar el agente SSH**, **Reenviar el agente**, **Reenviar X11**, **Reenvío X11 no confiable** (se muestra mientras se reenvía X11), **Compresión**, **Permitir algoritmos antiguos** (solo para equipos antiguos; son débiles), **Mostrar carga del servidor**, **Ejecutar en lugar del shell** y **Entorno (NOMBRE=valor)**.
- **Terminal**: **Colores**, **Resaltado**, **Ejecutar al conectar** (un fragmento, consulta [Ejecutar un fragmento al conectarse un host](#snippets-start)), **Macro al conectar**, **Tipo de terminal**, **Volver a conectar cuando se corte la línea**, **Grabar la salida** y **Solo lectura**.
- **Texto, teclas y pegado**: **Tamaño del texto**, **Retroceso envía** (Ctrl+H para un equipo en el que Retroceso imprime ^?), **Esperar tras cada línea pegada (milisegundos)** para un equipo lento, y **Título de la pestaña**: si el servidor puede cambiarlo.
- **Archivos**: **Abrir en esta carpeta del servidor**, y **Seguir la carpeta del terminal**: si el explorador de archivos va adonde va el terminal.
- **Notas y color**: un **Color de la pestaña** y tus propias **Notas**.

Cuando dejas abierta una de estas secciones, el campo indica qué se aplica y de dónde viene, como **Producción: 14** para un grupo o **Ajustes: 13**. Un campo que decide tu organización aparece en gris.

**Intercambio de claves poscuántico**, en **SSH**, protege lo que se envía ahora para que un futuro ordenador cuántico no pueda leerlo. Desactívalo solo para un servidor que no puede conectar con él.

Shellglow muestra cada terminal en UTF-8. Un host importado con otro juego de caracteres lo indica en **Texto, teclas y pegado**.

Elige **Guardar**, o pulsa **Intro** en un campo. **Cancelar** o **Esc** cierra el editor sin guardar, y **Quitar** elimina el host.

Los terminales abiertos del host siguen al momento un cambio de sus colores, tamaño de texto y resaltado, salvo que hayas elegido un perfil de resaltado para esa sesión. Un grupo hace lo mismo con los hosts que los heredan de él. Cómo conectarse e iniciar sesión se aplica desde la siguiente conexión.

**Mostrar carga del servidor** añade una barra bajo el terminal con el uso del procesador, la memoria, el disco y la red del servidor.

Los hosts que gestiona tu organización aparecen en su propio grupo, **Gestionado por tu organización**, y no se pueden cambiar. Usa **Duplicar** para crear tu propia copia.

@index: nuevo host; editar host; editor de hosts; etiqueta; dirección; puerto; etiquetas; carga del servidor

## Tipos de conexión {#hosts-protocols}

La lista **Tipo** del editor de hosts ofrece estos tipos de conexión. Los campos del editor cambian según cada uno.

- **SSH**: un terminal seguro. Es la opción habitual.
- **Mosh**: un terminal que sobrevive a una red cambiante o irregular. Shellglow inicia el programa Mosh instalado en tu equipo (en Windows, a través de WSL).
- **Telnet** y **Rlogin**: terminales antiguos, sin cifrar, que todavía usan algunos equipos de red.
- Puerto serie: un dispositivo en un puerto COM o en un adaptador USB, con **Puerto serie**, **Velocidad**, **Bits de datos**, **Paridad**, **Bits de parada** y **Control de flujo**. Deja el puerto en **Elegir cuándo se inicia** para elegirlo cada vez.
- Shell local: un terminal en este equipo. **Programa** es el shell que se ejecuta (vacío para el **Shell predeterminado**).
- **WSL**: una distribución de Linux instalada en Windows, elegida en **Distribución**.
- **SFTP**, **FTP** y **S3**: almacenamiento de archivos, que se abre en la página [Archivos](#files). FTP tiene una opción **Cifrado**; S3 tiene **Clave de acceso**, **Clave secreta**, **Región** y **Bucket**. Un servidor cuya dirección empieza por http:// no va cifrado.
- **WebDAV**: almacenamiento de archivos en servidores como Nextcloud, ownCloud y muchos NAS, que se abre en la página [Archivos](#files). **Dirección de la carpeta** es la dirección completa de la carpeta que se abre, por ejemplo https://cloud.example.com/remote.php/dav/files/me. Deja **Nombre de usuario** vacío para un servidor que no lo pide. Los archivos de más de 16 MB no pueden enviarse a un servidor que necesita conocer el tamaño de un archivo antes de que llegue.
- **Azure Blob Storage**: el almacenamiento de archivos de Microsoft, que se abre en la página [Archivos](#files). Escribe el nombre de la cuenta en **Cuenta de almacenamiento**, elige **Clave de cuenta** o **Token SAS** en **Iniciar sesión con**, y pega la clave o el token. Los contenedores se muestran como carpetas; rellena **Contenedor** cuando la clave o el token solo puedan usar uno. Deja **Servidor (vacío para Azure)** vacío, o indica otra dirección, como http://127.0.0.1:10000/devstoreaccount1 para el emulador Azurite.
- **Google Cloud Storage**: el almacenamiento de archivos de Google, que se abre en la página [Archivos](#files). Elige **Claves HMAC** en **Iniciar sesión con** e indica la **Clave de acceso** y la **Clave secreta**, o elige **Clave de cuenta de servicio** y pega todo el archivo JSON que Google te dio para la cuenta de servicio. Los buckets se muestran como carpetas; rellena **Bucket** cuando la clave solo pueda usar uno. Deja **Servidor (vacío para Google)** vacío.
- **VNC** y **RDP**: la pantalla de otro equipo, en una pestaña o un panel junto a tus terminales. Consulta [Escritorios remotos](#hosts-desktops).
- **XDMCP**: un escritorio X remoto, que se abre con un servidor X instalado en tu equipo.
- Página web, y archivo, carpeta o enlace: se abren con tu navegador o con el programa que use tu sistema.

Tu organización puede desactivar algunos de estos tipos. Entonces, al conectar, se indica que no está permitido.

@index: protocolos; SSH; Telnet; puerto serie; Mosh; WSL; RDP; VNC; SFTP; FTP; S3; WebDAV; Nextcloud; Azure; Azure Blob Storage; Google Cloud Storage; GCS; escritorio remoto

## Escritorios remotos {#hosts-desktops}

Un host de tipo **RDP** (un escritorio remoto de Windows) o **VNC** se abre en una pestaña, como un terminal. Puedes dividirlo, arrastrarlo junto a un terminal, moverlo a una ventana propia y guardarlo en un espacio de trabajo. Lo que escribes nunca se envía a varios escritorios remotos a la vez. **Escalado** y **Portapapeles**, elegidos en la barra de herramientas, se guardan con el host: el editor de hosts los muestra y puede cambiarlos, y al volver a conectar se usa lo que indique el host en ese momento.

#### La barra de herramientas

La barra sobre la imagen indica cómo está protegida la conexión y contiene sus herramientas:

- **Acerca de esta conexión**: el protocolo, cómo está cifrada, si iniciaste sesión antes de que el equipo remoto mostrara nada (Autenticación a nivel de red), y la huella de su certificado.
- **Enviar teclas al equipo remoto** y **Devolver el teclado**: mientras el equipo remoto tiene el teclado, la barra lo indica, y los atajos propios de Shellglow se escriben allí en lugar de actuar aquí. **Ctrl+Alt+Inicio** devuelve siempre el teclado.
- **Enviar teclas especiales**: Ctrl+Alt+Supr, la tecla de Windows, Alt+Tab y otras que tu propio equipo reserva para sí. **Conservar la tecla de Windows para este equipo** está en el mismo menú.
- **Portapapeles**: si el texto copiado puede ir al equipo remoto, venir de él, ambas cosas o ninguna. Empieza en ninguna. Solo se comparte texto, nunca archivos ni imágenes.
- **Solo mirar: no enviar nada**: no se envía ninguna tecla, clic ni texto del portapapeles.
- **Ajustar al panel**, **Tamaño real**, y **Escalado y resolución** para el zoom, el estiramiento y un tamaño fijo de la pantalla remota. Cambiar el tamaño de la pantalla remota vuelve a conectar.
- **Pantalla completa** (**Ctrl+Alt+Intro**): lleva el puntero al borde superior para que vuelva la barra de herramientas.
- **Volver a conectar**, **Desconectar** y **Ajustes de este escritorio**.

#### Escribir

Por RDP, lo que escribes se envía como caracteres, sea cual sea tu teclado. Algunos servidores, como xrdp en Linux, solo pueden escribir lo que tiene un teclado de EE. UU.: un carácter como ñ, á o € no llega allí. Un acento solo, como ^ o ~ en una tecla que espera la letra siguiente, no llega a ningún servidor. Copia esos caracteres y pégalos; el **Portapapeles** tiene que dejar que el texto vaya al equipo remoto. En una sesión así, mantén la distribución de teclado de EE. UU.: con otra, llegan otros caracteres.

#### Certificados y cifrado

La primera vez que te conectas a un servidor RDP cuyo certificado tu equipo aún no reconoce como de confianza, Shellglow muestra la huella del certificado y pregunta antes de iniciar sesión. Si ese certificado cambia después, Shellglow avisa antes de enviar nada, como hace con una clave SSH cambiada. Acéptalo solo si sabes por qué cambió.

Una conexión VNC es **Cifrada**, **A través de un túnel SSH** o **Sin cifrar**, y la barra de herramientas siempre indica cuál. Antes de mostrar una pantalla sin cifrar, Shellglow pregunta. Para entonces ya ha iniciado sesión, así que, si el servidor pide una contraseña, alguien de la red podría deducirla: no la uses en ningún otro sitio. Para protegerla, asigna a su host un host de salto (consulta [Hosts de salto y proxies](#hosts-jump)).

Cuando Shellglow se bloquea, los escritorios remotos siguen conectados, pero no se muestra nada de ellos ni se les envía nada hasta que vuelvas.

#### En el editor de hosts

- **Abrir en**: **Según los ajustes**, **Una pestaña de Shellglow** o **El programa del sistema** (Conexión a Escritorio remoto o FreeRDP para RDP, un visor VNC para VNC).
- **Tamaño de pantalla remota**: vacío para seguir el panel, o un tamaño como 1920x1080.
- Para RDP: **Dominio**, **Colores** y **Calidad**. Para VNC: **Colores** y **Codificación**.
- **Usar todos los monitores de este equipo**: para RDP con el programa del sistema.

Las mismas opciones para todos los hosts están en Ajustes, en **Escritorios remotos**.

#### Qué necesita el programa del sistema

El cliente RDP propio de Shellglow inicia sesión con un nombre y una contraseña. No pasa por una Puerta de enlace de Escritorio remoto, no inicia sesión con la cuenta de Windows que ya estás usando, no abarca varios monitores y no comparte unidades, impresoras, tarjetas inteligentes, sonido ni archivos. Para eso, elige **El programa del sistema**. Tu organización puede decidir cuál de los dos puede usarse y qué puede hacer el portapapeles.

@index: escritorio remoto; RDP; VNC; pantalla completa; Ctrl+Alt+Supr; portapapeles; certificado; huella; solo ver; escalado; resolución; NLA; Puerta de enlace de Escritorio remoto; teclas especiales; distribución de teclado; xrdp

## Grupos {#hosts-groups}

Los grupos mantienen tu lista ordenada y te ahorran escribir una y otra vez los mismos ajustes.

Elige **Nuevo grupo** para crear uno. Un grupo tiene un **Nombre**, y puede estar dentro de otro grupo: elige ese en **Grupo**. Haz clic en un grupo para abrirlo; la ruta en la parte superior de la lista (como **Todos los hosts / Laboratorio / Switches**) te lleva de vuelta hacia arriba.

Cada tarjeta de grupo tiene dos botones: **Conectar a todos**, que abre todos los hosts del grupo, y **Editar grupo**.

#### Poner un host en un grupo

Arrastra la tarjeta de un host sobre la tarjeta de un grupo: el grupo se ilumina, y al soltar, el host queda dentro. Para sacar un host, abre su grupo y arrástralo sobre un nombre de la ruta de la parte superior: sobre **Shellglow** deja de estar en ningún grupo, y sobre otro nombre pasa a ese grupo. Pulsa Esc mientras arrastras para dejar el host donde estaba. Un mensaje indica adónde ha ido, con **Deshacer**.

Con el teclado, abre el host con **Editar** y elige su **Grupo**.

#### Ocultar agrupados

Arriba, la lista muestra todos los hosts, también los agrupados. Dentro de un grupo muestra los hosts que están directamente en ese grupo, y una búsqueda o una etiqueta allí también mira en los grupos de debajo. Activa **Ocultar agrupados**, junto a **Ocultar desconectados**, y cada host aparece solo en su propio grupo, también mientras buscas: arriba, solo los hosts que no están en ningún grupo. Shellglow lo recuerda.

#### Ajustes heredados

Un grupo tiene la mayoría de los ajustes que tiene un host: nombre de usuario, contraseña, clave, inicio de sesión, host de salto, proxy, mantener activo, opciones de SSH, colores y más. Lo que un host deja vacío, lo toma de su grupo. Si el grupo también lo deja vacío, lo toma del grupo superior, y así sucesivamente. El grupo más cercano siempre gana.

Los datos de inicio de sesión van juntos. Un host que tiene su propia contraseña, clave o inicio de sesión guardado no toma ninguno de estos datos de sus grupos, así que una contraseña de un sitio nunca se mezcla con una clave de otro.

Las variables de entorno se combinan: primero las del propio host, y después las que añadan sus grupos.

@index: grupos; carpetas; ajustes heredados; Conectar a todos; grupos anidados; arrastrar y soltar; mover a grupo; Ocultar agrupados

## Iniciar sesión {#hosts-sign-in}

Shellglow puede iniciar sesión en un host de varias formas. Prueba lo que el host tenga configurado, y te pregunta cuando necesita más.

- **Contraseña**: escríbela en el editor de hosts para guardarla en la bóveda cifrada (el campo indica entonces **Guardada en la bóveda**). Déjala vacía, y el campo indica **Preguntar cada vez**. El campo de contraseña aparece solo cuando tienes [una bóveda](#vault).
- **Clave**: una clave SSH, elegida en **Clave** (consulta [Claves de un host](#hosts-keys)).
- **Agente SSH**: activa **Usar el agente SSH** para usar las claves que guarda el agente SSH de tu sistema. **Reenviar el agente** permite que el servidor use esas claves mientras estás conectado; actívalo solo en servidores de confianza.
- Shellglow lee el primer **CertificateFile** al conectar. Debe corresponder a una clave privada. Los certificados del agente SSH también funcionan.
- **Inicio de sesión**: un nombre de usuario y contraseña guardados que puedes compartir entre muchos hosts, creados en la página **Claves** en **Claves e inicios de sesión**.

#### Cuándo pregunta Shellglow

Si un host no tiene nombre de usuario ni contraseña, Shellglow pregunta **Inicia sesión en** el host, con campos para el nombre de usuario y la contraseña. Deja la contraseña vacía para iniciar sesión con una clave. Si la contraseña es incorrecta, indica **No ha funcionado. Revisa el nombre de usuario y la contraseña.** y vuelve a preguntar.

Activa **Recordar este inicio de sesión** para guardar lo que escribiste para la próxima vez: la contraseña va a la bóveda. En una conexión rápida, el host también se guarda en tu lista.

Una clave protegida con frase de contraseña pregunta **Frase de contraseña para la clave**, seguida de su nombre.

@index: iniciar sesión; contraseña; Preguntar cada vez; Recordar este inicio de sesión; agente SSH; certificado; frase de contraseña; autenticación

### Claves de un host {#hosts-keys}

Una clave SSH te identifica sin contraseña, y es más segura que una.

En el editor de hosts, elige una clave en **Clave**. La lista contiene las claves de la página **Claves**, donde puedes crear una nueva, importar una que ya tengas y poner su parte pública en un servidor (consulta [Claves](#keys)).

Si la clave tiene frase de contraseña, Shellglow la pide cuando hace falta.

**Inicio de sesión**, junto a **Clave**, elige en su lugar un inicio de sesión guardado: un nombre de usuario con contraseña (o una referencia de un gestor de contraseñas) que comparten varios hosts. Crea uno en la página **Claves** con **Nuevo inicio de sesión**.

Como otros ajustes, una clave puede fijarse en un grupo y heredarse por todos los hosts que contiene (consulta [Grupos](#hosts-groups)).

@index: claves; clave SSH; clave de un host; inicio de sesión guardado; Nuevo inicio de sesión

### Inicios de sesión de gestores de contraseñas {#hosts-managers}

Si has conectado un gestor de contraseñas en Shellglow (Passbolt, Bitwarden, 1Password o Proton Pass, consulta [Gestores de contraseñas](#managers)), Shellglow puede iniciar sesión en tus hosts con los inicios de sesión que guarda.

#### Al conectar

Cuando una conexión pregunta con qué usuario iniciar sesión, Shellglow busca en tus gestores de contraseñas los inicios de sesión cuya dirección web coincide con la del host. Cuando la dirección de un inicio de sesión indica un puerto, debe ser el puerto por el que se llega al host. Aparecen como botones, como **De Passbolt: web-01 (deploy)**. Elige uno para iniciar sesión con él: la contraseña se lee y se usa sin mostrarla nunca. O escribe tú el nombre de usuario y la contraseña, en **O escríbelas:**.

Activa **Vincular este host al inicio de sesión que elijo**, y la próxima vez el host iniciará sesión con él por sí solo. Solo se guarda dónde está la contraseña, nunca la contraseña.

#### En el editor de hosts

Un host sin contraseña ofrece **Usar un inicio de sesión de un gestor de contraseñas**. Muestra los inicios de sesión de la dirección del host, y **Buscar en todos los inicios de sesión por nombre** encuentra cualquier otro. Al elegir uno se rellena la referencia (y el nombre de usuario, si estaba vacío). También puedes escribir tú una referencia en **Cómo llegar**, en **Referencia del gestor de contraseñas**, por ejemplo **op://vault/item/password**.

Proton Pass no puede listar sus inicios de sesión, así que solo se usa por referencia. Shellglow solo ofrece inicios de sesión de los gestores de contraseñas que permite tu organización.

@index: gestor de contraseñas; Passbolt; Bitwarden; 1Password; Proton Pass; inicios de sesión; referencia del gestor de contraseñas; vincular un inicio de sesión

## Hosts de salto y proxies {#hosts-jump}

Algunos servidores solo se pueden alcanzar a través de otro, o de un proxy. Esto se configura en **Cómo llegar** en el editor de hosts.

#### Hosts de salto

En **Pasar por**, elige otro host SSH de tu lista. Shellglow se conecta primero a ese host, y llega a este a través de él. No se abre nada extra en tu equipo: el salto queda dentro de la conexión. Shellglow rechaza una cadena de hosts de salto que vuelva sobre sí misma.

Para pasar por varios hosts seguidos, escríbelos en la conexión rápida con **-J**, por ejemplo **ssh -J gate1,gate2 anna@inner**, o impórtalos desde un archivo de configuración de SSH.

#### Proxies

En **Proxy**, elige **SOCKS5**, **HTTP** o **Comando**:

- para SOCKS5 y HTTP, indica la **Dirección del proxy** y su **Puerto**, y un **Nombre de usuario del proxy** y una **Contraseña del proxy** si los pide. La contraseña se guarda en la bóveda, solo para esa dirección: si cambias la dirección o el puerto, Shellglow la olvida;
- para **Comando**, escribe el programa que se ejecuta, usando **%host**, **%port** y **%user** donde van los datos del host.

#### Mantener la línea abierta

**Mantener activo cada (segundos)** envía de vez en cuando un mensaje pequeño, para que los routers no corten una conexión inactiva. Por defecto es cada 60 segundos; 0 lo desactiva.

@index: host de salto; bastión; ProxyJump; proxy; SOCKS5; proxy HTTP; comando proxy; mantener activo

## Búsqueda, etiquetas y favoritos {#hosts-search}

#### Buscar

Escribe en el cuadro de la parte superior de la página **Hosts** y la lista se reduce mientras escribes. La búsqueda mira la etiqueta, la dirección, el nombre de usuario, las etiquetas, las notas y el tipo de cada host, en todos los grupos que hay debajo del que estás. Varias palabras deben coincidir todas.

Si nada coincide, la página indica **No se encontró nada**, y **Intro** se conecta a lo que escribiste como dirección.

#### Etiquetas

Asigna etiquetas a un host en el editor de hosts, separadas por comas. Cada etiqueta en uso aparece como botón en la parte superior de la lista. Haz clic en una etiqueta para mostrar solo los hosts que la tienen; haz clic en varias para mostrar los hosts que tienen todas. Haz clic de nuevo para desactivar una etiqueta.

#### Favoritos y orden

Elige **Favorito** en el menú de un host para marcarlo con una estrella. Cuando la lista está ordenada **Por nombre**, los favoritos van primero.

La opción de orden también ofrece **Por último uso** y **Por dirección**, que ordena las direcciones en su orden natural (10.0.0.9 antes que 10.0.0.10).

@index: búsqueda; buscar un host; etiquetas; filtro; favoritos; estrella; ordenar

## Historial de sesiones {#hosts-history}

En la parte inferior de la página **Hosts**, **Historial** muestra las sesiones que abriste recientemente, incluidas las conexiones rápidas que nunca guardaste. Haz clic en una para volver a abrirla. Los escritorios remotos a los que te conectaste también aparecen, con el nombre actual de su host. Uno cuyo host se eliminó no se puede abrir desde aquí.

Haz clic con el botón derecho en una entrada para **Conectar** y **Quitar del historial**. **Borrar el historial** vacía la lista completa, y también olvida los comandos que escribiste.

#### Guardar una conexión rápida

Una conexión rápida puede guardarse como host mientras está abierta: haz clic con el botón derecho en su pestaña y elige **Guardar sesión**. Si cambiaste el nombre de la pestaña, **Guardar este nombre** guarda el host con el nuevo nombre. Shellglow indica entonces que el host ya está en tus hosts.

#### Comandos que escribiste

Shellglow también recuerda los comandos que escribes, para poder sugerirlos: en un terminal, pulsa **Ctrl+Espacio** para ver una lista, y luego usa las teclas de flecha e **Intro**. Las contraseñas y otros secretos nunca se guardan en este historial. Guarda los 5000 comandos más recientes; **Borrar el historial**, aquí o en **Ajustes** › **Historial**, los olvida todos.

Tu organización puede desactivar el historial. Entonces, la sección **Historial** no aparece.

@index: historial; sesiones recientes; Borrar el historial; Guardar sesión; sugerencias de comandos; Ctrl+Espacio

## Hosts desconectados {#hosts-offline}

Shellglow comprueba de vez en cuando si cada host guardado responde, y pone en gris el icono de un host que no responde. Apunta a un icono en gris para ver lo que encontró la última comprobación y cuándo; un lector de pantalla lo dice junto con el host.

Una comprobación abre una conexión al puerto del host, el mismo puerto que usaría una sesión, y la cierra enseguida: no se envía nada y nadie inicia sesión. Una sesión que se conecta también cuenta como respuesta, y una que falla o se corta se vuelve a comprobar de inmediato.

Para que un host no parpadee entre los dos estados, solo se considera desconectado después de tres comprobaciones seguidas fallidas durante al menos un minuto. Basta una respuesta para volver a mostrarlo como conectado. Hasta que un host se haya comprobado, no se muestra nada. Una comprobación que no dice nada sobre el host, como que este equipo no tenga red o ninguna salida hacia ella, o un nombre que todavía se resuelve desde la comprobación anterior, no cambia nada.

Los hosts que responden se comprueban cada dos minutos. Los hosts desconectados se comprueban cada vez con menos frecuencia, hasta cada diez minutos. Solo se ejecutan unas pocas comprobaciones a la vez, y no se comprueba nada mientras Shellglow está bloqueado.

Algunos hosts nunca se comprueban por red: puertos serie, los shells de este equipo y WSL, archivos y páginas web, S3, WebDAV, almacenamiento de Azure y de Google, XDMCP, y los hosts a los que se llega a través de un host de salto o un proxy. Los shells de este equipo y los sistemas WSL se muestran como conectados cuando se encuentra su programa (PowerShell, Símbolo del sistema y Git Bash en **Este equipo** siempre lo están), y en gris con **No se encuentra en este equipo** cuando no.

**Ocultar desconectados**, junto a la opción de orden, deja fuera de la lista los hosts desconectados. Shellglow lo recuerda. Cuando todos los hosts están ocultos, la página lo indica, con **Mostrar hosts desconectados**.

Para detener las comprobaciones, desactiva **Mostrar qué hosts están desconectados** en [Ajustes](#settings), en **Hosts**. Tu organización también puede desactivarlas.

@index: desconectado; conectado; alcanzabilidad; inaccesible; en gris; Ocultar desconectados; punto rojo; estado del host

## Importar y exportar {#hosts-import}

#### Importar

Elige **Importar hosts** › **Importar** en **Ajustes** › **Hosts**, o **Importar** en la página **Hosts** mientras esté vacía. Shellglow pregunta **¿Dónde están ahora tus hosts?** y lista los lugares que puede leer:

- **OpenSSH**: el archivo «config» de tu carpeta .ssh;
- **PuTTY**: **Leer desde este ordenador**, o un archivo .reg exportado desde otro equipo;
- **SecureCRT**, **mRemoteNG** y **SuperPuTTY**: un archivo .xml exportado desde esos programas (Shellglow te indica cómo);
- **Otro programa, o una hoja de cálculo**: un archivo CSV. Si tu programa no puede exportar, elige **Guardar una hoja vacía**, rellena una fila por host y luego elígela aquí;
- **Otro Shellglow**: un archivo creado con **Exportar**.

Shellglow lee el archivo y muestra **Esto es lo que se encontró** antes de añadir nada. Los hosts que ya tienes se marcan como ya presentes, o como que van a añadir datos. Elige **Importar** para añadirlos.

Si el archivo no indica qué columna contiene la dirección, Shellglow pregunta **¿Qué hay en cada columna?**. Muestra cada columna con algo de su contenido. Indica cuál es la **Dirección**, y elige qué contienen las demás o déjalas fuera. Desactiva **La primera fila indica los nombres de las columnas** si la primera fila ya es un host. Con otras hojas de cálculo, **Cambiar columnas** también te lleva allí. Una fila que no se puede usar, por ejemplo porque su puerto no es un número, se omite, y Shellglow indica cuál.

**Las contraseñas nunca se importan.** Las escribes la primera vez que te conectas.

**Leer desde este ordenador** también lee los archivos que incluye tu configuración de OpenSSH de tu carpeta .ssh y de la carpeta SSH del sistema. Si eliges un archivo de configuración, los archivos que incluye se nombran, pero no se leen. Nada de lo que contiene se ejecuta al leerlo. Si un host inicia un programa en este equipo al conectar (ProxyCommand), el comando se muestra antes de importarlo. Tu organización puede impedir esos programas. Shellglow nunca modifica tus archivos SSH.

Para actualizar, elige **OpenSSH** y selecciona de nuevo el mismo archivo. Busca por cualquier alias. Abre **Ajustes efectivos de OpenSSH** para ver de dónde vino cada valor. Revisa los cambios de dirección, puerto, usuario y mantener activo, y aplícalos juntos o cancela. Los hosts eliminados, los nombres locales, las notas, las opciones de inicio de sesión y las rutas de salto se conservan guardados. Restaura los archivos que falten en la ruta indicada o selecciona otra clave en el editor de hosts. Shellglow omite las claves que faltan y prueba otros métodos de inicio de sesión permitidos.

#### Exportar

En **Ajustes** › **Hosts**, elige **Exportar hosts** › **Exportar** para guardar tus hosts y grupos en un archivo, para llevarlos a otro equipo o compartirlos. El archivo no contiene contraseñas ni referencias a dónde las guardas.

@index: importar; exportar; configuración de OpenSSH; PuTTY; SecureCRT; mRemoteNG; CSV; columnas de hoja de cálculo; mover hosts a otro equipo
