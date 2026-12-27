# Primeros pasos {#start}

Te damos la bienvenida a Shellglow. Este capítulo te muestra la ventana, explica qué ocurre la primera vez que la abres y te ayuda a hacer tu primera conexión.

Si tienes prisa:

1. Escribe una dirección como **ssh anna@192.168.1.20** en el cuadro de la parte superior de la página **Hosts**.
2. Pulsa **Intro**.
3. Responde a las preguntas que te haga Shellglow: si quieres confiar en el servidor y tu contraseña.

Lo demás de esta ayuda puede esperar hasta que lo necesites. Pulsa **F1** en cualquier página para ir directamente a la parte de la ayuda sobre esa página.

@index: primeros pasos; empezar; bienvenida; introducción

## Qué es Shellglow {#start-about}

Shellglow es un espacio de trabajo para conectarte a otros equipos: servidores, dispositivos de red, máquinas virtuales y el equipo que tienes delante. Lo reúne todo en una sola ventana.

Con Shellglow puedes:

- mantener una lista de tus **Hosts**, organizada en grupos, con sus datos de inicio de sesión;
- abrir terminales en pestañas, y dividir una pestaña en varios paneles;
- explorar y copiar archivos entre tu equipo y un servidor;
- abrir túneles para llegar a servicios que solo son visibles desde el otro extremo (**Redirección**);
- guardar los comandos que usas a menudo como **Fragmentos**, y grabar macros;
- escribir **Scripts** que funcionan en muchos hosts y muestran lo que han encontrado;
- crear y gestionar claves SSH, guardar registros, usar herramientas de red y ejecutar pequeños servidores en este equipo;
- dejar que los programas de IA te ayuden, pero solo con tu permiso.

