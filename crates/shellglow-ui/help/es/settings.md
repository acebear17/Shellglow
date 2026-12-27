# Ajustes {#settings}

Los ajustes sirven para decidir cómo se ve y cómo se comporta Shellglow. Ábrelos con **Ajustes** en la parte inferior de la barra de la izquierda, o pulsa **Ctrl+,** (Ctrl y coma).

La página tiene dos columnas. A la izquierda está la lista de páginas de ajustes, agrupadas; a la derecha están los ajustes de la página que has elegido, una fila por ajuste, bajo una línea que indica para qué sirve la página. Una fila muestra el nombre del ajuste, una explicación breve y su control: un interruptor, una lista para elegir, un cuadro numérico con pequeñas flechas o un campo de texto.

Los grupos y sus páginas, en orden:

- **General**: **Interfaz**, **Terminal**, **Atajos de teclado**, **Resaltado** y **Documentos**.
- **Conexiones**: **Hosts**, **SSH**, **Escritorios remotos**, **Transferencia de archivos** y **Redirección de puertos**.
- **Herramientas**: **Herramientas de red**, **Servidores locales** y **Scripts**.
- **Datos**: **Historial** y **Registros de sesión**.
- **Seguridad**: **Bóveda**, **Gestores de contraseñas**, **Acceso de IA** y **AI Assist**.
- **Aplicación**: **Actualizaciones** y **Acerca de**.

