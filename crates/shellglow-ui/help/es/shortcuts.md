# Atajos de teclado {#shortcuts}

Todo lo que hay en Shellglow se puede usar con el teclado. Este capítulo enumera los atajos que existen, agrupados según dónde funcionan, con sus teclas tal como vienen. La mayoría se pueden cambiar, quitar o asignar otras teclas en [Ajustes › Atajos de teclado](#settings-keyboard-shortcuts), que siempre muestra las teclas tal como están ahora.

Algunas cosas que conviene saber:

- Mientras Shellglow está bloqueado, ningún atajo funciona excepto la ayuda: solo la pantalla de bloqueo recibe las teclas.
- Los atajos con **Ctrl+Mayús** se usan dentro de las terminales, porque los programas del servidor usan las teclas **Ctrl** normales (**Ctrl+C** detiene un comando allí).
- Mientras una terminal tiene el teclado, las teclas que usan sus programas (como **Ctrl+K**, **Ctrl+R**, **Alt+B**, las flechas y **F2** a **F12**) van a la terminal, salvo que las hayas asignado tú a una acción. Por eso **Ctrl+K** abre la paleta en todas partes menos en una terminal, hasta que la grabes para la paleta.
- El menú del botón derecho de una terminal, la paleta de comandos y los consejos de los botones muestran las teclas de cada acción tal como están ahora.
- Las teclas que se mueven por un diálogo o una lista (**Tab**, las flechas, **Intro**, **Esc**, **Espacio**) son las mismas que en otros programas y no se pueden cambiar.
- En Linux, la tecla de Windows se llama **Super**. Las combinaciones con ella, y otras teclas que reserva el sistema, no pueden ser atajos (consulta [Ajustes › Atajos de teclado](#settings-keyboard-shortcuts)).
- En un Mac, **Comando** (⌘) ocupa el lugar de **Ctrl** en los atajos, y las teclas se muestran con los símbolos del Mac, como **⌘K**. En una terminal, **Control** (⌃) sigue siendo de la terminal, y **⌘C** y **⌘V** copian y pegan, salvo que asignes otras teclas a Copiar o Pegar. Los programas de una terminal nunca reciben teclas ⌘, así que ⌘K también abre la paleta allí.
- En un Mac, con las teclas por defecto, ningún atajo cambia de pestaña: macOS reserva **⌘Tab** y **⇧⌘Tab** para cambiar de aplicación, y **Option** (⌥) con una letra o un dígito escribe un carácter en lugar de ejecutar un atajo, lo que impide usar **⌥1** a **⌥9** (pestañas 1 a 9), **⌥Z** (ajuste de línea) y la opción **⌥F** para aceptar una palabra de AI Assist. macOS también reserva **⌘Espacio** (Spotlight) y **⌘H** (ocultar). Los atajos de **⌘** con una letra necesitan una distribución de teclado latina; en distribuciones cirílicas, griegas y similares, **⌘C** y **⌘V** no copian ni pegan en una terminal (el menú sigue copiando y pegando). Puedes asignar otras teclas a las acciones en [Ajustes › Atajos de teclado](#settings-keyboard-shortcuts) (las teclas con **Control** (⌃) todavía no se pueden usar como atajos).

@index: atajos de teclado; teclas rápidas; teclas; teclado; cambiar atajos; teclas para la terminal

## Ventana y páginas {#shortcuts-window}

Estos funcionan en cualquier parte de la ventana principal.

- **F1**: abre esta ayuda en la página en la que estás.
- **Ctrl+K**: abre o cierra la paleta de comandos (en una terminal, solo cuando la hayas grabado para la paleta).
- **Ctrl+,** (coma): abre Ajustes.
- **Ctrl+Mayús+H**: abre Hosts.
- **Bloquear Shellglow**, **Nuevo host** e **Importar hosts** no tienen teclas hasta que les asignes algunas.
- **Tab** y **Mayús+Tab**: pasan al control siguiente o anterior.
- **Espacio** o **Intro**: pulsa el botón que tiene el teclado, o abre la página de un elemento de la barra lateral.
- **Supr**: en un espacio de trabajo guardado de la barra lateral, lo elimina.

@index: F1; ayuda; Ctrl+K; Ctrl+,; Ctrl+Mayús+H; Tab; atajo de Ajustes

## Pestañas y paneles {#shortcuts-tabs}

- **Ctrl+T**: una pestaña nueva.
- **Ctrl+Mayús+T**: una terminal nueva en este equipo, con tu shell habitual.
- **Ctrl+Tab** y **Ctrl+Mayús+Tab**: la pestaña siguiente o la anterior.
- **Alt+1** a **Alt+9**: ir a la pestaña 1 a la 9.
- **Ctrl+Mayús+W**: cierra el panel en el que estás.
- **Ctrl+Mayús+D**: divide el panel, con el nuevo a la derecha.
- **Ctrl+Mayús+E**: divide el panel, con el nuevo debajo.
- **Alt+Mayús+Izquierda**, **Derecha**, **Arriba** y **Abajo**: pasan al panel en esa dirección.
- **Ctrl+Alt+Mayús** con una tecla de flecha (en Linux, **Ctrl+Mayús** con una tecla de flecha; en un Mac, **⇧⌘** con una tecla de flecha): cambia el tamaño del panel en esa dirección (consulta [Paneles divididos](#terminal-split)).
- **Ctrl+=** (o **Ctrl++**): aumenta el tamaño del texto de la terminal.
- **Ctrl+-**: reduce el tamaño del texto de la terminal (en la página Terminales).
- **Ctrl** y la rueda del ratón sobre una terminal: aumenta o reduce su texto.

Las teclas para dividir, mover y cambiar el tamaño funcionan en la página Terminales. **Ctrl+Mayús+W** también, y además cierra una pestaña nueva. El tamaño del texto que eliges así es el ajuste **Tamaño de fuente de la terminal**.

@index: pestañas; paneles; dividir; Ctrl+T; Ctrl+Tab; Alt+1; zoom; tamaño del texto

## En una terminal {#shortcuts-terminal}

- **Ctrl+Mayús+C**: copia el texto seleccionado.
- **Ctrl+Mayús+V** o **Mayús+Insert**: pega. Un clic con el botón central del ratón también pega.
- **Ctrl+Mayús+F**: busca texto en esta terminal. En el cuadro de búsqueda, **Intro** va a la coincidencia anterior y **Esc** lo cierra.
- **Ctrl+Mayús+I**: activa o desactiva AI Assist para el host de la terminal en la que estás, igual que el botón del robot (consulta [AI Assist](#settings-assist)). Mientras se muestra una sugerencia, **Flecha derecha** la acepta y **Ctrl+Flecha derecha** acepta una palabra; **Esc** cierra una observación y aun así llega a la terminal.
- **Mayús+Re Pág** y **Mayús+Av Pág**: desplazan hacia atrás y hacia delante una pantalla.
- **Ctrl+Espacio**: sugiere comandos que usaste antes. **Arriba** y **Abajo** se mueven por ellos, **Tab** o **Intro** eligen uno, y **Esc** cierra la lista.
- **Intro**, cuando una sesión ha terminado: vuelve a conectar con el host.

Cuando Shellglow pregunta antes de pegar (varias líneas, o algo que parece peligroso), **Ctrl+Intro** pega y **Esc** cancela. En el campo de texto de esa ventana, **Intro** añade una línea; estas teclas son fijas, como las de otros diálogos, y no aparecen en la lista de atajos.

Cualquier otra tecla, incluidas las teclas de función, va al programa de la terminal. **Guardar espacio de trabajo** y **Archivos de este host** no tienen teclas hasta que les asignes algunas.

@index: copiar; pegar; Ctrl+Mayús+C; Ctrl+Mayús+V; buscar en la terminal; historial de desplazamiento; sugerencias de comandos; volver a conectar

## En un documento {#shortcuts-documents}

Estos funcionan en un archivo abierto en una pestaña (consulta [Editar archivos](#files-edit)). Aparecen en el grupo **Documentos** de [Ajustes › Atajos de teclado](#settings-keyboard-shortcuts).

- **Ctrl+S**: guarda el documento en el lugar donde está su archivo.
- **Ctrl+Mayús+S**: lo guarda con otro nombre.
- **Ctrl+F**: busca texto en el documento. **Ctrl+H** busca y reemplaza.
- **Ctrl+G**: va a una línea por su número.
- **Alt+Z**: ajusta las líneas que son más anchas que el panel, o deja de ajustarlas.
- **Ctrl+W**: cierra el documento. Antes pregunta si hay cambios sin guardar.
- **F5**: ejecuta el script de la pestaña, tal como lo tiene ahora el editor. **Mayús+F5** lo detiene. En cualquier otro documento no hacen nada (consulta [Ejecutar un script](#scripts-run)).
- **Volver a leer** y **Comparar con lo guardado** no tienen teclas hasta que les asignes algunas.

Las teclas para moverse por el texto, seleccionar, copiar, pegar y deshacer son las habituales y no se pueden cambiar. Las teclas de pestañas y paneles siguen funcionando mientras escribes en un documento.

En una comparación, **F8** o **Alt+Abajo** va al siguiente cambio, y **Mayús+F8** o **Alt+Arriba** al anterior (consulta [Comparar archivos](#files-compare)).

@index: teclas de documentos; Ctrl+S; guardar; Ctrl+F; buscar; reemplazar; ir a línea; ajuste de línea; Ctrl+W; F5; ejecutar script; Mayús+F5; detener script; F8; siguiente cambio

## En un escritorio remoto {#shortcuts-desktops}

Mientras un escritorio remoto tiene el teclado, todas las demás teclas van al equipo remoto.

- **Ctrl+Alt+Inicio**: devuelve el teclado a Shellglow. Un clic en el escritorio vuelve a cedérselo.
- **Ctrl+Alt+Intro**: pantalla completa, y vuelta atrás.
- **Ctrl+Alt+Fin**: envía Ctrl+Alt+Supr al equipo remoto.

Las demás combinaciones de teclas que tu propio equipo se reserva están en **Enviar teclas especiales** en la barra de herramientas del escritorio (consulta [Escritorios remotos](#hosts-desktops)).

@index: teclas de escritorio remoto; Ctrl+Alt+Inicio; Ctrl+Alt+Intro; Ctrl+Alt+Fin; devolver el teclado

## Paleta de comandos {#shortcuts-palette}

La paleta encuentra hosts, páginas, fragmentos, scripts, herramientas y acciones, y se conecta a una dirección que escribas, como ssh usuario@host.

- **Ctrl+K**: la abre y la cierra. El botón de la paleta en la barra de título muestra sus teclas tal como están ahora.
- Escribe para buscar; las acciones muestran sus teclas junto a ellas; **Arriba** y **Abajo** se mueven por lo encontrado.
- **Intro**: ejecuta el elemento resaltado.
- **Esc**: la cierra.

@index: paleta de comandos; Ctrl+K; conexión rápida; buscar hosts

## Diálogos, listas y pantalla de bloqueo {#shortcuts-dialogs}

En los diálogos y las preguntas:

- **Intro**: confirma (igual que el botón principal).
- **Esc**: cancela y cierra. En el editor de hosts, lo cierra sin guardar.
- **Tab** y **Mayús+Tab**: se mueven entre los controles del diálogo; el teclado se queda en él hasta que se cierra.

En las listas y los controles:

- En una lista para elegir, **Arriba** y **Abajo** eligen la opción anterior o la siguiente.
- En un cuadro numérico, **Arriba** y **Abajo** suben o bajan un paso.
- En un menú, **Arriba** y **Abajo** se mueven, **Intro** elige y **Esc** cierra.

En la pantalla de bloqueo:

- **Intro**: desbloquea con lo que escribiste.
- **Tab**: se mueve solo entre los controles de la propia pantalla de bloqueo.
- **Esc**, mientras se pide un PIN: usa en su lugar la contraseña maestra.
- En otra ventana de Shellglow (una pantalla remota, por ejemplo), **Intro** o **Espacio** abre la ventana principal, donde desbloqueas.

Consulta [La pantalla de bloqueo](#vault-lock).

@index: diálogos; Esc; Intro; pantalla de bloqueo; desbloquear; Tab

## La ventana de ayuda {#shortcuts-help}

- **F1**, en cualquier ventana de Shellglow y en la pantalla de bloqueo: abre la ayuda en la página sobre el lugar donde estás: el diálogo abierto, la herramienta o el servidor que se muestra, la página de ajustes o la página de la ventana. Shellglow reserva F1 para esto, así que un programa en ejecución en una terminal no lo recibe.
- **Tab**: se mueve entre las partes de la ventana de ayuda (las pestañas Contenido, Índice y Buscar, la lista, los botones Atrás y Adelante, la página y las páginas enumeradas en **Ver también**).
- **Alt+Izquierda** y **Alt+Derecha**: atrás y adelante por las páginas que has visto. Sus teclas también se pueden cambiar; los consejos de los botones Atrás y Adelante las muestran.
- **Esc**: cierra la ventana de ayuda desde cualquier lugar, incluso con texto escrito en un campo. Lo que escribiste en Índice y Buscar sigue ahí la próxima vez que la abras.

En las pestañas **Contenido**, **Índice** y **Buscar**, **Intro** o **Espacio** abre la pestaña.

En el árbol de Contenido:

- **Arriba** y **Abajo**: la página anterior o la siguiente; **Inicio** y **Fin**: la primera o la última.
- **Derecha**: abre un capítulo (o entra en él si ya está abierto); **Izquierda**: lo cierra, o sube a su capítulo.
- **Intro** o **Espacio**: abre o cierra un capítulo.

En las pestañas Índice y Buscar, escribe en el campo y luego pulsa **Abajo** para ir a la lista. Allí, **Arriba**, **Abajo**, **Inicio** y **Fin** se mueven, y **Intro** o **Espacio** abre la página.

En la propia página, **Arriba** y **Abajo** desplazan un poco, **Re Pág**, **Av Pág** y **Espacio** una pantalla, y **Inicio** y **Fin** van a la parte superior o inferior.

@index: ventana de ayuda; F1; contenido; índice; buscar en la ayuda; Alt+Izquierda; atrás; cerrar la ayuda; Esc