Shellglow habla SSH, y también Telnet, puertos serie, VNC y otros tipos de conexión (consulta [Tipos de conexión](#hosts-protocols)). Las contraseñas se guardan en una bóveda cifrada en tu equipo (consulta [La bóveda](#vault)), o se leen desde tu gestor de contraseñas.

Es posible que tu organización haya configurado algunas cosas para ti. Cuando es así, el ajuste aparece como gestionado y no se puede cambiar (consulta [Directivas de la empresa](#policies)).

@index: Shellglow; qué hace; funciones; cliente SSH; programa de terminal

## La ventana {#start-window}

La ventana de Shellglow tiene tres partes.

#### La barra lateral

A la izquierda está la barra lateral, con una entrada para cada página: **Hosts**, **Terminales**, **Archivos**, **Redirección**, **Fragmentos**, **Scripts**, **Claves**, **Registros**, **Herramientas** y **Servidores locales**. En la parte inferior están **Acceso de IA** y **Ajustes**. El número junto a **Terminales** indica cuántas terminales están abiertas.

Haz clic en el logotipo de Shellglow, arriba, para plegar la barra a sus iconos, y haz clic de nuevo para que vuelvan los textos. En una ventana estrecha, la barra se pliega sola. Cuando está desplegada, tus **Espacios de trabajo** guardados también aparecen en ella (consulta [Espacios de trabajo](#start-workspaces)).

#### La barra de título

En la parte superior están tus pestañas, con un botón **+** (**Nueva pestaña**) después de la última. A la derecha están el cuadro **Ir a o ejecutar…**, el botón de ayuda y los botones de la ventana **Minimizar**, **Maximizar** y **Cerrar ventana**. Arrastra una parte vacía de la barra de título para mover la ventana, y haz doble clic en ella para que la ventana ocupe toda la pantalla.

Cuando hay una nueva versión de Shellglow lista, aparece en la barra de título un botón como **Actualizar a 1.4** (consulta [Actualizaciones](#updates)).

#### La página

El resto de la ventana muestra la página que elegiste en la barra lateral. Los mensajes breves aparecen en la esquina inferior derecha durante unos segundos; algunos tienen un botón como **Deshacer**.

@index: ventana; barra lateral; barra de título; páginas; diseño

### La paleta de comandos {#start-palette}

La paleta de comandos es la forma más rápida de llegar a cualquier sitio de Shellglow. Ábrela con **Ctrl+K**, o haz clic en el cuadro **Ir a o ejecutar…** de la barra de título.

Empieza a escribir, y la paleta muestra lo que coincide:

- tus hosts, para conectarte a uno de inmediato;
- las páginas de Shellglow, como **Ajustes** o **Claves**;
- tus fragmentos;
- tus scripts, cuando la página Scripts los haya listado;
- las herramientas, por su nombre, como **Escaneo de puertos** o **Comparar archivos**;
- acciones, como abrir una pestaña nueva, **Escribir en todos los paneles**, **Grabar la salida**, exportar hosts o abrir esta ayuda.

Lo que tu organización ha desactivado sigue apareciendo en la lista, y lo indica.

No hace falta escribir las palabras completas: basta con las primeras letras de cada palabra, en orden. Usa las teclas de flecha **Arriba** y **Abajo** para elegir, y **Intro** para ejecutar lo elegido. **Esc** cierra la paleta.

También puedes escribir una conexión directamente, por ejemplo **ssh admin@10.0.0.5**. Si no coincide nada, la paleta lo indica y te recuerda que puedes escribir **ssh usuario@host** para conectarte.

@index: paleta de comandos; Ctrl+K; Ir a o ejecutar; búsqueda rápida; teclado

### Ayuda en la aplicación {#start-help}

Esta ayuda está integrada en Shellglow, así que funciona sin conexión a internet.

- Pulsa **F1** para abrir la ayuda en la parte sobre la página en la que estás.
- O haz clic en el botón redondo **?** (**Ayuda**), justo a la izquierda del cuadro **Ir a o ejecutar…** de la barra de título.

La ayuda tiene un índice de contenido, un índice de palabras y un cuadro de búsqueda. Los enlaces del texto te llevan a otras partes de la ayuda.

@index: ayuda; F1; manual; guía de usuario; botón de interrogación

## La primera vez que lo abres {#start-first}

La primera vez que abres Shellglow, va directamente a la página **Hosts**. Tu lista está vacía, así que la página dice **Tu lista está vacía** y ofrece **Nuevo host** e **Importar**.

Si tu organización tiene un aviso para ti, se muestra primero: léelo y elige **Aceptar**. Si es obligatorio aceptarlo, **Rechazar y salir** cierra Shellglow.

#### Configurar la bóveda

Shellglow no te obliga a crear nada para empezar. Pero para guardar las contraseñas en este equipo, necesita su bóveda cifrada. Mientras no exista, Shellglow simplemente te pide una contraseña cada vez que te conectas.

Para crear la bóveda, abre **Ajustes**, busca **Bóveda** y, junto a **Todavía no hay bóveda**, elige **Configurar**. Tendrás que:

1. elegir una contraseña maestra y escribirla dos veces, y luego elegir **Crear bóveda**;
2. ver **Tu código de recuperación** una sola vez: anótalo o guárdalo en un gestor de contraseñas, y luego elige **Lo he guardado**;
3. que se te ofrezca un PIN, para volver rápidamente después de que Shellglow se bloquee solo.

El capítulo [La bóveda](#vault) explica todo esto con detalle, incluidos [el PIN](#vault-pin) y [el código de recuperación](#vault-recovery).

@index: primer inicio; bóveda; contraseña maestra; configurar; código de recuperación; lista de hosts vacía

## Conectarte por primera vez {#start-quick}

No necesitas guardar un host antes de conectarte. En la página **Hosts**, el cuadro de la parte superior dice **Busca un host, o escribe ssh usuario@host**. Escribe a dónde quieres ir y pulsa **Intro**, o elige **Conectar**.

Shellglow entiende lo que escribirías en una terminal, por ejemplo:

- **anna@server.example.com** o **server.example.com**
- **ssh anna@server.example.com -p 2222**
- **anna@server.example.com:2222**
- **telnet 192.168.1.1**, **mosh**, **sftp**, **ftp**, **ftps**, **vnc**, **rdp** seguido de una dirección
- **serial COM3 115200**
- enlaces como **sftp://anna@server.example.com**

Si lo que escribiste coincide exactamente con un solo host guardado, Shellglow se conecta a ese host. La contraseña escrita en la dirección no se tiene en cuenta, y se te pide de forma correcta.

La primera vez que llegas a un servidor, Shellglow te pregunta si quieres confiar en su clave (consulta [Claves de servidor](#terminal-server-keys)). Después te pide el nombre de usuario y la contraseña, salvo que una clave o el agente SSH te identifique (consulta [Iniciar sesión](#hosts-sign-in)).

La sesión se abre en una pestaña nueva. Para conservarla para la próxima vez, haz clic con el botón derecho en la pestaña y elige **Guardar sesión** (consulta [Historial de sesiones](#hosts-history)).

@index: conexión rápida; conectar; ssh usuario@host; primera conexión; dirección; puerto

## Espacios de trabajo {#start-workspaces}

Un espacio de trabajo recuerda un conjunto de pestañas, con sus paneles divididos, para que puedas volver a abrirlas todas de una vez. Es útil para trabajo al que vuelves con frecuencia, como «servidores web» o «el laboratorio».

#### Guardar un espacio de trabajo

1. Abre las pestañas y los paneles que quieres conservar.
2. En la página **Terminales**, haz clic en **Guardar espacio de trabajo** en la barra de herramientas (el icono del disquete), o búscalo en la paleta de comandos.
3. Escribe un **Nombre del espacio de trabajo** y confírmalo.

#### Abrir un espacio de trabajo

Los espacios de trabajo guardados aparecen en **Espacios de trabajo** en la barra lateral (despliega la barra si solo ves iconos). Haz clic en uno para volver a abrir sus pestañas y paneles: cada panel se conecta a su host o abre su shell local. Una conexión rápida que nunca se guardó como host no se puede volver a abrir, así que se omite. Cada shell local se abre con el shell que elegiste para él, en su carpeta. Si un panel no se puede abrir, por ejemplo porque se eliminó su host o porque su shell ya no está instalado, los demás paneles se abren igualmente y un mensaje indica el nombre de la pestaña en la que estaba. Un espacio de trabajo guardado con una versión anterior no indica qué shell usaba un panel local: vuelve a abrir esos shells y guarda el espacio de trabajo.

Para eliminar un espacio de trabajo, pasa el puntero sobre él y haz clic en la **×** que aparece, o selecciónalo con el teclado y pulsa **Supr**.

#### Recuperar la última sesión

Cuando inicias Shellglow y tu última sesión tenía pestañas abiertas, la página **Hosts** dice **Tu última sesión tenía pestañas abiertas.** Elige **Recuperarlas** para volver a abrirlas.

@index: espacios de trabajo; guardar espacio de trabajo; restaurar pestañas; recuperarlas; conjuntos de pestañas

## La bandeja del sistema y el cierre {#start-tray}

Shellglow pone un icono en la bandeja del sistema, junto al reloj. Haz clic en él para volver a mostrar la ventana. Haz clic con el botón derecho para ver un menú:

- **Mostrar Shellglow**
- **Nuevo terminal**
- **Ir a o ejecutar…**
- **Bloquear**
- **Detener el acceso de IA** (consulta [El interruptor de corte de la IA](#ai-kill))
- **Salir de Shellglow**

#### Cerrar la ventana

La primera vez que cierras la ventana principal, Shellglow pregunta **¿Mantener Shellglow en ejecución en la bandeja?** Elige **Mantener en la bandeja** para dejar las conexiones, las redirecciones y los servidores locales funcionando en segundo plano, o **Salir** para cerrarlo todo. Puedes cambiar tu respuesta más adelante en [Ajustes](#settings).

Cuando cerrar algo acabaría con algo en marcha, Shellglow pregunta **¿Cerrar Shellglow?** y enumera lo que se detendría, con la cantidad: terminales conectadas, escritorios remotos conectados, transferencias en curso o en espera, transferencias que no podrán continuar tras un reinicio, archivos que editaste en otro programa y que todavía no se enviaron de vuelta a su servidor, hosts que siguen ejecutando un fragmento y scripts que siguen en ejecución. Antes de eso se pregunta por los documentos con cambios sin guardar: consulta [Editar archivos](#files-edit). Elige **Cerrar** para salir, o **Cancelar** para seguir como antes. Las transferencias que pueden continuar tras un reinicio esperan en la lista la próxima vez que se inicie Shellglow (consulta [Copiar y transferencias](#files-transfers)), y los archivos editados que no se enviaron de vuelta se quedan en este equipo. Si vuelves a pedir el cierre mientras la pregunta sigue abierta, no se abre una segunda. La misma pregunta aparece desde el botón de cerrar y desde **Salir de Shellglow** en la bandeja, salvo mientras Shellglow está bloqueado: consulta [La pantalla de bloqueo](#vault-lock).

Cuando solo quedan transferencias que pueden continuar tras un reinicio, **Cerrar cuando terminen las transferencias** mantiene Shellglow abierto hasta que terminen y luego lo cierra; **Mantener abierto** en el mensaje que aparece anula esa opción.

Si se preguntará por las terminales y los escritorios remotos depende de **Confirmar antes de cerrar una sesión en ejecución** y de **Preguntar antes de cerrar un escritorio conectado** en [Ajustes](#settings). Todo lo demás que enumera la pregunta siempre se consulta.

En Linux, el escritorio debe tener una bandeja. KDE Plasma, Cinnamon, Xfce y Ubuntu la tienen; en otros escritorios GNOME, instala y activa la extensión **AppIndicator and KStatusNotifierItem Support**. Sin bandeja, cerrar la ventana sale de Shellglow.

En macOS, la bandeja es la barra de menús, en la parte superior de la pantalla, y las preguntas y los ajustes de Shellglow dicen **barra de menús** donde dirían bandeja. Haz clic en el icono de Shellglow ahí para ver el mismo menú; **Mostrar Shellglow** vuelve a mostrar la ventana. Hacer clic en Shellglow en el Dock, o volver a abrirlo, también muestra la ventana, aunque el icono de la barra de menús no se vea, por ejemplo detrás de la cámara.

Cuando algo se detendría, ⌘Q pregunta **¿Cerrar Shellglow?**, igual que lo hace **Salir de Shellglow** en el menú del icono de Shellglow, y lo mismo ocurre con **Salir** del Dock, al cerrar sesión, al reiniciar y al apagar. Cuando Shellglow pregunta, el Mac no cierra la sesión, ni reinicia ni apaga: responde y vuelve a intentarlo. Mientras Shellglow está bloqueado y hay algo en ejecución o un documento sin guardar, te pide que salgas por segunda vez; en ese caso, la segunda vez se detiene lo que está en marcha y se pierde lo que no está guardado. Todavía no en macOS: los scripts importados (tus propios scripts Lua en ejecución), las herramientas que leen datos del sistema (hardware, los puertos en uso, el escaneo de red), Option como Meta en las terminales y atajos predeterminados propios del Mac (algunas teclas por defecto las reserva macOS o escriben caracteres, incluido cambiar de pestaña; consulta [Atajos de teclado](#shortcuts)).

@index: bandeja del sistema; icono de la bandeja; barra de menús; cerrar; salir; seguir en ejecución en segundo plano; minimizar a la bandeja; Dock; cerrar sesión; apagar
