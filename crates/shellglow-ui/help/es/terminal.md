# Terminales {#terminal}

La página **Terminales** muestra la terminal de la pestaña en la que estás. Cuando no hay nada abierto, dice **No hay ninguna terminal abierta** y ofrece **Hosts** y **Terminal local**.

La barra de herramientas encima de la terminal tiene, de izquierda a derecha: **Dividir a la derecha**, **Dividir abajo**, **Cuatro paneles**, **Centrar en un panel**, **Escribir en todos los paneles**, **Grabar la salida**, **Grabar una macro** y **Buscar**, y a la derecha **Guardar espacio de trabajo** y **Archivos de este host**.

#### Teclas habituales

- **Ctrl+Mayús+C** copia el texto seleccionado, y **Ctrl+Mayús+V** o **Mayús+Insert** pega.
- Selecciona texto con el ratón; un doble clic selecciona una palabra. Un clic con el botón central pega.
- Haz clic derecho para ver un menú: **Copiar**, **Pegar**, **Seleccionar todo**, **Buscar**, **Dividir a la derecha**, **Dividir abajo**, **Archivos de este host**, **Resaltando…**, **Solo lectura**, **Borrar el historial de desplazamiento**, **Restablecer terminal** y **Guardar el texto en un archivo**.
- **Mayús+Re Pág** y **Mayús+Av Pág** desplazan hacia atrás por la salida anterior. Cuando has subido, aparece **Volver al presente** en la barra de herramientas y te lleva al final; escribir también lo hace.
- **Ctrl+=** y **Ctrl+-** aumentan o reducen el texto.
- **Ctrl+Espacio** sugiere los comandos que escribiste antes.

Cuando la terminal se hace más estrecha o más ancha, por ejemplo al abrir a su lado el panel de archivos, el texto que ya está en pantalla se vuelve a ajustar al nuevo ancho, como en otras terminales: el final de una línea larga pasa a la fila siguiente, empezando por su borde izquierdo. Lo que el servidor dibujó para el ancho anterior, como un mensaje de bienvenida, puede verse roto hasta que se vuelva a imprimir. El servidor recibe el nuevo tamaño cuando dejas de cambiarlo.

Los enlaces de la salida se pueden pulsar. Si el texto de un enlace oculta a dónde lleva de verdad, Shellglow pregunta antes **¿Abrir este enlace?**. **Solo lectura** impide que lo que escribes llegue a la sesión, lo que resulta útil cuando solo quieres mirar.

