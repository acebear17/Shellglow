# Scripts {#scripts}

Un script es un programa pequeño, escrito en Lua, que Shellglow ejecuta por ti. Puede mirar tus hosts, conectarse a los que elijas, ejecutar comandos allí, leer y copiar archivos, y poner lo que encuentra en una tabla. Lua viene con Shellglow: no hay nada que instalar. Los scripts están en la página **Scripts**, que abres desde la barra de la izquierda.

Tres cosas de Shellglow se parecen, y cada una sirve para algo distinto:

- Un [fragmento](#snippets) es un comando, o unos pocos, guardados para que Shellglow los escriba o los ejecute por ti.
- Una [macro](#snippets-macros) es una grabación de lo que escribiste en una terminal, para volver a escribirlo.
- Un script decide por sí mismo qué hacer después. Puede comparar respuestas, recorrer muchos hosts, pedirte valores y generar un informe.

La lista muestra primero **Tus scripts**, y después **Primeros pasos** y **Ejemplos**, que vienen con Shellglow. Debajo de cada nombre está lo que el script dice de sí mismo. Escribe en **Buscar** para reducir la lista. Haz clic en un script para abrirlo en una pestaña. Abrir un script solo lo muestra: nada se ejecuta hasta que pulsas **Ejecutar**.

Cada script tiene botones a su derecha:

- **Ejecutar** abre el script en su pestaña y lo ejecuta allí.
- **Cambiar nombre** le da otro nombre. Su archivo también se renombra.
- **Duplicar** crea una copia que es tuya. Para un script que viene con Shellglow, el botón se llama **Guardar como script propio**.
- **Exportar** guarda una copia en un archivo.
- **Quitar** lo elimina, después de preguntar.

En la parte superior de la página, **Nuevo script** crea un script, **Importar** añade uno desde un archivo, **Guía** abre esta página, y **Detener todo** aparece mientras un script se ejecuta.

La [paleta de comandos](#start-palette) ofrece lo mismo: **Nuevo script**, **Importar un script**, **Guía de scripting**, **Abrir la carpeta de scripts**, y cada script de la lista por su nombre.

@index: scripts; Lua; página Scripts; automatización; biblioteca de scripts; scripts de primeros pasos; ejemplos; diferencia entre fragmentos, macros y scripts

## Escribir un script {#scripts-write}

Pulsa **Nuevo script**, dale un nombre y elige desde qué empezar: **Un script vacío**, o **Ejecutar un comando en los hosts elegidos**. Pulsa **Crear**. El script se abre en una pestaña, en el mismo editor que cualquier otro archivo: consulta [Editar archivos](#files-edit). Ctrl+S lo guarda.

Mientras escribes, Shellglow lee el script sin ejecutarlo. Un error aparece subrayado y se enumera en **Problemas**, debajo del texto. Según escribes, el editor sugiere lo que viene después y explica para qué sirve cada función.

Las primeras líneas de un script son comentarios que indican qué es. Los más usados:

- -- @name: el nombre del script en la lista.
- -- @description: la línea que se muestra debajo de su nombre.
- -- @permission: algo que el script necesita tener permitido, como sessions.execute para ejecutar comandos. Una línea por cada uno.
- -- @parameter: un valor que Shellglow pide antes de ejecutar el script: texto, un número, sí o no, o uno de una lista.

Los scripts de **Primeros pasos** muestran cada uno de estos elementos en pocas líneas, y ninguno se conecta a nada. No se pueden modificar: pulsa **Guardar como script propio** para obtener una copia que puedas cambiar. Ctrl+Mayús+S hace lo mismo con cualquier script, con lo que haya en el editor.

Cada uno de tus scripts es un archivo .lua normal en la carpeta de scripts de Shellglow. **Abrir la carpeta de scripts**, en la paleta de comandos, indica dónde está. Un archivo .lua que tú mismo pongas allí aparece en la lista como **Encontrado en la carpeta de scripts**, y se trata como un script importado. Cuando un archivo Lua de otro lugar está abierto en una pestaña, **Añadir a mis scripts** en la paleta de comandos lo importa.

No escribas contraseñas en un script. El inicio de sesión de un host se queda con el host: un script se conecta con él y nunca lo ve.

@index: nuevo script; escribir un script; editor de Lua; cabecera del script; nombre; descripción; permiso; parámetro; Problemas; carpeta de scripts; archivo lua; Guardar como script propio; Añadir a mis scripts

## Ejecutar un script {#scripts-run}

Con la pestaña del script al frente, pulsa **Ejecutar script** en la barra sobre el texto, o F5. Se ejecuta lo que el editor tiene en ese momento, guardado o no. Si el script tiene un error, se muestra la línea y nada se ejecuta.

Antes de empezar, Shellglow pide lo que necesita el script:

- **Sus valores**, cuando el script tiene parámetros. Un valor que no encaja, como un número fuera de rango, se rechaza allí, con el motivo al lado. La próxima ejecución empieza con lo que diste la última vez.
- **Sus hosts**, cuando el script trabaja con hosts. Márcalos como en la página Fragmentos. El script solo llega a los hosts marcados para esa ejecución.

Después, si el script necesita que se le permita algo, Shellglow lo pregunta. Consulta [Lo que puede hacer un script](#scripts-allow).

Lo que escribe el script aparece en **Salida**, debajo del texto, con las advertencias y los errores marcados. La línea de encima indica el estado de la ejecución: **Ejecutando**, cuánto avanza cuando el script lo indica, y al final **Hecho**, **Fallido** o **Detenido**, con el tiempo que tardó. Lo que devuelve el script se muestra como **Resultado**. Una tabla muestra sus primeras 200 filas; **Guardar la tabla como CSV**, en la paleta de comandos, guarda todas.

Cuando una ejecución falla, la salida indica qué tipo de fallo fue: un error en el script, un valor incorrecto, algo que no tenía permiso para hacer, algo desactivado aquí, un límite alcanzado, o que se detuvo. Cuando el error está en el propio script, su línea aparece marcada.

#### Detener

Pulsa **Detener script**, o Mayús+F5. El script termina donde está. Detenerlo no puede deshacer lo que un servidor ya ha hecho. Cerrar la pestaña de un script en ejecución pregunta primero y después lo detiene, y lo mismo ocurre al cerrar Shellglow. **Detener todo** en la página Scripts detiene todos los scripts.

Un script se ejecuta de uno en uno. Pueden ejecutarse varios a la vez, hasta ocho; los demás esperan su turno. Un script se detiene solo cuando se ejecuta más tiempo, usa más memoria o escribe más de lo que permiten los ajustes: consulta [Ajustes de scripts](#settings-scripting).

Cuando Shellglow está bloqueado, lo que pregunta un script se cierra sin respuesta, y ningún script empieza hasta que lo desbloqueas.

@index: ejecutar un script; Ejecutar script; F5; detener un script; Mayús+F5; Detener todo; salida del script; Salida; resultado; script fallido; parámetros; elegir hosts para un script; guardar la tabla; CSV

## Lo que puede hacer un script {#scripts-allow}

Un script que solo calcula cosas no necesita permiso. Uno que se conecta a hosts, ejecuta comandos, o lee y escribe archivos lo indica en sus primeras líneas, y Shellglow te pregunta antes de que se ejecute nada de él. La pregunta se llama **¿Permitir que … se ejecute?** y enumera cada cosa que el script pide hacer, los hosts y las carpetas de este equipo. Lo que merece una segunda mirada, como ejecutar comandos, destaca.

- **Permitir una vez** deja que esta ejecución haga lo que aparece en la lista.
- **Permitir siempre esta versión** hace lo mismo y no vuelve a preguntar mientras el script siga exactamente igual. Cambia una letra y vuelve a preguntar.
- **No permitir** no ejecuta nada.

Shellglow ajusta el script a lo que permitiste. Cuando un script en ejecución intenta llegar a un host o a una carpeta que no formaban parte de lo permitido, Shellglow se detiene ahí y pregunta: **Permitir para esta ejecución**, **Permitir solo esta vez** o **No permitir**.

Un script también puede preguntarte algo mientras se ejecuta: un valor, una elección, un archivo. Esa pregunta la dibuja Shellglow, y su título indica el nombre del script. No escribas contraseñas allí: el script lee lo que respondas.

Pase lo que pase con los permisos, un script nunca ve contraseñas, claves ni nada más que haya en la bóveda. No puede iniciar programas en este equipo, no puede llegar a las carpetas propias de Shellglow, y solo llega a la red a través de tus hosts.

Un script que importaste, o uno encontrado en la carpeta de scripts, se pregunta de la misma forma, y solo se ejecuta en un proceso propio que el sistema mantiene apartado del resto de este equipo. Donde Shellglow dispone de ese proceso, tus propios scripts también se ejecutan en él. En un sistema donde Shellglow no tiene ese proceso, un script importado no se ejecuta, y así lo indica.

@index: permisos de scripts; permitir un script; Permitir una vez; Permitir siempre esta versión; No permitir; qué pueden hacer los scripts; preguntas de scripts; seguridad de scripts; script importado; contraseñas y scripts

## Importar y exportar {#scripts-share}

Pulsa **Importar** y elige un archivo .lua. Shellglow lo copia a tus scripts, lo marca como **Importado** y lo abre para que lo leas. Nada de él se ejecuta. Si ya tienes un script con ese nombre, Shellglow lo pregunta; **Conservar ambos** da al nuevo otro nombre.

**Exportar** guarda una copia de un script donde elijas. La copia es solo el texto del script y nada más: ni respuestas, ni permisos, ni salida.

Un script es texto, de hasta 1 MiB. Un archivo que no es texto se rechaza.

@index: importar un script; exportar un script; compartir un script; Conservar ambos; Importado

## Ajustes y tu organización {#scripts-rules}

**Ajustes**, **Scripts** guarda cuánto tiempo puede ejecutarse un script, cuánto puede usar y qué se conserva de las ejecuciones terminadas. Consulta [Ajustes de scripts](#settings-scripting).

Tu organización puede desactivar los scripts, o partes de ellos: crear otros nuevos, modificarlos, importar, exportar, ejecutar comandos en servidores o acceder a archivos. También puede exigir que los scripts estén firmados. Lo que está desactivado lo indica donde lo usarías. Consulta [Directivas de la organización](#policies).

@index: ajustes de scripts; scripts desactivados; scripts firmados; límites de scripts
