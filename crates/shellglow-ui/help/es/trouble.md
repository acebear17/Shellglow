# Solución de problemas {#trouble}

Cuando algo sale mal, Shellglow lo dice con palabras sencillas: en el panel de terminal de una conexión, o en un mensaje corto en la parte inferior de la ventana. Las primeras palabras indican qué tipo de problema es; lo que sigue viene de la propia conexión y explica exactamente qué ha pasado. Esa segunda parte puede estar en inglés.

Las páginas de este capítulo explican los mensajes que es más probable que veas y qué puedes probar:

- [Errores de conexión](#trouble-connect): la conexión no se abrió.
- [Cuando una sesión termina](#trouble-ended): estaba abierta y luego se cerró.
- [La clave del servidor ha cambiado](#trouble-host-key).
- [El inicio de sesión sigue fallando](#trouble-sign-in).
- [Archivos y transferencias](#trouble-files).
- [Un puerto de redirección está en uso](#trouble-port).
- [Shellglow se cerró inesperadamente](#trouble-crash).
- [Linux: la bóveda necesita un llavero](#trouble-keyring).
- [Iniciar Shellglow desde la línea de comandos](#trouble-command-line).
- [Dónde guarda Shellglow tus datos](#trouble-data).

Si tu organización ofrece soporte, sus datos de contacto están en **Ajustes**, **Acerca de** (consulta [Acerca de](#settings-about)).

@index: solución de problemas; problemas; errores; mensajes de error; mesa de ayuda

## Errores de conexión {#trouble-connect}

Una conexión que no se puede abrir muestra un mensaje que empieza por uno de estos:

- **No se pudo conectar.** No se pudo llegar al servidor, o la conexión se cortó mientras se establecía.
- **Error al iniciar sesión.** Se llegó al servidor, pero no aceptó quién eres. Consulta [El inicio de sesión sigue fallando](#trouble-sign-in).
- **La identidad del servidor no es de confianza:** no se aceptó la clave del servidor. Consulta [La clave del servidor ha cambiado](#trouble-host-key).
- **No permitido.** Una regla lo impide: a menudo, una de tu organización.
- **No funcionó.** Cualquier otro caso; el resto del mensaje indica cuál.

#### Detalles comunes y qué probar

- «did not answer on port ... Puede que esté apagado, o que tengas que activar una VPN»: nada ha respondido en 15 segundos. Comprueba la dirección y el puerto del host, que el servidor esté encendido y si necesitas una VPN.
- Un mensaje del sistema después del host y el puerto, como una conexión rechazada o un nombre desconocido: comprueba que la dirección esté bien escrita y que un servidor SSH esté en marcha en ese puerto.
- «the server closed the connection. Puede que esté reiniciándose, o que rechace este equipo después de varios inicios de sesión fallidos»: espera un poco y vuelve a intentarlo; si sigue pasando, pregunta al administrador del servidor.
- «tardó demasiado en iniciar sesión»: el servidor o la red van muy lentos. Vuelve a intentarlo.
- «este equipo y el servidor no tienen ... en común»: el servidor solo habla algoritmos antiguos. Si confías en él, abre el editor del host y activa **Permitir algoritmos antiguos** (solo para dispositivos antiguos: son débiles). Si tu organización no los permite, el mensaje indica el ajuste que los limita.
- «el proxy SOCKS ...», «el proxy respondió ...», «el comando del proxy no se inició»: el problema está en el proxy del host. Comprueba su dirección, su puerto y su inicio de sesión.
- «... a través de (un host de salto) ...»: se llegó al host de salto, pero no pudo llegar al siguiente host.
- «no hay ningún servidor X en ejecución»: el host tiene activada la redirección de X11, pero no hay ningún servidor X en marcha en este equipo. Inicia uno, o desactiva la redirección de X11 para el host.
- «no se pudo configurar la redirección sin confianza», o que hace falta xauth o un servidor X: no se redirigió nada. Instala xauth, usa un servidor X que tenga la extensión SECURITY, o desactiva **Reenvío X11 no confiable** para el host si confías en el servidor con tu pantalla y tu teclado. Un programa X11 también puede ser rechazado por sí solo (no se pudo crear una cookie para él, o el servidor X ha desaparecido): no se abre, y los programas ya conectados siguen funcionando mientras el servidor X esté en marcha.

Una conexión que funcionó y se cortó después es distinta: consulta [Cuando una sesión termina](#trouble-ended).

@index: no se pudo conectar; conexión rechazada; tiempo de espera; VPN; proxy; host de salto; algoritmos antiguos; ningún algoritmo en común

## Cuando una sesión termina {#trouble-ended}

Cuando una sesión se cierra, su panel indica por qué, y el panel de un host tiene un botón **Volver a conectar**. Pulsar **Intro** en el panel hace lo mismo.

- **Sesión cerrada: el shell del servidor terminó.** Escribiste exit o logout, o el comando terminó. No pasa nada malo.
- **El shell del servidor terminó con código (un número).** El shell o el comando terminó con un código de error.
- **El servidor detuvo el shell (señal ...).** El servidor lo detuvo, por ejemplo porque el proceso se terminó a la fuerza.
- **El servidor cerró la conexión.** El servidor terminó toda la conexión sin indicar el motivo: puede que esté reiniciándose.
- **El servidor cerró la conexión y dijo: ...** Lo mismo, con el motivo que dio el servidor.
- **El servidor cerró esta sesión.** El servidor cerró esta terminal, pero no la conexión.
- **El servidor dejó de responder, así que la conexión caducó.** Varias comprobaciones de actividad no tuvieron respuesta: la red o el servidor se han bloqueado.
- **Se perdió la conexión: la red o el servidor dejaron de estar disponibles.** La red se cayó, o el servidor dejó de funcionar.
- **El programa terminó.** Una terminal de este equipo ha terminado.
- **Sesión terminada:** seguido de cualquier otro motivo.

#### Volver a conectar por sí sola

Cuando una conexión que funcionaba se corta (en lugar de terminar el shell del servidor) y **Reconectar automáticamente** está activado, el panel muestra **Conexión perdida. Reintentando en (segundos) s** y vuelve a intentarlo. La espera se duplica tras cada intento fallido, hasta **Espera máxima entre reconexiones (segundos)**. Consulta [Ajustes de SSH](#settings-ssh). Cerrar la pestaña detiene los intentos.

@index: sesión terminada; desconectado; conexión perdida; tiempo agotado; reconectar; volver a conectar; código de salida

## La clave del servidor ha cambiado {#trouble-host-key}

Cada servidor SSH tiene una clave que demuestra que sigue siendo el mismo servidor de la vez anterior. Shellglow recuerda la clave de cada servidor de confianza, y la comprueba en cada conexión.

La primera vez que te conectas a un servidor, Shellglow pregunta **¿Confiar en (servidor)?** con su huella. Si puedes, compárala con la que te dé el administrador del servidor.

Si un servidor conocido muestra una clave distinta, aparece un aviso: **La clave de (servidor) ha cambiado**, con «Alguien puede estar suplantando a este servidor, o se reinstaló. Continúa solo si sabes por qué.». Muestra el tipo de clave y la huella que tenía (**Antes**) y la que tiene **Ahora**. Puedes elegir:

- **Cancelar**: no conectarse. El panel dirá entonces **La identidad del servidor no es de confianza: su clave ha cambiado**, con la nueva huella.
- **Solo esta vez**: conectarse ahora sin recordar la nueva clave.
- **Confiar**: recordar la nueva clave a partir de ahora.

Confía en una clave cambiada solo cuando sepas por qué ha cambiado, por ejemplo porque el servidor se reinstaló o se sustituyó. Si no lo sabes, pregunta antes a su administrador.

Las claves que recuerda Shellglow aparecen en **Servidores conocidos** de la página **Claves**, donde **Olvidar** elimina una (consulta [Claves](#keys)). El ajuste **Claves de host desconocidas** decide qué pasa con los servidores que nunca se han visto; con **Solo servidores conocidos**, un servidor nuevo se rechaza con «su clave no es conocida». Una clave cambiada nunca se acepta sin preguntar.

@index: clave de host cambiada; huella; servidores conocidos; confiar en el servidor; hombre en el medio; identidad del servidor

## El inicio de sesión sigue fallando {#trouble-sign-in}

Cuando un servidor no te deja entrar, el mensaje indica el servidor y el usuario, y luego dice qué no funcionó y qué hacer; por ejemplo, «web1 no aceptó el inicio de sesión de admin. Tu clave SSH no funcionó, y el servidor no permite contraseñas. Comprueba el nombre de usuario o añade tu clave al servidor.»:

- **Tu clave SSH**: la clave elegida en el host. Si cerraste la pregunta sobre su frase de contraseña, el mensaje dice que no se probó.
- **Las claves de tu agente SSH**: las claves que guarda el agente SSH de tu sistema.
- **El servidor no permite contraseñas**: solo acepta claves, así que Shellglow no pidió ninguna contraseña.
- **Las preguntas del servidor**: lo que preguntó el servidor, como un código de un solo uso.
- **El servidor aceptó parte del inicio de sesión, pero pide más**: quiere dos formas de iniciar sesión, y Shellglow no pudo dar la segunda.

Qué probar:

- Comprueba el nombre de usuario del host. Cuando una contraseña es incorrecta, Shellglow vuelve a preguntar con «No ha funcionado. Revisa el nombre de usuario y la contraseña.».
- En el servidor, comprueba que la cuenta puede usar SSH. Algunos sistemas, como OPNsense, rechazan una cuenta que no tiene un shell de inicio o que no está en un grupo permitido, aunque la clave sea correcta.
- Para una clave con frase de contraseña, «la frase de contraseña es incorrecta, o la clave está dañada» significa que la frase no la abrió.
- Una contraseña guardada en la bóveda o leída de un gestor de contraseñas puede estar desactualizada: cámbiala en el editor del host.
- Los servidores cortan la conexión tras unos cuantos intentos fallidos. Si entonces ves «el servidor cerró la conexión», espera antes de volver a intentarlo.
- «(servidor) sigue preguntando»: el servidor hizo preguntas una tras otra sin terminar; pregunta a su administrador.

Consulta [Añadir y editar un host](#hosts-add) y [Claves](#keys).

@index: error al iniciar sesión; falló la autenticación; contraseña incorrecta; frase de contraseña; clave SSH; agente; permiso denegado

## Archivos y transferencias {#trouble-files}

Las transferencias aparecen en la lista debajo del explorador de archivos. Cada una se puede pausar con **Pausar**, continuar con **Continuar**, reintentar con **Reintentar** cuando ha fallado, y detener o limpiar con **Detener o limpiar**. **Reintentar** conserva los archivos que ya estaban terminados y continúa los que se copiaron a medias.

Mensajes comunes:

- **No permitido. el servidor no te deja hacer eso**: tu usuario no tiene permiso allí, en el servidor. Elige otra carpeta, o pregunta al administrador del servidor.
- **No ha funcionado. no encontrado: no existe ese archivo o carpeta**: se movió o se eliminó mientras tanto. Pulsa actualizar.
- **No se pudo conectar. se perdió la conexión durante la descarga** (o la subida): la conexión se cortó. Usa **Reintentar** cuando vuelva.
- «el archivo ha cambiado mientras tanto»: un archivo copiado a medias no puede continuar porque el original cambió. Empieza de nuevo.
- «no está claro adónde lleva esa ruta»: Shellglow rechazó una ruta cuyo lugar real en el servidor no pudo comprobar.

Si Shellglow pregunta antes de reemplazar archivos, es por **Confirmar antes de sobrescribir**; los archivos ocultos solo se muestran con **Mostrar archivos ocultos**. Consulta [Ajustes de transferencia de archivos](#settings-file-transfer) y [Archivos](#files).

@index: transferencia fallida; subir; descargar; permiso denegado; reintentar transferencia; archivo no encontrado

## Un puerto de redirección está en uso {#trouble-port}

Una redirección escucha en un puerto de este equipo (o del servidor, en el caso de una redirección remota). Solo un programa a la vez puede escuchar en un puerto, así que al iniciar una redirección puede fallar con:

- **No se pudo conectar. no se puede escuchar en (dirección): el puerto (número) ya lo usa otro programa**: otro programa, u otra redirección, ya usa ese puerto. Elige otro puerto, o detén el otro programa.
- «el sistema u otro programa reserva el puerto (número) para sí»: en Windows, algunos rangos de puertos están reservados por el sistema. Elige otro puerto.
- «solo el sistema puede escuchar en puertos por debajo de 1024»: en Linux y macOS, los puertos inferiores a 1024 necesitan permiso. En Linux, el mensaje indica el comando exacto para permitirlo; si no, elige un puerto superior a 1023.
- «(dirección) no es una dirección de este equipo»: la dirección de escucha no pertenece a este equipo.
- **No permitido. el servidor no permite escuchar en el puerto (número)**: en una redirección remota, el servidor lo rechazó, quizá porque el puerto ya está en uso allí o porque su configuración lo prohíbe.
- **No permitido. las redirecciones solo escuchan en localhost hasta que se active Permitir redirecciones accesibles desde la red en Ajustes**: por defecto, una redirección solo escucha en este equipo (o en el servidor, en el caso de una redirección remota). Deja la dirección vacía, o activa **Permitir redirecciones accesibles desde la red** en [Ajustes de redirección de puertos](#settings-port-forwarding).
- **No permitido. tu organización solo permite redirecciones en la dirección propia de este equipo**: consulta **Permitir redirecciones accesibles desde la red** en [Ajustes de redirección de puertos](#settings-port-forwarding).

Los mismos mensajes de «no se puede escuchar» pueden aparecer al iniciar un servidor local. Consulta [Redirección de puertos](#forwards).

@index: puerto en uso; dirección ya en uso; fallo de redirección; escuchar; puertos reservados; puertos inferiores a 1024

## Shellglow se cerró inesperadamente {#trouble-crash}

Si Shellglow alguna vez se cierra por sí solo a causa de un error, primero escribe un informe de fallo en este equipo. No se envía nada a ningún sitio.

La próxima vez que se inicie, un mensaje dice **La última vez, Shellglow se cerró inesperadamente. Se guardó un informe.** con un botón **Abrir carpeta** que abre la carpeta de informes.

Cada informe es un archivo de texto con el nombre de la fecha en que ocurrió. Contiene:

- la versión de Shellglow, el sistema y el tipo de compilación;
- qué salió mal y dónde en el programa;
- las últimas líneas que Shellglow anotó antes del error.

Las contraseñas y otros secretos se quitan antes de escribir nada. Se conservan los diez informes más recientes; los anteriores se eliminan.

Si el problema vuelve, el informe ayuda a quien lo arregle: entrégaselo a tu mesa de ayuda, o adjúntalo a un informe en la página de GitHub del proyecto después de revisarlo. Cuando un error detiene solo una tarea y no la ventana, igualmente se escribe un informe, pero no aparece ningún mensaje.

Los informes están en la carpeta **crashes** de la carpeta de datos de Shellglow (consulta [Dónde guarda Shellglow tus datos](#trouble-data)).

@index: fallo; informe de fallo; cerrado inesperadamente; abrir carpeta; informe de error

## Linux: la bóveda necesita un llavero {#trouble-keyring}

En Linux, la bóveda se vincula a tu cuenta para que su archivo no sirva en otra cuenta o equipo. Para ello, Shellglow usa las propias credenciales de systemd (systemd 256 o posterior) cuando están disponibles, y si no, el llavero de tu escritorio a través de Secret Service: **GNOME Keyring**, **KWallet** o **KeePassXC** (con su Secret Service activado).

Mensajes que puedes ver:

- **Este equipo no tiene forma de vincular la bóveda a tu cuenta. Instala GNOME Keyring, KWallet o KeePassXC (con su Secret Service activado) y vuelve a intentarlo.** Aparece al crear una bóveda cuando ninguno de ellos está disponible. Las instalaciones mínimas y algunos gestores de ventanas en mosaico no tienen llavero: instala uno de estos, asegúrate de que está en marcha y luego vuelve a crear la bóveda.
- **El llavero de tu cuenta está bloqueado o no se está ejecutando.** Desbloquea el llavero (a menudo, iniciando sesión en el escritorio) y vuelve a intentarlo.
- Al iniciar, en la pantalla de bloqueo: **Todavía no se puede comprobar la bóveda: es posible que el llavero de tu cuenta siga bloqueado.** Desbloquea el llavero y luego escribe la contraseña maestra para volver a intentarlo. Si la bóveda todavía no se abrió en esta ejecución, **Continuar sin contraseñas guardadas** te permite usar Shellglow sin ella por ahora.

Sin bóveda, Shellglow sigue funcionando, pero las contraseñas que escribes no se guardan. Si tu organización ha desactivado vincular la bóveda a tu cuenta, aparece **Esta bóveda no está vinculada a tu cuenta** en su lugar. Consulta [La bóveda](#vault).

@index: Linux; llavero; Secret Service; GNOME Keyring; KWallet; KeePassXC; systemd-creds; no se puede comprobar la bóveda

## Una sola instancia de Shellglow a la vez {#trouble-one}

Cada cuenta ejecuta un solo Shellglow. Iniciarlo otra vez trae la ventana abierta al frente, también desde la bandeja. Lo que hayas pedido, como un host, un script o una carpeta, se abre en esa ventana; mientras está bloqueada, espera hasta que la desbloquees.

A veces no puede hacerlo, y lo indica:

- **Shellglow ya está abierto con otra carpeta de datos.** Lo iniciaste con otro **--profile**. Cierra primero el que está abierto.
- **Shellglow ya está abierto en otra sesión de inicio de esta cuenta.** Está abierto en otro escritorio, por ejemplo a través de Escritorio remoto. Ciérralo allí.
- **Shellglow ya está abierto como administrador.** Los programas sin esos permisos no le pueden enviar nada. Usa su ventana, o ciérrala e inícialo de forma normal.
- **Shellglow ya está abierto, pero no responde.** Puede que todavía se esté cerrando. Espera un momento; si sigue así, termina Shellglow desde el administrador de tareas del sistema.

Si un mensaje indica que **Shellglow se actualizó, pero esta ventana sigue siendo la versión anterior**, cierra Shellglow y vuelve a abrirlo.

@index: una ventana; segunda ventana; ya abierto; ya en ejecución; iniciar dos veces; instancia única

## Iniciar Shellglow desde la línea de comandos {#trouble-command-line}

Shellglow acepta opciones cuando lo inicias desde una terminal, un acceso directo o un script. Si ya está abierto, la ventana abierta hace lo que se pidió. Ejecuta **shellglow --help** en la terminal para ver esta lista.

Conectar o abrir un archivo:

- **shellglow ssh user@host -p 2222**: se conecta. También **sftp**, **ftp**, **telnet**, **rlogin**, **mosh**, **vnc**, **rdp** y **serial**.
- **shellglow ssh://user@host:2222**: lo mismo, escrito como enlace.
- **shellglow** y un script guardado: ejecuta el script.
- **shellglow** y un archivo **.shellglow**: importa el host compartido.

Qué hacer, una cosa cada vez:

- **--open** y el nombre de un host: abre un host guardado.
- **--connect** y una dirección: se conecta sin guardar un host.
- **--exec** y un comando: lo ejecuta en una pestaña local.
- **--new-tab** y un comando: abre una pestaña que lo ejecuta.
- **--open-folder** y una carpeta: abre allí una pestaña local.
- **--run-macro** y un nombre: reproduce una macro.
- **--edit** y un archivo: lo edita.
- **--view** y una imagen: la muestra.
- **--compare-files** y dos archivos: los compara.
- **--compare-folders** y dos carpetas: las compara.
- **--import** y un archivo: importa hosts.
- **--export** y un archivo: exporta hosts.
- **--help** y **--version**: muestran esta lista, o la versión.

Opciones que se usan con cualquiera de ellas:

- **--profile** y una carpeta: guarda todo en esa carpeta. Consulta [Dónde guarda Shellglow tus datos](#trouble-data).
- **--hidden**: se inicia sin mostrar la ventana.
- **--dpi** y un número de 96 a 240: la densidad de pantalla que se usa.
- **--screenshot** y un archivo .png: guarda una imagen de la ventana, con hosts inventados, y se cierra.
- **--startup-probe**: muestra cuánto tardó en iniciarse, y se cierra.

Escribe entre comillas los nombres, comandos y carpetas que tengan espacios: **shellglow --open "Servidor web"**.

@index: línea de comandos; opciones; parámetros; acceso directo; --open; --connect; --exec; --hidden; --import; --export; --run-macro; --profile

## Dónde guarda Shellglow tus datos {#trouble-data}

Shellglow guarda todo en este equipo, en su carpeta de datos (también llamada perfil):

- Windows: **%APPDATA%\Shellglow**
- Linux: **~/.config/Shellglow** (o la carpeta Shellglow dentro de **$XDG_CONFIG_HOME**, si está definida)
- macOS: **~/Library/Application Support/Shellglow**

Una copia portátil usa una carpeta llamada **Shellglow-Data** junto al programa, cuando esa carpeta existe. La variable de entorno **SHELLGLOW_PROFILE**, o la opción de línea de comandos **--profile**, indica a Shellglow otra carpeta.

Dentro de ella:

- **shellglow.db** (un perfil anterior al cambio de nombre del programa conserva **shellyard.db**): tus hosts, grupos, fragmentos, ajustes, historial y claves de servidores conocidos.
- **logs**: registros de sesión, y registros de terminal salvo que hayas elegido otra **Carpeta para los registros de terminal**.
- **crashes**: informes de fallo.
- **audit.jsonl**: el registro de lo que hicieron los programas de IA (consulta [El registro de la IA](#ai-record)). Nunca se acorta ni se elimina por sí solo; para empezar uno nuevo, cierra Shellglow y elimina el archivo.
- **transfers**: la cola de transferencias, y las transferencias terminadas durante el tiempo que indiquen los Ajustes. **transfer-audit.jsonl** junto a ella solo existe si tú o tu organización activasteis el registro de transferencias.
- **editing**: copias de archivos de servidores mientras los editas.
- **assets**: las imágenes y la lista de hosts de tu organización, si tiene alguna.

Las contraseñas y las claves nunca se guardan allí en texto plano. Están en el archivo cifrado de la bóveda, **vault.sgv**, que siempre está en la carpeta de tu propia cuenta: **%APPDATA%\Shellglow** en Windows, **~/.local/share/shellglow** en Linux (o la carpeta shellglow dentro de **$XDG_DATA_HOME**; una fuera de tu carpeta personal se ignora). Una copia portátil no incluye la bóveda.

En macOS, el archivo de la bóveda también está en **~/Library/Application Support/Shellglow**.

Las políticas que establece tu organización se guardan en otro lugar (consulta [Políticas](#policies)).

@index: carpeta de datos; perfil; APPDATA; portátil; copia de seguridad; SHELLGLOW_PROFILE; archivo de la bóveda; dónde están mis ajustes
