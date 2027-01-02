# Archivos {#files}

La página **Archivos** es un explorador de archivos con dos paneles, para copiar archivos entre tu equipo y un servidor, o entre dos servidores.

Cada panel puede mostrar este equipo o cualquiera de tus hosts que ofrezcan archivos: hosts SSH, SFTP, FTP, S3, WebDAV, Azure Blob Storage y Google Cloud Storage. Para abrir de inmediato los archivos de un host, elige **Archivos de este host** en el menú del host en la página **Hosts**; el host se abre en el panel de la derecha.

También puedes ver los archivos de un servidor junto a su terminal (consulta [Archivos junto a una terminal](#terminal-files)).

Tu organización puede desactivar el explorador de archivos.

@index: archivos; explorador de archivos; SFTP; FTP; S3; WebDAV; Azure; Google Cloud Storage; gestor de archivos

## Los dos paneles {#files-sides}

En la parte superior de cada panel hay una lista de lugares: **Este equipo** y tus hosts. Elige uno para mostrar sus archivos. Si el host pide una contraseña o una clave del servidor, Shellglow te la pide, igual que con una terminal.

Debajo de la lista:

- **Subir** va a la carpeta de arriba, y **Actualizar** vuelve a leer la carpeta.
- **Mostrar archivos ocultos** muestra u oculta los archivos ocultos (consulta [Archivos ocultos, filtros y orden](#files-hidden)).
- El cuadro **Carpeta** muestra dónde estás. Escribe otra carpeta y pulsa **Intro** para ir a ella.
- El cuadro **Filtrar** muestra solo los nombres que contienen lo que escribas.

Haz doble clic en una carpeta para abrirla, y haz doble clic en un archivo para editarlo (consulta [Editar archivos](#files-edit)). Los enlaces llevan a lo que apuntan.

Haz clic en un archivo para elegirlo. Mantén pulsado **Ctrl** y haz clic para elegir varios, o **Mayús** para elegir una serie seguida. La parte inferior del panel muestra cuántos elementos hay, o cuántos están elegidos.

Desde el teclado, pulsa **Tab** hasta que una lista tenga el foco. Las teclas de flecha, **Inicio**, **Fin**, **Re Pág** y **Av Pág** se mueven en ella y eligen el archivo en el que estás. Mantén pulsado **Mayús** para elegir una serie de archivos, o **Ctrl** para moverte sin elegir y pulsa **Espacio** para añadir uno. **Intro** abre, **Supr** elimina (Shellglow pregunta antes) y la tecla **Menú** o **Mayús+F10** abre el menú. Los encabezados de columna también se alcanzan con **Tab**.

Si una carpeta no se puede leer, el panel dice **No se pudo abrir esta carpeta**, con el motivo y **Reintentar**.

@index: dos paneles; lugares; Este equipo; Subir; Actualizar; Carpeta; elegir archivos

## Copiar y transferencias {#files-transfers}

Para copiar archivos de un panel al otro:

1. Abre en un panel la carpeta a la que quieres copiar.
2. En el otro panel, elige los archivos o carpetas que quieres copiar.
3. Haz clic en **Copiar →** (en el panel de la izquierda) o en **← Copiar** (en el panel de la derecha). También puedes hacer clic derecho y elegir **Copiar**.

También puedes arrastrar archivos desde tu equipo (desde el Explorador de Windows, por ejemplo) y soltarlos en un panel: se copian en la carpeta que muestra ese panel, sea un servidor o este equipo. En Windows, el panel que queda bajo el puntero se ilumina antes de que sueltes. Cuando el sistema no indica dónde está el puntero, Shellglow pregunta a qué panel copiar en cuanto sueltas. Si ese panel todavía está abriendo su carpeta, o muestra otra carpeta cuando eliges, no se copia nada y Shellglow lo indica.

#### La lista de transferencias

Las transferencias aparecen en una lista debajo de los dos paneles. Cada una indica qué copia, desde qué lugar hasta qué lugar, qué está haciendo en palabras (**Esperando su turno**, **Copiando**, **Comprobando la copia**, **En pausa**, **Interrumpido**, **Terminado**, **Omitido**, **Fallido** o **Detenido antes del final**), cuánto se ha copiado, a qué velocidad y cuánto falta. Se copian varios archivos a la vez (cuatro, a menos que tus ajustes digan otra cosa), y se conservan las fechas de modificación.

- **Pausar** y **Continuar** detienen y reanudan una transferencia.
- **Iniciar la siguiente** (la flecha de una transferencia que espera su turno) la pasa delante de las demás que esperan.
- **Reintentar** vuelve a iniciar una que ha fallado o se ha detenido. Los archivos ya copiados se conservan.
- **Detener** (la cruz de una transferencia que sigue en curso) la detiene y elimina el archivo que estaba copiando a medias. La transferencia permanece en la lista.
- **Quitar de la lista** (la cruz de una transferencia terminada) quita solo esa transferencia y ninguna otra. Si falló, el archivo copiado a medias que dejó también se elimina con ella.

Encima de la lista, **Pausar todo**, **Continuar con todo**, **Volver a intentar todo** y **Detener todo** actúan sobre todas las transferencias a la vez; Shellglow pregunta antes de detenerlas todas. **Limpiar completadas** quita todas las transferencias que terminaron bien o se omitieron. Las fallidas y las detenidas permanecen, para que puedas volver a intentarlas.

Quitar una transferencia de la lista nunca elimina los archivos que copió.

Una transferencia que termina con **Omitido** no copió nada, porque el archivo ya estaba y elegiste omitirlo. Cuando se comprueban las copias (consulta [Ajustes de transferencia de archivos](#settings-file-transfer)), una transferencia terminada indica que la copia se comprobó, o **Tamaño comprobado**, y una copia que no coincide cuenta como fallida. Si una transferencia falla mientras estás en otra página, Shellglow te lo indica, con **Mostrar** para volver aquí.

#### Cuando un archivo ya existe

Cuando ya hay un archivo con el mismo nombre en el lugar adonde va la copia, Shellglow pregunta antes de reemplazarlo. La pregunta indica la carpeta y el archivo, y muestra el tamaño y la fecha de ambos: el que se copia y el que ya está.

- **Reemplazar** pone el archivo nuevo en lugar del antiguo.
- **Conservar ambos** conserva el archivo antiguo y da al nuevo un nombre libre, como `nombre (1)`.
- **Omitir** deja este archivo fuera.
- **Detener** detiene toda la transferencia. No se modifica nada de lo que ya estaba.

Cuando se copia una carpeta, **Reemplazar todo**, **Conservar ambos para todos** y **Omitir todos** responden también por el resto de sus archivos. Una carpeta que ya existe nunca se reemplaza por un archivo: elige **Conservar ambos** u **Omitir**. Para que te pregunte cada vez, deja activada la opción **Confirmar antes de sobrescribir** en [Ajustes](#settings-file-transfer).

#### Después de reiniciar

Las transferencias que no han terminado permanecen en la lista cuando cierras Shellglow. La próxima vez que lo abras, Shellglow indica cuántas han vuelto, y esperan en la lista: haz clic en **Continuar** para seguir. Antes de añadir datos a un archivo copiado a medias, Shellglow vuelve a abrir ambos lugares, comprueba que son el mismo servidor y la misma cuenta, y que el archivo y lo copiado hasta ese momento siguen siendo los mismos. Si el archivo ha cambiado, lo pregunta: **Empezar de nuevo** copia el archivo otra vez desde el principio, **Conservar ambos** lo copia con un nombre libre, y **Omitir** lo deja fuera.

Si un servidor ya no es el mismo servidor o la misma cuenta, la transferencia lo indica y no continúa por sí sola: **Continuar de todos modos…** pregunta antes. Detener una transferencia que ha vuelto abre sus lugares para eliminar el archivo sin terminar que dejó; si eso no se puede hacer, Shellglow pregunta antes de detenerla y dejar el archivo donde está.

Las transferencias con un host que no está guardado (abierto con **Conexión rápida**) no pueden continuar tras reiniciar. Cuando cierras Shellglow con transferencias de este tipo, te lo indica antes.

Si no se pueden guardar los cambios de la lista, por ejemplo porque el disco está lleno, se mantiene en pantalla un aviso hasta que se guarden. Mientras tanto, las transferencias siguen. Si cierras Shellglow antes, la lista puede estar desactualizada la próxima vez que se inicie.

#### Historial de transferencias

Haz clic en **Historial** encima de la lista, o en **Historial de transferencias** cuando la lista está vacía, para ver las transferencias terminadas que Shellglow guarda: qué se copió, desde dónde hasta dónde, cómo terminó, su tamaño y cuándo. Escribe en **Filtrar** para encontrar una. **Borrar el historial** las olvida todas, tras preguntar. No elimina ningún archivo copiado y no detiene nada que esté en curso, en espera o interrumpido. Cuántos días se guardan las transferencias terminadas se configura en [Ajustes](#settings-file-transfer).

Arrastrar archivos desde Shellglow hasta el escritorio todavía no es posible: usa **Copiar** hacia este equipo.

@index: copiar archivos; transferencia; subir; descargar; arrastrar y soltar; Reemplazar; Omitir; Conservar ambos; lista de transferencias; pausar todo; detener todo; historial de transferencias; borrar historial; transferencia interrumpida; reanudar; verificación

## Editar archivos {#files-edit}

Para editar un archivo, haz doble clic en él, o elígelo y haz clic en **Editar** (el botón del lápiz). Se abre en una pestaña junto a tus terminales, tanto si está en este equipo como en un servidor.

La pestaña lleva el nombre del archivo, y el host si el archivo está en un servidor, para que dos archivos con el mismo nombre en servidores distintos no se confundan. El mismo nombre aparece a la derecha de la barra de herramientas del documento. Un archivo que ya está abierto se muestra donde está, sin abrirlo dos veces. Un punto delante del nombre marca los cambios que no están guardados.

Un documento es texto plano. Puedes escribir, seleccionar, copiar y pegar, deshacer y rehacer, buscar (**Ctrl+F**), reemplazar (**Ctrl+H**) e ir a una línea (**Ctrl+G**). Su barra de herramientas tiene las mismas acciones, y la línea de abajo indica dónde está el cursor, la codificación del archivo y sus finales de línea. Shellglow conserva la codificación y los finales de línea que tenía el archivo, así que al guardar solo cambia lo que modificaste.

Haz clic derecho en un archivo para ver las otras formas de abrirlo:

- **Editar**: en una pestaña, para cambiarlo.
- **Ver como texto**: en una pestaña, solo para leer.
- **Ver como bytes**: lo que contiene el archivo, byte a byte, para archivos que no son texto. Allí no se puede cambiar nada.
- **Abrir en otro programa**: en un programa de tu equipo (consulta más abajo).

Un archivo que no parece texto lo indica y ofrece **Mostrar los bytes**. Abrir un archivo nunca lo ejecuta.

Para empezar un documento vacío, o para abrir un archivo de este equipo sin la página **Archivos**, abre la paleta de comandos y elige **Documento nuevo** o **Abre un archivo para editar**. Desde una línea de comandos, **shellglow --edit** seguido de un archivo lo abre de la misma forma.

Si prefieres que un doble clic abra los archivos en tus propios programas, desactiva **Abrir archivos en Shellglow** en [Ajustes › Documentos](#settings-documents). Entonces **shellglow --edit** también abre el archivo en su programa.

#### Guardar

**Ctrl+S** guarda el documento donde está su archivo: el archivo de un servidor vuelve a su servidor. **Ctrl+Mayús+S** lo guarda con otro nombre en este equipo, y la pestaña pasa a pertenecer a ese archivo. Un documento nuevo pregunta dónde guardarse la primera vez. Un archivo que está abierto para cambiarlo en otra pestaña no se puede sobrescribir desde esta.

Si un guardado no funciona, una línea encima del texto indica por qué, y tus cambios se mantienen en la pestaña. Elige **Reintentar**, o **Guardar como** para conservarlos en este equipo.

#### Cuando el archivo ha cambiado en otro lugar

Antes de guardar, Shellglow comprueba si el archivo sigue siendo el que leyó. Si encuentra un cambio, no guarda: una línea encima del texto lo indica y ofrece:

- **Sobrescribir**: guarda tu texto encima del archivo tal como está ahora.
- **Volver a leer**: toma el archivo tal como está ahora. Tus cambios aquí se pierden.
- **Comparar**: muestra el archivo tal como se guardó junto a tu texto, en otra pestaña, para que lo mires antes de elegir (consulta [Comparar archivos](#files-compare)).
- **Guardar como**: conserva tu texto en otro archivo de este equipo.

La cruz cierra la línea y deja todo como está. Si el archivo ya no existe, la línea ofrece **Guardar** y **Guardar como**.

Esta comprobación puede pasar por alto un cambio. Y un cambio que otra persona haga después, mientras se guarda tu texto, puede sobrescribirse sin aviso. Esto vale para todos los servidores, incluidos WebDAV, Azure Blob Storage y Google Cloud Storage.

#### Cerrar con cambios sin guardar

Al cerrar una pestaña, una ventana o Shellglow, primero pregunta **¿Guardar los cambios en** el documento: **Guardar**, **No guardar** o **Cancelar**. Con varios documentos, pregunta una sola vez por todos: **Guardar todo**, **No guardar** o **Cancelar**. Si un guardado no funciona, no se cierra nada.

El texto sin guardar solo está en su pestaña, nunca en un archivo propio, así que no se puede recuperar si Shellglow se detiene de forma inesperada. Un espacio de trabajo guardado recuerda qué archivos estaban abiertos, pero no lo que se escribió en ellos. Un archivo de un host que no está guardado (abierto con **Conexión rápida**) no se recuerda.

Mientras Shellglow está bloqueado, los documentos están ocultos, y no se abre, guarda ni cierra nada. Salir entonces pierde lo que no está guardado: consulta [La pantalla de bloqueo](#vault-lock).

#### Lo que decide tu organización

Abrir un archivo de un servidor lo lee, y guardarlo lo devuelve. Cuando tu organización ha desactivado las descargas, las subidas o el cambio de archivos en los servidores, el archivo no se abre o no se guarda, y un mensaje lo indica. Cuando tu organización guarda un registro de transferencias, cada lectura y cada guardado de un archivo de un servidor queda anotado en él.

#### Abrir en otro programa

**Abrir en otro programa** obtiene una copia de un archivo de un servidor y la abre en un programa de tu equipo. Cada vez que la guardas allí, Shellglow envía tus cambios de vuelta al servidor a través de la lista de transferencias, y muestra **Cambios enviados a** el archivo.

Las ediciones activas aparecen en el panel **Ediciones abiertas** de la página **Archivos** y en el panel de archivos de la terminal, con el host, la carpeta y el estado de cada archivo. Desde ahí puedes volver a abrir el archivo en tu editor, enviar de nuevo los cambios pendientes o fallidos, guardar una copia en este equipo o cerrar la sesión de edición.

Si Shellglow detecta que alguien cambió o eliminó el archivo en el servidor mientras editabas, deja el archivo del servidor como está. Selecciona **Resolver…** para elegir entre **Reemplazar el archivo del servidor** (o **Volver a crear en el servidor**), **Conservar la versión del servidor y recargar**, **Guardar como archivo nuevo en el servidor**, **Guardar una copia en este ordenador** o **Decidir más tarde**. Aquí también, la comprobación puede pasar por alto un cambio, y uno hecho después puede sobrescribirse sin aviso.

La copia se elimina al cerrar la sesión de edición. Si Shellglow se cierra cuando los cambios aún no han llegado al servidor, pregunta antes de salir; las copias no enviadas permanecen en la carpeta **editing** de [la carpeta de datos de Shellglow](#trouble-data) y vuelven a aparecer en **Ediciones abiertas** la próxima vez que se inicie Shellglow, para que puedas volver a abrirlas, enviarlas, guardar una copia o descartarlas.

Qué programa lo abre:

- Los archivos normales se abren en el programa que usa tu sistema para ellos.
- Los scripts y otros archivos que se ejecutarían al abrirse (como .bat, .ps1, .sh o páginas web) se abren en su lugar en un editor de texto plano: el Bloc de notas en Windows.
- Los programas nunca se abren: Shellglow indica que el archivo es un programa, así que no se abre aquí.

Los archivos de este equipo se abren directamente, de la misma forma.

@index: editar archivo; editor de texto; documento; edición remota; guardar en el servidor; abrir archivo; ver como texto; ver como bytes; hex; cambios sin guardar; archivo cambiado en el servidor; sobrescribir; volver a leer; Bloc de notas; abrir en otro programa

## Comparar archivos {#files-compare}

Shellglow muestra dos archivos de texto uno junto al otro en una pestaña, con las líneas que difieren marcadas. Los archivos pueden estar en este equipo, en un servidor, o uno en cada sitio. Comparar no modifica ninguno de los dos archivos.

- Dos archivos en la misma carpeta: elige ambos, haz clic derecho y elige **Comparar lado a lado**.
- Dos archivos en lugares distintos: haz clic derecho en el primero y elige **Elegir para comparar**. Después, haz clic derecho en el otro, en cualquiera de los paneles o en otro host, y elige **Comparar con**: el menú indica el archivo que elegiste primero.
- En la página **Herramientas**, [Comparar archivos](#tools-compare-files) tiene un botón **Lado a lado** para los dos archivos de sus campos.
- Desde una línea de comandos, **shellglow --compare-files** y dos archivos de este equipo.
- En un documento, **Comparar con lo guardado** en la barra de herramientas muestra tus cambios junto al archivo tal como está guardado.

El primer archivo está a la izquierda y el segundo a la derecha, cada uno bajo su nombre. La línea encima de ellos indica dónde está cada uno.

- **F8** o **Alt+Abajo** van al siguiente cambio, y **Mayús+F8** o **Alt+Arriba** al anterior. Los botones de flecha encima de los archivos hacen lo mismo, junto a **Cambio 2 de 5** y a los números de líneas añadidas, eliminadas y cambiadas.
- **Ignorar espacios**, **Ignorar mayúsculas** e **Ignorar finales de línea** dejan esas diferencias fuera.
- **Como una sola lista** muestra ambos archivos en una columna; **Lado a lado** los vuelve a poner uno junto a otro.
- **Copiar este cambio** y **Copiar toda la comparación** copian como texto lo que ves.
- **Intercambiar lados** pone el archivo de la izquierda a la derecha.
- **Volver a leer ambos archivos** compara los archivos tal como están ahora.

Cuando no hay nada que mostrar, la pestaña dice **Sin diferencias**. Un archivo que no es texto, o que es demasiado grande, no se compara, y la pestaña indica cuál es.

Comparar un archivo de un servidor lo lee: si tu organización ha desactivado las descargas, no se compara.

@index: comparar archivos; lado a lado; diferencias; siguiente cambio; cambio anterior; intercambiar lados; comparar con lo guardado; F8

## Permisos, cambio de nombre y eliminación {#files-permissions}

Haz clic derecho en un archivo o carpeta para ver un menú: **Abrir**, **Editar**, **Copiar**, **Cambiar nombre**, **Permisos**, **Nueva carpeta** y **Eliminar**. Un archivo también tiene **Ver como texto**, **Ver como bytes**, **Abrir en otro programa** y **Elegir para comparar** (consulta [Editar archivos](#files-edit) y [Comparar archivos](#files-compare)).

#### Permisos

La columna **Permisos** muestra quién puede leer, escribir y ejecutar cada archivo, como en Linux (por ejemplo **rw-r--r--**). Solo aparece en los lugares que tienen permisos: los servidores SFTP y FTP, y este equipo en Linux y macOS. S3, WebDAV, Azure y Google Cloud Storage no tienen permisos, y tampoco las carpetas de Windows, así que allí no aparecen la columna ni la acción **Permisos**.

Para cambiarlos, elige uno o varios archivos, haz clic derecho, elige **Permisos** y escribe el nuevo valor como tres o cuatro dígitos del 0 al 7. El cuadro empieza con los permisos que tienen ahora los archivos, cuando todos tienen los mismos:

- **644**: el propietario puede leer y escribir; los demás solo pueden leer.
- **755**: igual que 644, y además todos pueden ejecutarlo (o abrir la carpeta).
- **600**: solo el propietario puede leerlo y escribirlo.

Solo cambian los archivos que elegiste, no lo que hay dentro de una carpeta, y nada más cambia: ni el propietario, ni las fechas. **Cancelar** no cambia nada. Tu organización puede prohibir cambiar los permisos en los servidores.

#### Cambiar nombre y nuevas carpetas

**Cambiar nombre** pide el nuevo nombre. **Nueva carpeta** (también un botón en la parte inferior de cada panel) pide el nombre de la carpeta que hay que crear.

#### Eliminar

Elige los archivos y haz clic en **Eliminar** (el botón de la papelera), o elige **Eliminar** en el menú. Shellglow pregunta si quieres eliminarlos para siempre, porque **Esto no se puede deshacer.** Los archivos que el filtro o el botón del ojo oculta en la lista no están elegidos, así que no se eliminan. Cuando se elimina una carpeta, también se elimina todo lo que contiene, incluidos los archivos que no se muestran.

@index: permisos; chmod; 644; 755; cambiar nombre; nueva carpeta; eliminar archivos

## Archivos ocultos, filtros y orden {#files-hidden}

#### Archivos ocultos

En Linux y sistemas parecidos, los archivos cuyo nombre empieza por un punto (como **.bashrc**) están ocultos. Haz clic en **Mostrar archivos ocultos** (el botón del ojo) para verlos; aparecen un poco atenuados. Haz clic de nuevo para ocultarlos. Cada panel recuerda su propia elección. Si los archivos ocultos se muestran al principio, se configura en [Ajustes](#settings).

#### Filtrar

Escribe parte de un nombre en el cuadro **Filtrar** para mostrar solo los archivos cuyo nombre lo contenga. Borra el cuadro para volver a ver todo. Cuando el filtro o el botón del ojo oculta un archivo elegido, este deja de estar elegido, incluso cuando vuelve a mostrarse.

#### Ordenar

Haz clic en un encabezado de columna, **Nombre**, **Modificado** o **Tamaño**, para ordenar por él. Haz clic otra vez en el mismo encabezado para invertir el orden. Una flecha junto al encabezado indica cómo está ordenada la lista.

En una ventana estrecha, las columnas **Modificado** y **Permisos** no se muestran, para dejar sitio a los nombres.

@index: archivos ocultos; archivos que empiezan por punto; filtrar; ordenar; columnas; mostrar archivos ocultos