Los nombres de los grupos son solo encabezados: **Tab** pasa de una página a otra y se salta los encabezados. Cada página tiene su propio apartado en esta ayuda. Los fragmentos y las claves SSH no tienen página de ajustes propia: los fragmentos siguen los ajustes de **Terminal**, y las claves se guardan en la bóveda (consulta [Claves](#keys)).

Algunas filas solo aparecen cuando tienen sentido: **Al cerrar la ventana** solo está si hay una bandeja del sistema, y **Cuando se llene el espacio** solo se muestra mientras **Espacio para todos los registros (MB)** no es 0.

#### Cómo se aplican los cambios

No hay botón de guardar. Un cambio se guarda en cuanto lo haces.

- Los interruptores y las listas surten efecto al momento.
- En un cuadro numérico, pulsa las flechas (o las teclas **Arriba** y **Abajo**) para subir o bajar un paso, o escribe un número y pulsa **Intro**. Los números grandes avanzan en pasos mayores. Un número fuera del rango permitido no se acepta.
- Un campo de texto se guarda al pulsar **Intro** o al pasar a otro control. Cuando un campo contiene una lista, separa los elementos con comas.
- Los cambios de terminal y de color llegan de inmediato a las terminales que ya están abiertas. Los ajustes de SSH se usan a partir de la siguiente conexión.

Si un valor no se puede usar, un mensaje corto indica el motivo y el valor anterior se mantiene.

#### Ajustes que gestiona tu organización

Tu organización puede fijar ajustes para todos con directivas. Una fila que haya fijado muestra **Gestionado por tu organización** con un candado en lugar de su explicación, y su control aparece atenuado y no se puede cambiar. Un color de acento fijado es el único que se muestra. **Acerca de**, y después **Políticas**, enumera cada valor que una directiva ha establecido y de dónde viene. Consulta [Políticas](#policies).

Los ajustes de **Acceso de IA** funcionan de otra forma: una directiva solo puede hacerlos más estrictos, así que puedes seguir cambiándolos dentro de los límites que deje.

#### Ajustes y hosts

Muchos ajustes de SSH y de terminal son el punto de partida para cada host. Un host puede elegir otra cosa en su propio editor (consulta [Añadir y editar un host](#hosts-add)), por ejemplo para permitir algoritmos antiguos en un dispositivo viejo. Cuando tu organización gestiona un ajuste, su valor se aplica a todos los hosts.

@index: ajustes; preferencias; opciones; Ctrl+,; gestionado por tu organización; ajuste bloqueado por directiva; guardar ajustes

## Interfaz {#settings-interface}

Cómo se ve la ventana.

- **Idioma de visualización**: el idioma de la ventana. **Automático** (el predeterminado) sigue el del sistema; también puedes elegir **Inglés (Reino Unido)**, **Portugués europeo**, **Alemán**, **Francés** o **Español**. El cambio se muestra al momento.
- **Tema de color**: los colores de la ventana. **Automático** (el predeterminado) sigue el modo claro u oscuro del sistema; también puedes elegir **Oscuro**, **Claro** o **Alto contraste**.
- **Color de acento**: el color de los botones, las selecciones y otros resaltados. Elige uno de los colores, o escribe uno en formato **#RRGGBB**. **El del tema**, la primera opción, es el predeterminado; también lo es un campo vacío. Un color que sería difícil de leer se aclara u oscurece. No se puede cambiar cuando tu organización ha elegido uno.
- **Reducir animaciones**: desactiva las animaciones de la interfaz. Desactivado por defecto. Si tu sistema pide menos movimiento, Shellglow lo hace igualmente, y el ajuste lo indica: en Windows cuando **Efectos de animación** está desactivado, y en Linux cuando tu escritorio pide movimiento reducido o tiene las animaciones desactivadas (GNOME, KDE Plasma y otros que lo comunican a los programas). Un cambio en tu sistema se detecta cuando vuelves a Shellglow.
- **Reducir la transparencia**: sustituye las superficies translúcidas por otras sólidas. Desactivado por defecto. En Windows también se activa mientras **Efectos de transparencia** esté desactivado. Los escritorios de Linux no tienen un ajuste de este tipo que Shellglow pueda seguir.
- **Al cerrar la ventana** (con una bandeja del sistema): qué hace el botón de cerrar. La primera vez que la cierres, Shellglow te pregunta y recuerda tu respuesta. **Preguntar** pregunta cada vez; **Seguir ejecutándose en la bandeja** mantiene Shellglow en la bandeja del sistema, para que las conexiones, las redirecciones y los servidores sigan activos; **Salir** cierra Shellglow. En macOS la bandeja es la barra de menús, y la opción allí es **Seguir ejecutándose en la barra de menús**.
- **Tamaño del texto**: el tamaño del texto de la interfaz. **Pequeño** (100 %), **Mediano** (110 %, el predeterminado), **Grande** (125 %) o **Muy grande** (150 %). Si tu organización fija otro tamaño, se muestra como porcentaje.

El tamaño del texto de las terminales se ajusta en la página [Terminal](#settings-terminal).

@index: idioma; tema; color de acento; modo oscuro; alto contraste; animaciones; bandeja del sistema; tamaño del texto

## Terminal {#settings-terminal}

Cómo se ven las terminales y cómo se comportan copiar y pegar. Consulta también [Terminales](#terminal).

- **Fuente de la terminal**: la fuente de las terminales. **JetBrains Mono** (la predeterminada), **Cascadia Mono**, **Fira Code**, **Hack** y **Source Code Pro** vienen siempre con Shellglow; la lista también ofrece las fuentes de ancho fijo conocidas que estén instaladas en este ordenador.
- **Tamaño de fuente de la terminal**: en puntos, de 6 a 72. El predeterminado es 13. **Texto más grande** y **Texto más pequeño** (**Ctrl+=** y **Ctrl+-** si no los has cambiado) también lo modifican.
- **Líneas del historial de desplazamiento**: cuántas líneas guarda cada terminal después de salir por la parte superior. El predeterminado es 100000.
- **Memoria del historial de desplazamiento**: cuánta memoria puede ocupar en total el historial de desplazamiento de todas las terminales, en MB, de 128 a 65536. El predeterminado es 1024. Cerca de ese límite, Shellglow guarda las líneas antiguas en forma compacta; aun así puedes desplazarte, buscar y copiarlas. Solo cuando eso no basta se descartan las líneas más antiguas, y la terminal lo indica cuando llegas a su línea más antigua.
- **Forma del cursor**: **Bloque** (el predeterminado), **Barra** o **Subrayado**.
- **Cursor parpadeante**: hace que el cursor parpadee. Desactivado por defecto.
- **Esquema de color de la terminal**: **Automático** (el predeterminado) coincide con el tema de la interfaz; la lista también incluye esquemas integrados como Yard Night, Yard Day, Nord, Dracula y Solarized.
- **Copiar al seleccionar**: copia el texto en cuanto lo seleccionas. Desactivado por defecto.
- **Pegar con clic derecho**: un clic derecho pega en lugar de abrir el menú. Desactivado por defecto.
- **Avisar antes de pegar varias líneas**: pregunta antes de pegar texto de más de una línea. Activado por defecto.
- **Avisar de pegados peligrosos**: pregunta antes de pegar texto que parece un comando destructivo o que oculta caracteres de control. Activado por defecto.
- **Pausa entre líneas pegadas (ms)**: una pausa después de cada línea pegada, para dispositivos serie lentos. El predeterminado es 0.
- **Pegado entre corchetes**: marca el texto pegado para que los programas que lo entienden no lo ejecuten como si lo hubieras escrito. Activado por defecto.
- **Delimitadores de palabra**: los caracteres que terminan una palabra cuando haces doble clic para seleccionar. Por defecto: espacio, tabulador, corchetes, comillas, coma, punto y coma y la barra vertical.
- **Mostrar el texto en negrita con colores brillantes**: desactivado por defecto.
- **Acceso al portapapeles por parte de programas remotos**: si los programas de una terminal pueden poner texto en tu portapapeles. **Desactivado** o **Solo copiar** (el predeterminado). Nunca pueden leerlo: **Copiar y pegar** funciona igual que **Solo copiar**. Los escritorios remotos tienen su propio ajuste de portapapeles.
- **Enlaces en los que se puede hacer clic**: hace clicables los enlaces de la salida. Activado por defecto.
- **Marcar las pestañas con salida nueva**: pone una marca en las pestañas en segundo plano que tienen salida nueva. Activado por defecto.
- **Confirmar antes de cerrar una sesión en ejecución**: pregunta antes de cerrar una pestaña o un panel cuya terminal sigue conectada. Activado por defecto.

@index: fuente; tamaño de fuente; historial de desplazamiento; cursor; esquema de color; copiar y pegar; pegado peligroso; portapapeles

## Atajos de teclado {#settings-keyboard-shortcuts}

Todas las acciones que puede iniciar una tecla, agrupadas por área (**Aplicación**, **Hosts**, **Pestañas**, **Paneles**, **Terminal**, **Archivos**, **AI Assist**, **Escritorios remotos**, **Documentos** y **Ventana de ayuda**), con sus teclas actuales. La lista de teclas está en [Atajos de teclado](#shortcuts).

- **Buscar una acción o teclas**: escribe parte del nombre de una acción, de lo que hace o de sus teclas, como **Ctrl+Shift**.
- **Cambiar**: una pequeña ventana pide las nuevas teclas. Púlsalas: se muestran a medida que las pulsas, y la línea de debajo indica lo que significan. **Guardar** las aplica. Si otra acción ya las tiene, se indica su nombre y el botón dice **Reemplazar**, lo que deja a esa otra acción sin teclas; **Cancelar** mantiene todo como estaba. **Esc** también cancela, y **Reintentar** vuelve a escuchar otras teclas. Nada cambia hasta que guardas, y después el foco vuelve a la fila de la acción.
- **Quitar**: la acción se queda sin teclas; aun así puedes ejecutarla desde la [paleta de comandos](#start-palette) o desde su botón.
- **Restablecer**: devuelve a la acción sus teclas predeterminadas. Si otra acción las tiene ahora, Shellglow pregunta antes de dejar a esa otra sin teclas.
- **Restablecer todo**: tras confirmar, cada acción recupera sus teclas predeterminadas.

Una fila que has cambiado dice **Modificado** y muestra cuáles son sus teclas por defecto. Solo se guardan tus cambios, en tus propios ajustes, así que los nuevos valores predeterminados de una versión posterior llegan igualmente a las acciones que no tocaste. Los cambios que Shellglow no puede usar (una acción que ya no existe, teclas que no puede leer) se omiten y se anotan en el registro.

Algunas teclas no se pueden usar. Una tecla que escribe, como una letra o **Espacio**, necesita **Ctrl** o **Alt** junto a ella. Las teclas que primero toman el sistema o el escritorio se rechazan, con el motivo: cualquiera con la tecla **Windows** o **Super**, **Ctrl+Alt+Supr**, **Impr Pant**, **Alt+Tab**, **Alt+F4**, **Alt+Espacio** y **Alt+Esc**; en Windows también **Ctrl+Esc**; en Linux también **Ctrl+Alt+F1** a **F12**, **Ctrl+Alt+Retroceso**, **Ctrl+Alt+L**, **Ctrl+Alt+T**, **Ctrl+Alt** con una flecha, **Alt+F1**, **Alt+F2**, **Alt+F7**, **Alt+F8** y **Alt+F10**. Una lista guardada que da a una acción una tecla que escribe por sí sola omite esa línea y lo anota en el registro. En un Mac se aplica la lista de Linux, con ⌘ en lugar de Ctrl, y las teclas con Control (⌃) todavía no se pueden usar.

En los teclados donde **AltGr** funciona como **Ctrl+Alt**, una tecla **Ctrl+Alt** que AltGr convierte en otro carácter (como **@**, **€** o **{**) se interpreta como ese carácter, así que un atajo no puede usarla por su letra.

Los programas de una terminal usan muchas teclas por sí mismos (el **Ctrl+A**, **Ctrl+R** o **Alt+B** de una shell, las **F2** a **F12** de un editor, las flechas). Cuando asignas una de ellas a una acción, la ventana te avisa de que la terminal ya no la recibirá. Teclas como estas siguen siendo de la terminal mientras tiene el teclado, a no ser que se las asignes tú a una acción: **Ctrl+K** abre la paleta de comandos desde cualquier otro sitio, pero en una terminal llega a la shell hasta que la registres para la paleta.

Las teclas de **AI Assist** (aceptar una sugerencia o una palabra, cerrar una observación) solo actúan mientras se muestra una sugerencia u observación. Cuando tu organización fija teclas, sus filas dicen **Gestionado por tu organización** y no se pueden cambiar; cuando gestiona toda la lista, la página lo indica.

@index: atajos de teclado; cambiar atajo; reasignar teclas; restablecer atajos; quitar atajo; teclas reservadas; conflicto de teclas

## Resaltado {#settings-highlighting}

Las palabras que colorean las terminales. Solo cambia lo que ves: lo que copias, buscas o grabas sigue exactamente como lo escribió el programa, y los programas de pantalla completa conservan sus propios colores. Consulta también [Terminales](#terminal).

- **Resaltar palabras clave**: activa o desactiva el resaltado. Activado por defecto. Desactivado, un host o una sesión que tenga un perfil propio sigue usándolo: elige **Ninguno** allí para no colorear nada.
- **Perfil para terminales**: el conjunto de reglas que usan las terminales. **Estándar** por defecto.

Un perfil es una lista de reglas. Shellglow incluye perfiles para shells, registros, SQL y muchos sistemas y herramientas, como Cisco IOS, MikroTik RouterOS, Proxmox, Docker, Kubernetes y Terraform.

#### Qué perfil usa una terminal

1. El que se eligió para esa sesión: haz clic derecho en la terminal (Ctrl+clic derecho mientras **Pegar con clic derecho** esté activado) y elige **Resaltando…**. Dura hasta que se cierra la sesión.
2. El que se eligió para su host, en el editor del host, en **Terminal**.
3. El de **Perfil para terminales**, mientras **Resaltar palabras clave** esté activado.

Si tu organización fija el perfil, todas las terminales usan ese.

#### Crear tu propio perfil

- **Perfil para consultar o cambiar** muestra las reglas de un perfil. Los cambios se guardan según los haces, y las terminales abiertas los siguen.
- **Nuevo** crea un perfil vacío; **Duplicar** parte del que se muestra.
- También puedes cambiar los perfiles que vienen con Shellglow. **Restaurar valores predeterminados** devuelve sus reglas originales.
- **Eliminar** borra un perfil propio. Las terminales que lo usaban pasan a la siguiente opción de la lista anterior.

#### Reglas

Cuando dos reglas coinciden con el mismo texto, colorea la de arriba: usa las flechas para mover una regla. El interruptor desactiva una regla sin perderla. Haz clic en el lápiz para cambiarla:

- **Buscar**: lo que hay que encontrar. Una **Expresión regular** lo describe; **Texto exacto** encuentra los caracteres tal como los escribes. Si el patrón no se puede usar, el motivo aparece debajo y las demás reglas siguen funcionando.
- **Grupo a colorear**: colorea solo esa parte de una expresión regular. En **user=(\w+)**, el grupo 1 es solo el nombre. Vacío colorea todo.
- **Solo palabras completas** y **Distinguir mayúsculas** restringen lo que se encuentra.
- **Color del texto** y **Fondo**: uno de los dieciséis colores del esquema de color de la terminal, un número hasta 255, o un color exacto como #ff8800.
- **Mantener los colores que dan los programas**: el texto que un programa ha coloreado por sí mismo se deja como está.

**Vista previa** muestra las reglas en funcionamiento, dibujadas como las dibuja una terminal. Pega en el cuadro de arriba salida propia para probarlas.

#### Compartir perfiles

**Exportar** guarda el perfil que se muestra en un archivo. **Importar** lee uno y muestra lo que contiene antes de que cambie nada: si ya tienes un perfil con ese nombre, elige **Reemplazarlo**, **Conservar ambos** u **Omitir**. Estos archivos solo contienen reglas, nunca nada que se ejecute.

@index: resaltado; resaltado de palabras clave; perfiles; reglas; expresión regular; colores en la salida; importar perfiles; exportar perfiles

## Documentos {#settings-documents}

Los archivos que se abren en una pestaña: dónde se abren, el ajuste de línea, los números de línea y la sangría. Consulta [Editar archivos](#files-edit).

- **Abrir archivos en Shellglow**: un archivo que haces doble clic en la página **Archivos** se abre en una pestaña de Shellglow. Activado por defecto. Desactivado, se abre en el programa que tu sistema tiene asignado para él. **Editar** y **Abrir en otro programa** siguen en el menú del archivo en ambos casos.
- **Ajustar las líneas largas**: ajusta las líneas que son más anchas que el panel cuando se abre un documento. Desactivado por defecto. Cada documento se puede cambiar desde su barra de herramientas, o con **Alt+Z**.
- **Mostrar números de línea**: numera las líneas de un documento. Activado por defecto. Los documentos abiertos lo siguen al momento.
- **Ancho del tabulador**: cuántas columnas ocupa un tabulador en un documento, de 1 a 16. 4 por defecto.
- **Sangrar con espacios**: la tecla **Tab** añade espacios en un documento nuevo. Activado por defecto. Desactivado, añade un tabulador. Un archivo que ya tiene su propia sangría la conserva.

Salvo los números de línea, un cambio lo usan los documentos que abres a partir de ese momento.

Las teclas que usan los documentos están en [Atajos de teclado](#settings-keyboard-shortcuts), en **Documentos**.

@index: documentos; editor de texto; ajuste de línea; números de línea; ancho del tabulador; sangría; espacios o tabuladores; abrir archivos en Shellglow

## Hosts {#settings-hosts}

- **Mostrar qué hosts están desconectados**: de vez en cuando, Shellglow abre una conexión al puerto de cada host guardado para comprobar si responde, sin iniciar sesión, y atenúa los hosts que no responden de forma reiterada. Activado por defecto. Consulta [Hosts desconectados](#hosts-offline).
- **Importar hosts**: elige **Importar** para traer hosts desde otro programa o un archivo. Consulta [Importar y exportar](#hosts-import).
- **Exportar hosts**: elige **Exportar** para guardar tus hosts y grupos en un archivo, sin las contraseñas con las que se inicia sesión.

@index: hosts desconectados; accesibilidad; comprobaciones de hosts; importar hosts; exportar hosts

## SSH {#settings-ssh}

Cómo se establecen las conexiones SSH. La mayoría son el punto de partida para cada host, y un host puede elegir otra cosa en su editor. Se usan a partir de la siguiente conexión.

- **Intervalo de keep-alive (segundos)**: cada cuánto se envía un mensaje pequeño para comprobar que el servidor sigue ahí. El predeterminado es 60; 0 lo desactiva.
- **Reconectar automáticamente**: vuelve a conectar cuando se corta una conexión. Activado por defecto.
- **Espera máxima entre reconexiones (segundos)**: las esperas aumentan tras cada intento fallido, hasta este valor. El predeterminado es 60.
- **Intercambio de claves poscuántico**: prefiere un intercambio de claves que resista a los futuros ordenadores cuánticos. Activado por defecto.
- **Permitir algoritmos heredados**: ofrece algoritmos antiguos y más débiles. Desactivado por defecto. Para un solo dispositivo antiguo, activa **Permitir algoritmos antiguos** en el editor de ese host.
- **Claves de host desconocidas**: qué hacer con un servidor que nunca se ha visto. **Preguntar cada vez** (el predeterminado), **Confiar en servidores nuevos** o **Solo servidores conocidos**. Una clave que ha cambiado nunca se acepta sin preguntar (consulta [La clave del servidor ha cambiado](#trouble-host-key)).
- **Agente SSH**: **Agente del sistema** (el predeterminado) usa el agente SSH de tu sistema para las claves; **Desactivado** no lo usa.
- **Reenviar el agente SSH**: permite que el host remoto use las claves de tu agente local. Desactivado por defecto.
- **Redirección de X11**: muestra los programas gráficos remotos en un servidor X instalado en este ordenador. Desactivado por defecto.
- **Reenvío X11 no confiable**: hace que el servidor X limite los programas redirigidos, para que no puedan leer otras ventanas, pulsaciones de teclado ni el portapapeles de tus otros programas (de confianza) de este ordenador, aunque los programas redirigidos no confiables sí pueden verse entre ellos; algunos programas entonces no funcionan. Necesita el programa xauth y un servidor X con la extensión SECURITY (en Windows, xauth se busca en las carpetas de instalación predeterminadas de VcXsrv y Xming, dentro de Archivos de programa, y en el PATH; para otra instalación, añade a PATH la carpeta que contiene xauth). Cuando no se puede configurar en este ordenador, no se redirige nada y un mensaje indica el motivo. También se informa cuando un servidor rechaza la redirección de X11. No hace nada a menos que **Redirección de X11** también esté activada (para un host, **Reenviar X11**). Desactivado por defecto; un host puede activarlo para sí mismo con **Reenvío X11 no confiable** en su editor.
- **Compresión**: comprime el tráfico, lo que ayuda en enlaces lentos. Desactivado por defecto.
- **Monitorización remota**: muestra el uso de procesador, memoria, disco y red del host conectado. Activado por defecto.
- **Intervalo de monitorización (segundos)**: si lo dejas como está, las cifras se actualizan algo más de una vez por segundo; cuando pones un número, se actualizan cada ese número de segundos.

@index: SSH; keep-alive; reconexión; poscuántico; algoritmos heredados; claves de host; agente SSH; X11; compresión

## Escritorios remotos {#settings-remote-desktops}

Cómo se abren y se muestran los hosts RDP y VNC. La mayoría son el punto de partida para cada host, y un host puede elegir otra cosa en su editor. Se usan a partir de la siguiente conexión. Consulta también [Escritorios remotos](#hosts-desktops).

- **Abrir RDP y VNC en**: **En una pestaña de Shellglow** (el predeterminado) usa el cliente propio de Shellglow; **El programa del sistema** inicia Conexión a Escritorio remoto, FreeRDP o un visor VNC instalado en este ordenador.
- **Exigir cifrado**: rechaza un escritorio remoto que no está cifrado ni se accede a él a través de SSH. RDP siempre está cifrado, así que esto afecta a VNC. Desactivado por defecto: una pantalla VNC sin cifrar solo se muestra después de confirmar una advertencia, pero para entonces Shellglow ya ha iniciado sesión, así que si el servidor pide una contraseña, alguien de la red podría deducirla.
- **Exigir inicio de sesión antes de la sesión (NLA)**: rechaza los servidores RDP que solo piden inicio de sesión en su propia pantalla, después de que la sesión ya ha empezado. Desactivado por defecto.
- **Solo certificados que este equipo considera de confianza**: rechaza un servidor RDP cuyo certificado el sistema no considera de confianza, en lugar de preguntarte si lo aceptas. Desactivado por defecto. Un certificado que ha cambiado nunca se acepta sin preguntar.
- **Portapapeles con escritorios remotos**: en qué sentido puede pasar el texto copiado. **Desactivado** (el predeterminado), **Hacia el equipo remoto**, **Desde el equipo remoto** o **En ambos sentidos**. Solo se comparte texto, nunca archivos ni imágenes.
- **Mostrar la pantalla remota**: qué ocurre cuando la pantalla remota no tiene el tamaño de su panel. **Ajustar al panel** (el predeterminado), **Tamaño real** o **Estirar para llenar**.
- **Tamaño de pantalla remota**: `window` (el predeterminado) hace que la pantalla remota tenga el tamaño de su panel y lo siga; o un tamaño fijo como `1920x1080`.
- **Reconectar escritorios remotos automáticamente**: vuelve a conectar cuando se corta la conexión, esperando más tiempo tras cada intento. Activado por defecto.
- **Tiempo de espera de conexión a escritorios remotos**: cuántos segundos puede durar cada paso de la conexión. El predeterminado es 20.
- **Preguntar antes de cerrar un escritorio conectado**: pregunta antes de cerrar una pestaña o un panel con un escritorio remoto conectado. Activado por defecto.
- **Mantener la tecla Windows en este equipo**: la tecla Windows (o Super) actúa en este ordenador en lugar de enviarse al escritorio remoto. Desactivado por defecto. En un Mac, ⌘ se envía como la tecla Windows y Control como Ctrl.
- **Colores de RDP**: **32 bits** (el predeterminado), **24 bits** o **16 bits**. Menos colores necesitan menos de la red.
- **Calidad de RDP**: **Mejor**, **Equilibrada** (la predeterminada) o **Bajo ancho de banda**, que pide al servidor que omita el fondo de escritorio, las animaciones y el suavizado de fuentes.
- **Colores de VNC**: **Millones de colores** (el predeterminado), **Miles de colores** o **256 colores**.
- **Codificación de VNC**: la codificación de imagen que se pide primero. **Automática** (la predeterminada) prefiere la mejor compresión; **Raw** es la que menos trabajo supone en una red local rápida.

@index: escritorios remotos; RDP; VNC; NLA; certificado; portapapeles; tamaño de pantalla remota; escalado; tecla Windows

## Transferencia de archivos {#settings-file-transfer}

Cómo se comportan el explorador de archivos y las transferencias. Consulta también [Archivos](#files).

- **Transferencias en paralelo**: cuántos archivos se envían a la vez, de 1 a 32. El predeterminado es 4.
- **Conservar las fechas de los archivos**: mantiene las fechas de modificación de los archivos transferidos. Activado por defecto.
- **Confirmar antes de sobrescribir**: pregunta antes de reemplazar un archivo que ya existe. Activado por defecto.
- **Mostrar archivos ocultos**: muestra los archivos ocultos en el explorador de archivos. Desactivado por defecto.
- **Seguir la carpeta de la terminal**: mueve el explorador de archivos a la carpeta en la que está la terminal. Activado por defecto.
- **Mantener las transferencias tras reiniciar**: conserva las transferencias sin terminar para que puedan continuar la próxima vez que se inicie Shellglow. Activado por defecto. Las contraseñas nunca se guardan.
- **Días que se conserva el historial de transferencias**: cuánto tiempo permanecen las transferencias terminadas en el [historial de transferencias](#files-transfers), de 0 a 3650. El predeterminado es 30; 0 no conserva ninguna.
- **Transferencias en paralelo por servidor**: cuántos archivos se envían a la vez con un mismo servidor. 0, el predeterminado, significa que solo **Transferencias en paralelo** las limita.
- **Límite de velocidad para todas las transferencias**, **para subidas**, **para descargas** y **por servidor**, en KiB por segundo: lo máximo que pueden usar esas transferencias en conjunto. 0, el predeterminado, significa sin límite.
- **Comprobar los archivos copiados**: cómo se comprueba cada archivo copiado. **Solo cuando se pida** no comprueba nada por sí mismo. **Cuando el servidor lo permita** vuelve a leer cada copia y la compara cuando el destino lo permite. **Siempre** lo hace con todos los archivos, y un archivo que no se puede comprobar se cuenta como fallido.
- **Reintentos automáticos**: cuántas veces se vuelve a intentar por sí sola una transferencia que falló por la conexión, esperando más en cada intento, de 0 a 20. El predeterminado es 3.

Los cambios se aplican al momento a lo que está en espera o en curso: los límites a partir del siguiente fragmento, la comprobación a partir del siguiente archivo y los reintentos a partir del siguiente fallo. Una transferencia que ya está copiando un archivo termina ese archivo tal como empezó. Un valor que fija tu organización se muestra bloqueado.

@index: transferencia de archivos; transferencias en paralelo; sobrescribir; archivos ocultos; SFTP; mantener transferencias; historial de transferencias; límite de velocidad; ancho de banda; verificación; reintentos

## Redirección de puertos {#settings-port-forwarding}

Consulta también [Redirección de puertos](#forwards).

- **Permitir redirecciones accesibles desde la red**: permite que un puerto redirigido escuche en una dirección a la que pueden llegar otros equipos. Desactivado por defecto, así que las redirecciones solo escuchan en la dirección de este ordenador.
- **Iniciar automáticamente las redirecciones guardadas**: inicia las redirecciones guardadas que están marcadas para arrancar con Shellglow. Activado por defecto.

@index: redirección de puertos; túneles; dirección de escucha; iniciar redirecciones automáticamente

## Herramientas de red {#settings-network-tools}

Cuáles de las herramientas de red se pueden usar. Consulta también [Herramientas de red](#tools).

- **Permitir el escáner de puertos**: permite explorar un host para encontrar puertos abiertos. Activado por defecto.
- **Permitir el escáner de red**: permite explorar una red para encontrar hosts. Activado por defecto.
- **Permitir Wake-on-LAN**: permite enviar paquetes Wake-on-LAN. Activado por defecto.

@index: herramientas de red; escáner de puertos; escáner de red; Wake-on-LAN

## Servidores locales {#settings-local-servers}

Pequeños servidores que convierten este ordenador en un servidor. No se ejecuta nada hasta que lo inicias en la página **Servidores locales**. Consulta también [Servidores locales](#servers).

- **Activar los servidores locales**: permite los servidores locales en general. Desactivado por defecto.
- **Permitir que otros equipos se conecten**: cuando está desactivado (el predeterminado), solo los programas de este ordenador pueden acceder a tus servidores. Desactivarlo detiene los servidores que estaban escuchando a otros equipos.

Después, un interruptor por cada servidor, todos desactivados por defecto. Un servidor solo se puede iniciar cuando están activados **Activar los servidores locales** y su propio interruptor; activarlo desde la página **Servidores locales** activa ambos.

- **Activar el servidor HTTP**: comparte una carpeta como página web.
- **Activar el servidor TFTP**: envía archivos a dispositivos de red.
- **Activar el servidor FTP**: comparte una carpeta por FTP.
- **Activar el servidor SSH**: comparte una carpeta por SFTP.
- **Activar el servidor Telnet**: abre una terminal en este ordenador, sin cifrar.
- **Activar el programador**: ejecuta comandos a horas determinadas.
- **Activar el servidor DHCP**: asigna direcciones a los dispositivos de tu red.
- **Activar el servidor DNS**: responde a nombres a partir de una lista.
- **Activar el servidor de prueba de velocidad**: otra instancia de Shellglow puede medir la red con él.
- **Activar el servidor NTP**: indica a los dispositivos la hora de este ordenador.
- **Activar el servidor syslog**: los dispositivos le envían sus líneas de registro, que se guardan en un archivo.

@index: servidores locales; servidor HTTP; servidor FTP; TFTP; DHCP; DNS; NTP; syslog

## Scripts {#settings-scripting}

Cómo se ejecutan los scripts de Lua y qué se conserva de sus ejecuciones. Los cuatro límites empiezan en el máximo que permite Shellglow: puedes bajarlos, pero no subirlos. Consulta también [Scripts](#scripts).

- **Permitir aprobaciones permanentes**: permite aprobar de forma permanente una versión exacta de un script, con **Permitir siempre esta versión**. Cuando está desactivado, cada ejecución que necesita un permiso pregunta. Activado por defecto.
- **Ejecutar los scripts en un proceso aparte**: cuando Shellglow tiene su proceso de scripts (instalado junto a él), cada script ya se ejecuta en un proceso propio, aislado por el sistema, que Shellglow puede terminar en cualquier momento; donde el sistema no puede aislarlo, los scripts no se ejecutan. Activado, los scripts no se ejecutan donde no existe ese proceso; desactivado, tus scripts y los que vienen con Shellglow se ejecutan dentro de Shellglow. Los scripts que importas solo se ejecutan en ese proceso. Desactivado por defecto.
- **Ejecución de script más larga**: cuánto tiempo puede ejecutarse un script, en segundos, antes de detenerlo. 600 por defecto, es decir, diez minutos.
- **Memoria máxima para un script**: cuánta memoria puede usar un script, en megabytes. 64 por defecto.
- **Máximo de hosts para un script**: a cuántos hosts puede acceder una ejecución. 100 por defecto.
- **Salida máxima de un script**: cuánto puede escribir un script en su salida, en kilobytes, antes de detenerlo. 1024 por defecto.
- **Conservar el historial de scripts**: cuántos días se guarda en este ordenador la lista de ejecuciones terminadas. Registra cuándo se ejecutó cada script y cómo terminó, pero nunca su salida. 30 por defecto; 0 no conserva ninguna.

@index: ajustes de scripts; aprobaciones permanentes; proceso aparte; límites de scripts; ejecución más larga; memoria de scripts; historial de scripts

## Historial {#settings-history}

- **Guardar el historial de conexiones y comandos**: guarda un historial local de tus conexiones y de los comandos que escribes, que Shellglow usa para volver a sugerirlos. Activado por defecto. El historial nunca sale de este ordenador.
- **Borrar el historial**: elige **Borrar** para olvidar las sesiones que abriste y los comandos que escribiste.

@index: historial; historial de comandos; historial de conexiones

## Registros de sesión {#settings-logs}

Lo que Shellglow anota de tus sesiones y durante cuánto tiempo lo conserva. Consulta también [Registros](#logs).

- **Registrar la salida de la terminal**: guarda la salida de cada terminal en un archivo. Desactivado por defecto; aun así puedes grabar una terminal cada vez.
- **Carpeta de registros de terminal**: dónde se guardan esos archivos. Vacío (el predeterminado) usa la carpeta de registros dentro de la carpeta de datos de Shellglow.
- **Marcas de tiempo en los registros de terminal**: añade la hora a cada línea registrada. Activado por defecto.
- **Guardar registros de sesión**: guarda una lista local de las sesiones que abriste. Activado por defecto.
- **Eliminar registros tras (días)**: los registros más antiguos que esto se eliminan. El predeterminado es 90; 0 los conserva para siempre.
- **Conservar los registros al menos (días)**: los registros más recientes que esto no se pueden eliminar en absoluto. El predeterminado es 0, que permite borrarlos en cualquier momento. No puede ser mayor que **Eliminar registros tras (días)**.
- **Espacio para todos los registros (MB)**: cuánto pueden ocupar en total todos los registros. El predeterminado es 2048; 0 significa sin límite.
- **Cuando se llene el espacio**: **Eliminar los registros más antiguos** (el predeterminado) o **Dejar de registrar**. Los registros más recientes que los días a conservar, y los marcados como favoritos, nunca se eliminan para liberar espacio.

@index: registrar la salida de la terminal; carpeta de registros; marcas de tiempo; guardar registros; eliminar registros; espacio de registros

## Bóveda {#settings-vault}

La bóveda guarda tus contraseñas y claves en este ordenador, cifradas. Consulta también [La bóveda](#vault).

La página empieza con las filas propias de la bóveda, que dependen de su estado:

- **Contraseña maestra**, con **Cambiar**: la contraseña que abre la bóveda.
- **Código de recuperación**, con **Nuevo código**: crea un código de recuperación nuevo; el anterior deja de funcionar. Solo se muestra cuando tu organización permite códigos de recuperación.
- **PIN**, con **Activar**, o **Cambiar** y **Desactivar el PIN**: un PIN corto, de al menos 4 caracteres, que desbloquea Shellglow en lugar de la contraseña maestra. El propio PIN nunca se guarda. Consulta [PIN](#vault-pin).
- **Todavía no hay bóveda**, con **Configurar**: se muestra cuando no hay bóveda; tú eliges una contraseña maestra.
- Cuando la bóveda no se puede usar aquí (pertenece a otra cuenta, su archivo no se puede leer o no está vinculada a tu cuenta), una fila lo indica, con **Elegir** para crear una nueva o para recuperarla con su código de recuperación. Consulta [Recuperación](#vault-recovery).

Mientras Shellglow está bloqueado, estas filas no se muestran. Después vienen los ajustes:

- **Bloquear la bóveda tras (minutos)**: se bloquea tras este tiempo sin uso. El predeterminado es 15. 0, o escribir **Nunca**, significa que nunca se bloquea sola.
- **Volver a pedir la contraseña maestra tras (horas)**: tras este tiempo desde que se escribió la contraseña maestra, solo la contraseña maestra desbloquea. El predeterminado es 12. **No caducar nunca** mantiene el PIN funcionando y atenúa las horas.
- **Pedir la contraseña maestra la primera vez que se abre Shellglow**: activado al principio. Desactivado, el PIN también abre Shellglow al iniciarse.
- **Mantener las contraseñas de los gestores de contraseñas**: segundos que una contraseña leída de un gestor de contraseñas permanece en memoria, para no volver a pedirla. El predeterminado es 0, que pide cada vez. Se borra cuando Shellglow se bloquea o se cierra.
- **Guardar contraseñas**: si las contraseñas que escribes al conectar se guardan en la bóveda. **Preguntar cada vez** (el predeterminado), **Siempre** o **Nunca**.

@index: bóveda; contraseña maestra; código de recuperación; PIN; bloqueo automático; guardar contraseñas

## Gestores de contraseñas {#settings-password-managers}

Shellglow puede iniciar sesión en tus hosts con credenciales guardadas en tus gestores de contraseñas: al conectar se ofrecen las credenciales que coinciden, y un host se puede vincular a una. Las contraseñas se leen solo cuando hacen falta y nunca se muestran. Consulta [Gestores de contraseñas](#managers).

La página tiene una fila por gestor de contraseñas, cada una con un interruptor: **1Password**, **Proton Pass**, **Passbolt** y **Bitwarden**. Debajo del nombre, la fila indica en qué estado está, por ejemplo:

- **Necesita su programa de línea de comandos**: 1Password necesita **op**, Proton Pass **pass-cli** y Bitwarden **bw**. Passbolt no necesita ningún programa.
- **No instalado**: no se ha encontrado el programa en este ordenador.
- **Instalado, pero sin sesión iniciada**: inicia sesión en él como indica la fila y vuelve después.
- **Aún no conectado**: en Passbolt y Bitwarden, pulsa **Conectar** e indica tu cuenta.
- **Listo**: sus credenciales se ofrecen al conectar con un host para el que existen. Proton Pass no puede enumerar sus credenciales, así que asígnale a un host su referencia.
- **Comprobando…**: solo se muestra la primera vez que se pregunta a un gestor por su estado. Cada vez que se abre la página, Shellglow vuelve a preguntar en segundo plano mientras la fila sigue mostrando el último estado conocido; activar o desactivar un gestor solo pregunta por ese.

Passbolt y Bitwarden tienen un botón **Conectar** (**Cambiar de cuenta** cuando están listos), que aparece una vez se conoce su estado. Desactivar un gestor también olvida lo que se guardó para iniciar sesión en él. Si tu organización gestiona cuáles están activados, los interruptores no se pueden cambiar, aunque aun así puedes conectar una cuenta.

Consulta también [Passbolt](#managers-passbolt), [Bitwarden](#managers-bitwarden), [1Password](#managers-1password) y [Proton Pass](#managers-protonpass).

@index: gestores de contraseñas; 1Password; Proton Pass; Passbolt; Bitwarden; credenciales

## Acceso de IA {#settings-ai-access}

Qué pueden hacer los programas de IA con Shellglow. Consulta también [Acceso de IA](#ai). Una directiva solo puede hacer estas opciones más estrictas, así que algunas elecciones pueden estar limitadas.

- **Permitir el acceso de la IA**: permite que las herramientas de IA usen Shellglow a través de MCP. Desactivado por defecto.
- **Cuánto actúan por su cuenta los programas de IA**: el perfil, que indica con qué frecuencia se te pregunta dentro de tus reglas: **Asistido** (el predeterminado), **Semiautónomo** o **Totalmente autónomo**. Nunca permite más de lo que permiten las reglas. Consulta [Perfiles](#ai-profile).
- **Gestión de sesiones de IA** (**¿Dónde deben trabajar los agentes de IA?**): lo que ves cuando un programa de IA ejecuta un comando: **Fondo** (sin pestaña), **Terminal dedicada** (una pestaña que puedes seguir; la predeterminada) o **Preguntarme**. Consulta [Dónde trabajan los programas de IA](#ai-where).
- **Cambiar a una terminal nueva de IA al abrirse**: desactivado por defecto, así que una pestaña nueva para un programa de IA se abre junto a la tuya y tú te quedas donde estás.
- **Volver a usar la misma terminal de IA**: un programa de IA mantiene una pestaña por cada host en lugar de abrir una nueva cada vez. Activado por defecto.
- **Mantener abiertas las vistas de IA después**: activado por defecto. Cuando está desactivado, una vista de los comandos de un programa de IA se cierra cinco minutos después de que terminara el último. Las terminales nunca se cierran por ti.
- **Mostrar cuándo está trabajando un programa de IA**: una marca en la pestaña mientras un programa hace algo allí. Activado por defecto. Qué programa escucha una terminal siempre se muestra.
- **Dejar que comparta mis terminales con programas de IA**: compartes una terminal desde el menú de su pestaña y confirmas cada vez. Activado por defecto. Cuando está desactivado, los programas de IA solo escriben en las terminales que abrieron ellos. Consulta [A quién escucha una terminal](#ai-share).
- **Tiempo que un programa de IA puede trabajar por su cuenta (minutos)**: se cuenta desde su primer cambio sobre el que no se te preguntó; después queda en pausa hasta que lo dejes seguir. El predeterminado es 15. Consulta [Límites y pausas](#ai-limits).
- **Cambios que un programa de IA puede hacer en ese tiempo**: solo cuentan los cambios sobre los que no se te preguntó. Al llegar al límite, el programa se pausa. El predeterminado es 50.
- **Cambios que un programa de IA puede hacer en un minuto**: más de estos se rechazan hasta que el minuto tenga margen de nuevo. El predeterminado es 20.
- **Cambios fallidos seguidos antes de pausar un programa de IA**: cuenta un cambio que no se pudo aplicar; un comando que se ejecutó y notificó un error no cuenta. El predeterminado es 3.
- **Hosts que un programa de IA puede modificar a la vez**: mientras modifica algo en este número de hosts, los cambios en otro se rechazan. El predeterminado es 1.
- **Elevar un perfil durante como máximo (minutos)**: el tiempo más largo que se puede dar a un programa de IA un perfil superior en un host, de 5 a 60. El predeterminado es 15.
- **Máximo permiso de IA**: lo máximo que se puede conceder a una herramienta de IA: **Desactivado**, **Solo ver**, **Preguntar cada vez** (el predeterminado), **Preguntar una vez por sesión** o **Permitir**. Consulta [Aprobaciones](#ai-approvals).
- **Herramientas de IA permitidas**: qué herramientas puede usar la IA. Un asterisco (el predeterminado) significa todas; vacío significa ninguna.
- **Programas de IA permitidos**: qué programas de IA pueden usar Shellglow. **Otros programas** son los configurados a mano con el comando. Todos están permitidos por defecto; los asistentes en la web tienen su propio ajuste más abajo.
- **Tipos de herramientas de IA permitidos**: elige la lista y marca cualquiera de **Leer** (herramientas que solo consultan), **Actuar** (ejecutar comandos, escribir en sesiones, abrir y cerrar sesiones, iniciar y detener redirecciones) y **Transferir** (escribir, enviar, descargar o borrar archivos). El botón muestra lo que está marcado. Las tres están marcadas por defecto.
- **Carpetas de este equipo desde las que la IA puede enviar y a las que puede descargar**: las subidas deben venir, y las descargas deben ir, a una de estas carpetas. Vacío (el predeterminado) significa ninguna.
- **Hosts a los que la IA puede acceder**: un asterisco (el predeterminado) significa todos los hosts; vacío significa ninguno.
- **Comandos que la IA nunca puede ejecutar**: un asterisco coincide con cualquier texto. Vacío por defecto.
- **Desactivar el acceso de la IA tras (minutos)**: el acceso de la IA sigue activo hasta que lo desactives; un número menor lo desactiva solo tras ese tiempo. El predeterminado, 525600, es un año.
- **Avisarme cuando un programa de IA esté esperando**: una notificación del sistema cuando un programa de IA pide algo y Shellglow no está en primer plano. Activado por defecto.
- **Permitir asistentes en la web**: permite que los asistentes en la web se conecten a través de un túnel que abres. Desactivado por defecto.
- **Puerto para asistentes en la web**: el lugar donde Shellglow escucha en este ordenador para tu túnel. El predeterminado es 47821.

@index: acceso de IA; MCP; permiso de IA; herramientas de IA; hosts permitidos; comandos denegados; asistentes en la web; perfil de IA; límites de IA; terminales de IA; compartir terminales con IA

## AI Assist {#settings-assist}

AI Assist sugiere cómo terminar lo que escribes en una terminal, con texto más claro después del cursor, y añade una observación breve debajo de la línea cuando un comando parece incorrecto o ha fallado. Consulta una aplicación de IA que ya tengas en este ordenador, con tu propia cuenta. Solo sugiere: no se ejecuta nada a menos que pulses Intro. Está desactivado hasta que lo actives, con el botón del robot en la barra de herramientas de la terminal (entre **Guardar espacio de trabajo** y **Archivos de este host**) o con su atajo, **Ctrl+Shift+I** por defecto.

El botón del robot actúa sobre el host de la terminal en la que estás. Pulsado para activarlo, marca ese host en **Hosts en los que AI Assist está activado** (y activa AI Assist si estaba desactivado); pulsado para desactivarlo, lo desmarca, y AI Assist sigue activo en los otros hosts que marcaste. Pulsarlo es la forma de elegir ese host, así que no hace falta marcarlo antes aquí. Antes de activarse, se comprueba la aplicación de IA elegida. Cuando no hay ninguna elegida, o la elegida no está, no tiene sesión iniciada o no tiene un modelo seleccionado, un mensaje indica cuál es el problema, con un botón a esta página; AI Assist sigue desactivado. Los programas de la página **Acceso de IA**, como Claude Desktop, no cuentan: usan Shellglow, y AI Assist no puede pedirles nada. Cuando tu organización desactiva AI Assist, o no permite la aplicación elegida, pulsar el botón no cambia nada y su descripción emergente indica el motivo.

- **Aplicación de IA**: **Ninguno** (la predeterminada), **Claude Code**, **Codex**, **Gemini CLI**, **Ollama en este ordenador** o **Modelos de Ollama en la nube**. La nota debajo indica si se ha encontrado la aplicación y si tiene sesión iniciada, y qué hacer si no. Las aplicaciones se buscan como lo hace **Acceso de IA**: en el PATH, donde npm y tus propias instalaciones colocan los programas, o (Codex) dentro de la aplicación Codex de Microsoft Store. Una aplicación que está pero sin sesión iniciada muestra **Encontrado, pero sin sesión iniciada**, con el comando que debes ejecutar en una terminal (**codex login** para Codex, **claude auth login** para Claude Code). Shellglow nunca instala una aplicación ni inicia sesión por ti. **Comprobar de nuevo** lo intenta una vez más.
- **Modelo**: se elige de la lista que ofrece la propia aplicación cuando puede listarlos (Ollama); si no, se escribe, o se deja vacío para que la aplicación elija. **Probar** envía una sola línea corta inventada, nunca el texto de tu terminal, para comprobar que el modelo responde.
- **Esfuerzo de razonamiento**: solo se muestra cuando la aplicación y el modelo permiten elegirlo. Un valor más bajo responde antes.
- **Obligar al modelo a responder deprisa**: indica al modelo que responda sin pensar antes. Desactivado por defecto, y no se recomienda: puede empeorar mucho AI Assist, de modo que podría pasar por alto errores y comandos arriesgados, o sugerir otros incorrectos. Un mensaje lo advierte antes de activarlo. Prueba primero con un **Esfuerzo de razonamiento** más bajo.
- **Asistente de IA en la terminal**: activado o desactivado para todos los hosts. Desactivado por defecto.
- **Sugerencias mientras escribes** y **Comentarios bajo la línea**: cada uno se puede desactivar por separado. Activados por defecto.
- **Líneas de salida enviadas con cada petición**: cuánto de lo que hay encima del prompt se envía con cada petición. 10 por defecto; 0 envía solo la línea que escribes.
- **Solo en los hosts que elija** y **Hosts en los que AI Assist está activado**: AI Assist solo funciona en los hosts que marques aquí o con el botón del robot, incluida la terminal local. Activado por defecto, sin ningún host marcado.
- **Guardar lo enviado en el registro de IA**: desactivado por defecto; en ese caso el registro solo guarda los tamaños.
- Los atajos de AI Assist están en [Atajos de teclado](#settings-keyboard-shortcuts), en **AI Assist**: **Aceptar una sugerencia** (**Flecha derecha** por defecto), **Aceptar una palabra** (**Ctrl+Flecha derecha**), **Cerrar una observación** (**Esc**) y **Activar o desactivar AI Assist** (**Ctrl+Shift+I**, igual que el botón del robot). Los tres primeros solo actúan mientras se muestra una sugerencia u observación; en otro caso, las teclas van a la terminal como siempre.

Una sugerencia se dibuja sobre la terminal y nunca forma parte de su texto: no se copia, no se selecciona, no se busca ni se escribe en un registro de sesión. Aceptarla escribe solo el texto, nunca Intro. Una observación aparece en una línea propia debajo de la que escribes, se cierra con **Esc** o con un clic, y desaparece cuando cambia la línea o se ejecuta un comando; los lectores de pantalla leen ambas como descripción de la terminal. Mientras las observaciones están activadas, la última línea de la terminal queda libre para ellas, así que nada se mueve cuando aparece una. **Esc** llega igualmente a la terminal después de cerrar una observación, así que una shell o un editor que lo usan no pierden nada. Mientras lo que escribes llega a varios paneles a la vez, AI Assist se mantiene en silencio y vuelve cuando eso termina.

Cuando la aplicación de IA no tiene nada que sugerir, no se muestra nada. Una respuesta que explica en lugar de terminar el comando, o que tiene más de 80 caracteres, también se descarta. Una sugerencia solo se muestra si cabe en el resto de la línea, hasta el borde derecho de la terminal; nunca se corta, así que al aceptarla se escribe exactamente lo que ves. Cuando una observación indica que la línea tiene un error (**//ERROR:**), esa línea no recibe sugerencias.

AI Assist inicia la aplicación de IA con sus herramientas desactivadas: Codex sin tus ajustes propios de Codex y sin servidores MCP; Gemini CLI sin extensiones, sin servidores MCP y sin herramientas, con un ajuste en un archivo de configuración de la carpeta propia de Shellglow que Gemini aplica por encima de tus ajustes (tus archivos de configuración nunca se modifican). Esa carpeta solo contiene ese archivo: si aparece cualquier otra cosa en ella, AI Assist no pregunta nada, y Ajustes › AI Assist lo indica. Si no se puede escribir el registro de uso de la IA, AI Assist no pregunta nada. Si Windows no puede mantener una aplicación de IA junto con los programas que inicia, la aplicación no se ejecuta.

Antes de enviar nada, se quitan los secretos, junto con tus contraseñas desbloqueadas y los nombres de tus hosts, sus direcciones y tu usuario. Nada se envía mientras la terminal no muestra lo que escribes (una petición de contraseña), mientras se ejecuta un programa de pantalla completa, o en un host que no marcaste. Cada petición es una línea en el registro de IA. La parada roja de la barra de título también detiene AI Assist: cada petición en curso o en espera se detiene al momento, junto con la aplicación de IA y lo que haya iniciado. Una directiva puede desactivarlo, limitar las aplicaciones y los modelos, o exigir que se elijan los hosts; cuando lo exige, el botón del robot sigue siendo la forma de elegir un host. Cuando el botón del robot está atenuado, su descripción emergente indica el motivo.

@index: AI Assist; asistente; sugerencias; autocompletado; observaciones; botón del robot; Claude Code; Codex; Gemini CLI; Ollama; texto fantasma

## Actualizaciones {#settings-updates}

- **Buscar actualizaciones**: busca una versión nueva en la página de GitHub del proyecto una vez al día, y la ofrece en la barra de título. Activado por defecto.

Cuando tu organización actualiza tu copia por ti, la fila muestra **Las actualizaciones las gestiona tu organización** y no se puede cambiar. También puedes comprobarlo a mano desde [Acerca de](#settings-about). Consulta [Actualizaciones](#updates).

@index: actualizaciones; buscar actualizaciones; nueva versión

## Acerca de {#settings-about}

La última página te informa sobre esta copia de Shellglow:

- el logotipo (o el de tu organización), el nombre y la versión, con la licencia: software libre bajo la Licencia Pública General de GNU, versión 3. **Con la tecnología de Shellglow** se muestra siempre.
- **GitHub**, que abre la página del proyecto.
- **Políticas**, cuando tu organización ha establecido alguna: cada valor que fijó una directiva, de dónde viene (**Gestionado para este equipo**, **Gestionado para ti**, **Recomendado para este equipo** o **Recomendado para ti**) y si está **Vigente**, **No vigente** porque una directiva más estricta decide, o **Ignorado** con el motivo. **Atrás** regresa a Acerca de.
- **Buscar actualizaciones**, o **Actualizar a** una versión nueva cuando se ha encontrado una, a menos que tu organización gestione las actualizaciones.
- Lo que añade tu organización, cuando lo configura: un mensaje de bienvenida, una sección **Ayuda** con el nombre, el teléfono, el correo y el **Sitio web de soporte** de su servicio de asistencia, y enlaces a su propia documentación.

@index: acerca de; versión; licencia; políticas vigentes; servicio de asistencia; soporte