Puedes cambiar la fuente, los colores, el cursor y el historial de desplazamiento en [Ajustes](#settings). Todos los atajos de teclado están en [Atajos de teclado](#shortcuts).

@index: terminal; copiar; pegar; historial de desplazamiento; Ctrl+Mayús+C; Ctrl+Mayús+V; zoom; solo lectura; menú del clic derecho; reajustar texto; cambiar tamaño; volver al presente

## Pestañas {#terminal-tabs}

Cada sesión se abre en una pestaña a lo largo de la barra de título. Un punto en la pestaña muestra su estado: verde cuando está conectada, ámbar mientras se conecta o vuelve a intentarlo, y rojo cuando ha terminado. Una pestaña con salida nueva que no has visto se muestra en negrita, con un pequeño punto.

La marca de una pestaña tiene forma además de color: un punto lleno cuando está conectada, un anillo mientras se conecta o vuelve a intentarlo, y una cruz cuando ha terminado. Desde el teclado, **Tab** llega a la pestaña que está delante; **Izquierda** y **Derecha** se mueven por las pestañas, **Intro** abre una, **F2** la renombra, **Supr** la cierra y **Mayús+F10** abre su menú. En una terminal, que conserva esas teclas, busca **Renombrar pestaña** y **Menú de pestaña** con **Ctrl+K**, o asígnales teclas en [Atajos de teclado](#shortcuts).

#### Abrir y cerrar

- **Ctrl+T** o el botón **+** (**Nueva pestaña**) abre una pestaña nueva con tus hosts, lista para que elijas uno o escribas una dirección.
- **Ctrl+Mayús+T** abre una terminal en este equipo.
- Cierra una pestaña con su **×** (**Cerrar pestaña**), con un clic del botón central, o con **Cerrar** en su menú. Si algo sigue conectado, Shellglow pregunta antes **¿Cerrar esta pestaña?**.
- **Ctrl+Mayús+W** cierra el panel en el que estás, en la página Terminales y en una pestaña nueva.
- Una terminal de este equipo cuenta como conectada hasta que termina su shell; una vista de los comandos de un programa de IA no cuenta. Para cerrar sin que se te pregunte, desactiva **Confirmar antes de cerrar una sesión en ejecución** en [Ajustes › Terminal](#settings-terminal).

#### Moverse entre pestañas

**Ctrl+Tab** va a la pestaña siguiente y **Ctrl+Mayús+Tab** a la anterior. **Alt+1** a **Alt+9** saltan directamente a una pestaña.

#### Reorganizar

- Arrastra una pestaña por la barra para cambiarla de sitio.
- Arrastra una pestaña fuera de la ventana para darle su propia ventana. Las pestañas de esa ventana funcionan igual.
- Para devolverla, haz clic derecho sobre ella y elige **Volver a la ventana principal**. **Abrir en su propia ventana**, en el mismo menú, hace lo contrario.
- Arrastra una pestaña hacia abajo, sobre la terminal, y cuando diga **Suelta para mostrarlo junto a estos**, suéltala: se convierte en un panel junto a los demás.
- Mantén una pestaña arrastrada sobre otra un momento para traer esa otra al frente.

Haz doble clic en una pestaña, o elige **Cambiar nombre** en su menú, para darle otro nombre. **Color de la pestaña** en el editor de host colorea las pestañas de un host.

#### Pestañas de programas de IA

Cuando un programa de IA trabaja en una pestaña, la pestaña indica qué programa es. Lo que escribes en una terminal que un programa tiene no se envía, ni se guarda para enviarlo después; toma el control de la terminal para escribir allí. Para permitir que un programa de IA escriba en una terminal que abriste, elige **Compartir con agente de IA…** en el menú de la pestaña. Consulta [A quién escucha una terminal](#ai-share).

@index: pestañas; nueva pestaña; cerrar pestaña; Ctrl+T; Ctrl+Tab; arrastrar pestaña; ventana propia; renombrar pestaña; terminal de IA; compartir con agente de IA

## Paneles divididos {#terminal-split}

Una pestaña puede mostrar hasta 16 terminales una junto a otra, llamadas paneles.

- **Dividir a la derecha** (**Ctrl+Mayús+D**) añade un panel junto al que estás.
- **Dividir abajo** (**Ctrl+Mayús+E**) añade un panel debajo de él.
- **Cuatro paneles** llena la pestaña con una cuadrícula de cuatro.

Un panel nuevo abre otra sesión con el mismo host, u otro shell en este equipo.

Arrastra el espacio entre dos paneles para cambiar su tamaño. Haz clic en un panel, o usa **Alt+Mayús** con una tecla de flecha, para moverte entre paneles. El panel en el que estás tiene un borde de color.

#### Cambiar el tamaño desde el teclado

**Ctrl+Alt+Mayús** con una tecla de flecha (en Linux, **Ctrl+Mayús** con una tecla de flecha; en un Mac, **⇧⌘** con una tecla de flecha) mueve un borde del panel en el que estás, un paso cada vez: su borde derecho o inferior cuando hay un panel más allá, y si no, su borde izquierdo o superior. Un panel nunca se hace demasiado pequeño para usarlo, y el teclado sigue donde estaba. Con un solo panel, esas teclas van al programa de la terminal. En un Mac no hacen nada en ese caso.

**Panel más grande**, **Panel más pequeño** e **Igualar paneles** están en el menú del clic derecho y en la paleta de comandos, que también tiene las cuatro direcciones. Ninguna de las tres tiene teclas hasta que les asignes algunas en [Ajustes › Atajos de teclado](#settings-keyboard-shortcuts).

La línea entre dos paneles también se puede alcanzar con **Tab** desde la barra de herramientas: las teclas de flecha la mueven, **Inicio** iguala los paneles y **Esc** vuelve al panel. Los tamaños se guardan con la pestaña, así que un espacio de trabajo los recupera.

#### Mover un panel

Cada panel tiene una barra de título. Arrástrala:

- sobre otro panel para intercambiarlos (**Cambiar posiciones**);
- sobre las pestañas para convertirlo en una pestaña propia (**Pestaña propia**);
- fuera de la ventana para darle una ventana propia (**Ventana propia**).

Cierra un panel con la **×** de su barra de título. Si su terminal sigue conectada, Shellglow pregunta antes **¿Cerrar este panel?**. Cuando una pestaña tiene un solo panel, la barra de título se oculta.

@index: paneles divididos; dividir a la derecha; dividir abajo; cuatro paneles; cuadrícula; Ctrl+Mayús+D; Ctrl+Mayús+E; mover panel

## Modo de enfoque {#terminal-focus}

Cuando una pestaña tiene varios paneles, **Centrar en un panel** (el botón de la barra de herramientas) muestra solo el panel en el que estás, ocupando toda la pestaña. Los demás paneles siguen funcionando fuera de la vista.

Haz clic de nuevo en el botón para ver otra vez todos los paneles. Dividir la pestaña también los vuelve a mostrar todos.

El modo de enfoque pertenece a la pestaña: las demás pestañas conservan su propia disposición.

@index: modo de enfoque; un panel; tamaño completo; ampliar panel

## Escribir en varios paneles {#terminal-broadcast}

A veces quieres escribir lo mismo en varios servidores a la vez, por ejemplo para comprobar un ajuste en cada uno.

1. Abre los servidores como paneles de una pestaña (consulta [Paneles divididos](#terminal-split)).
2. Haz clic en **Escribir en todos los paneles** en la barra de herramientas.
3. La barra de título de cada panel tiene ahora un botón **Escribe también aquí**. Actívalo en cada panel que deba recibir lo que escribes.

Lo que escribes en el panel en el que estás se envía entonces también a todos los paneles que elegiste. Haz clic de nuevo en **Escribir en todos los paneles** para detenerlo.

Ten cuidado: un comando escrito así se ejecuta a la vez en todos los servidores elegidos. Para enviar un comando guardado a muchos hosts, a menudo es más claro un fragmento (consulta [Fragmentos](#snippets)).

@index: difusión; escribir en todos los paneles; escribe también aquí; varios servidores; enviar a todos

## Grabar la salida y las macros {#terminal-record}

#### Grabar la salida

Haz clic en **Grabar la salida** en la barra de herramientas para guardar todo lo que muestra la terminal en un archivo de registro. Shellglow indica **Grabando esta sesión**, y aparece un punto rojo en el panel. Haz clic de nuevo para detener la grabación (**Grabación detenida**).

Para grabar un host cada vez, activa **Grabar la salida** en la sección **Terminal** del editor de hosts. Tus registros están en la página [Registros](#logs).

#### Grabar una macro

Una macro recuerda lo que escribes, para que puedas reproducirlo más tarde.

1. Haz clic en **Grabar una macro**.
2. Escribe como de costumbre.
3. Haz clic de nuevo en el botón para detener la grabación. Shellglow indica **Macro guardada como**, seguido de su nombre.

Tus macros se guardan junto a tus fragmentos, donde puedes renombrarlas, editarlas y reproducirlas (consulta [Macros](#snippets-macros)).

Tu organización puede desactivar las macros.

@index: grabar la salida; registro de sesión; grabación; macro; grabar una macro; reproducir

## Buscar texto {#terminal-find}

Para buscar texto en una terminal, incluido lo que ya se ha desplazado fuera de la parte superior:

1. Pulsa **Ctrl+Mayús+F**, haz clic en **Buscar** en la barra de herramientas, o elige **Buscar** en el menú del clic derecho.
2. Escribe en el cuadro **Buscar en esta terminal**. Las coincidencias se marcan mientras escribes, y el cuadro indica cuántas hay.
3. Pulsa **Intro** o haz clic en **Anterior** para ir a la coincidencia de arriba, y en **Siguiente** para la de abajo.
4. Pulsa **Esc** o haz clic en **Cerrar** cuando hayas terminado.

Hasta dónde puedes buscar hacia atrás depende de cuántas líneas guarda la terminal, lo que puedes cambiar en [Ajustes](#settings).

@index: buscar; buscar en la terminal; Ctrl+Mayús+F; buscar en el historial de desplazamiento

## Copiar y pegar con seguridad {#terminal-paste}

Pegar en una terminal ejecuta comandos, así que Shellglow revisa antes lo que pegas. Si tiene varias líneas, o parece peligroso, Shellglow lo muestra en una ventana **¿Pegar esto?** en lugar de pegarlo directamente.

La ventana indica lo que encontró, por ejemplo que el texto:

- tiene varias líneas, y cada una puede ejecutarse a la vez;
- descarga algo y lo ejecuta de inmediato;
- cambia un archivo de inicio de tu shell;
- descomprime archivos en todo el sistema, o puede eliminar o sobrescribir mucho;
- tiene caracteres que no ves, caracteres de control, o letras que solo parecen normales;
- termina con un salto de línea, así que se ejecuta de inmediato.

Las palabras de riesgo se marcan en el texto: en rojo **Puede que no se pueda deshacer**, en ámbar **Modifica el sistema**. **Puedes cambiar antes el texto.** Después, elige **Pegar** (o **Ctrl+Intro**), o **Cancelar** (o **Esc**).

Shellglow también marca el texto pegado para que los programas que lo admiten no lo ejecuten como si lo hubieras escrito tú. Puedes desactivar estas comprobaciones, y añadir una pausa tras cada línea para dispositivos serie lentos, en [Ajustes](#settings).

@index: protección al pegar; ¿Pegar esto?; pegado peligroso; pegado de varias líneas; pegado entre corchetes; portapapeles

## Shells locales {#terminal-local}

Shellglow también abre terminales en el equipo que tienes delante.

Los shells que encuentra aparecen en **Este equipo** de la página **Hosts**. En Windows pueden ser PowerShell 7, PowerShell, Símbolo del sistema, Git Bash y cada distribución de WSL instalada. En Linux y macOS son tu propio shell y los demás instalados, como bash y zsh. Haz clic en uno para abrirlo. En el Flatpak son los shells propios de tu equipo, ejecutados fuera del sandbox, y no los que hay dentro de él.

**Ctrl+Mayús+T**, el botón **Terminal local** y **Nuevo terminal** en el menú de la bandeja abren el primer shell de la lista.

Para conservar un shell concreto con sus propios ajustes, añade un host y elige el tipo de shell local (con un **Programa**) o **WSL** (con una **Distribución**). Consulta [Tipos de conexión](#hosts-protocols).

Si arrastras un archivo de tu equipo a una terminal local, se escribe su nombre, listo para un comando.

Tu organización puede desactivar los shells locales.

@index: shell local; PowerShell; Símbolo del sistema; Git Bash; WSL; bash; terminal local; Ctrl+Mayús+T

## Archivos junto a una terminal {#terminal-files}

Mientras trabajas en una terminal SSH, puedes ver los archivos del servidor junto a ella. Junto a un shell de este equipo, el panel muestra los archivos de este equipo. Haz clic en **Archivos de este host** (**Archivos de este equipo** para un shell local) en la barra de herramientas, o elígelo en el menú del clic derecho. Se abre un panel de archivos a la derecha; arrastra su borde izquierdo para ensancharlo o estrecharlo, y haz clic en **Ocultar archivos** para cerrarlo.

Con **Seguir la carpeta de la terminal** activado, el panel de archivos se mueve a la carpeta en la que está la terminal cada vez que cambias de carpeta. Esto funciona con PowerShell, Símbolo del sistema y Git Bash en Windows, y con los shells de Linux. Otros shells locales se siguen cuando le indican a Shellglow dónde están. Si activas esta opción mientras hay un shell local abierto, abre una pestaña nueva para que funcione. En el Flatpak, un shell local solo se sigue cuando le indica a Shellglow dónde está.

En el panel de archivos puedes:

- abrir carpetas y editar archivos, como en la página [Archivos](#files);
- elegir archivos y hacer clic en **Descargar** para copiarlos a tu carpeta de Descargas;
- arrastrar archivos desde tu equipo sobre él (**Suelta para copiar aquí**) para copiarlos a la carpeta que se muestra.

Junto a un shell local no hay nada que descargar, y un archivo que sueltas tiene su nombre escrito en la terminal.

Para llevar la terminal a una carpeta, haz clic derecho en la carpeta en el panel de archivos y elige **Ir aquí en la terminal**. Shellglow escribe el comando que cambia de carpeta en esa terminal, y solo en esa, aunque estés escribiendo en varios paneles a la vez; el shell conserva todo lo demás, como su historial y sus variables. Después, el teclado vuelve a la terminal. Se ofrece para una sola carpeta a la vez, mientras la terminal está conectada y no es de solo lectura.

Shellglow solo ejecuta el comando en el shell con el que se abrió la terminal, y solo mientras ese shell espera en una línea de comandos vacía: nunca encima de algo ya escrito, dentro de un programa o de una petición de contraseña, ni mientras un programa de IA usa la terminal. Puede saberlo con los shells de este equipo (excepto en el Flatpak) y los de servidores Linux, cuando el shell muestra su indicador habitual, uno que termina en $, #, %, > o ❯ y un espacio, o uno cuyo principio y final marca (OSC 133, a menudo llamado integración del shell; Fish lo hace a partir de la versión 4.3). En PowerShell, Símbolo del sistema, Ksh, Nushell y Fish anterior a la versión 4, un indicador personalizado tiene que estar marcado; en los demás, también uno que ya tenga antes uno de esos signos y un espacio, como en una carpeta llamada C# Projects. Un indicador que es solo > cuenta como la petición del resto de un comando, excepto en tcsh, donde es el habitual. En un shell sin editor de línea, como dash, solo cuenta el indicador habitual. Algunas preguntas son idénticas a un indicador, como las que se hacen con **read -e** en Bash: respóndelas primero, o el comando contará como respuesta. El indicador de las líneas siguientes de un comando también puede parecerlo, si lo cambiaste tú o un tema de tu shell (**PS2**): termina antes ese comando o pulsa Ctrl+C, o el de Shellglow pasará a formar parte de él.

Cuando el comando no se ejecuta, un mensaje indica por qué. Si no hay nada escrito y, aun así, la línea parece una línea de comandos vacía, por ejemplo después de **sudo -i** o mientras se ejecuta un programa que tus archivos de inicio pusieron en segundo plano, el mensaje ofrece **Escribirlo**, que pone allí el comando sin ejecutarlo, para que puedas revisarlo y pulsar Intro tú. En la mayoría de los demás casos ofrece **Copiar comando**. Lo que escribes cuenta como escrito hasta que pulsas Intro o Ctrl+C, incluso una tecla que recibió un programa, como q.

Una letra como é, y algunos signos, pueden aparecer como números en el comando, para que el shell los lea bien. Es posible que Fish anterior a la versión 3.4 no los lea después de **Escribirlo** o **Copiar comando**. Una ruta que no se puede escribir de forma segura se rechaza. Los shells de servidores Windows y las carpetas de red sin letra de unidad no son compatibles.

Las transferencias aparecen en la parte inferior del panel. Cuando no hay archivos que mostrar, el panel indica por qué: **No hay archivos que mostrar** cuando la pestaña no es ni una conexión SSH ni un shell de este equipo (WSL tiene sus propios archivos), con **Elige un host** y **Archivos de este equipo**; **Conectando…** mientras la terminal se conecta; y **No conectado** una vez que su conexión ha terminado, con **Volver a conectar** para un host guardado. Los archivos aparecen solos en cuanto la terminal está conectada, también después de volver a conectarse, y el panel nunca muestra archivos de una conexión que ha terminado.

@index: panel de archivos; archivos junto a la terminal; Seguir la carpeta de la terminal; Ir aquí en la terminal; cd; descargar; subir; arrastrar y soltar

## Volver a conectar {#terminal-reconnect}

Cuando una conexión no funciona simplemente bien, una nota en la parte inferior del panel indica qué está pasando, como **Conectando…** o por qué terminó la sesión. Cuando vuelve a conectarse, la nueva sesión empieza en una línea propia, debajo de lo que muestra la terminal. Con un puerto serie, el texto continúa donde se quedó.

#### Cuando la conexión se corta

Si se pierde una conexión, Shellglow vuelve a intentarlo por sí solo y muestra **Conexión perdida. Reintentando en** tantos segundos. La espera crece tras cada intento, hasta un límite (60 segundos, salvo que lo cambies en [Ajustes](#settings)).

Puedes desactivarlo para un host con **Volver a conectar cuando se corte la línea** en el editor de hosts, o para todos los hosts en Ajustes.

#### Cuando la sesión ha terminado

Cuando la sesión termina, por ejemplo porque cerraste sesión o el servidor cerró la conexión, la nota indica por qué. Elige **Volver a conectar**, o pulsa **Intro** en el panel, para iniciarla de nuevo. **Cerrar** cierra el panel.

Si una conexión sigue fallando, consulta [Errores de conexión](#trouble-connect) y [Cuando una sesión termina](#trouble-ended).

@index: volver a conectar; conexión perdida; volver a conectar; conexión caída; sesión terminada

## Claves de servidor {#terminal-server-keys}

Cada servidor SSH tiene una clave que demuestra que es el servidor que querías. Shellglow recuerda la clave de cada servidor y la comprueba cada vez que te conectas.

#### Un servidor nuevo

La primera vez que te conectas a un servidor, Shellglow pregunta si confiar en él, y muestra su huella. **No te habías conectado antes a este servidor. Comprueba que su huella es la que esperas.** Elige:

- **Confiar** para conectarte y recordar la clave;
- **Solo esta vez** para conectarte sin recordarla;
- **Cancelar** para detenerte.

#### Una clave cambiada

Si la clave de un servidor es distinta de la que recuerda Shellglow, te avisa de que la clave del servidor ha cambiado (**La clave de**, seguido del nombre del servidor, **ha cambiado**), y muestra ambas claves (**Antes:** y **Ahora:**). **Alguien puede estar suplantando a este servidor, o se reinstaló. Continúa solo si sabes por qué.** Si no estás seguro, elige **Cancelar** y pregunta a quien se ocupe del servidor.

El ajuste **Claves de host desconocidas** puede aceptar servidores nuevos sin preguntar, o rechazar cualquier servidor que no se conozca ya. Una clave cambiada nunca se acepta en silencio.

@index: clave de servidor; clave de host; huella; confiar; solo esta vez; clave cambiada; hosts conocidos
