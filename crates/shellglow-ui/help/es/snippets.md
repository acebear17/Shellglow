# Fragmentos y macros {#snippets}

Un fragmento es un script que usas a menudo, guardado una sola vez para que nunca tengas que volver a escribirlo. Una macro es una grabación de lo que escribiste en un terminal, y Shellglow puede volver a escribirlo por ti. Ambos están en la página **Fragmentos**, que abres desde la barra de la izquierda.

La lista muestra tus fragmentos, ordenados por paquete y después por nombre, con la primera línea de cada script debajo. Las macros aparecen debajo de ellos, bajo **Macros**. Escribe en **Buscar**, arriba, para acotar la lista: mira los nombres, los paquetes y el texto de los scripts.

Cada fragmento tiene tres botones a su derecha:

- **Ejecutar en esta terminal** lo escribe en el terminal que estás usando.
- **Ejecutar en los hosts elegidos** lo ejecuta en los hosts marcados en **Ejecutar en**.
- **Quitar** lo elimina. Un mensaje ofrece deshacerlo durante unos instantes.

Tu organización puede desactivar los fragmentos o las macros. Si lo ha hecho, ejecutarlos se rechaza con un mensaje que lo indica. Consulta [Reglas de tu organización](#policies).

@index: fragmentos; scripts; comandos guardados; macros; página de fragmentos; buscar fragmentos

## Escribir un fragmento {#snippets-write}

Pulsa **Nuevo fragmento** en la parte superior de la página **Fragmentos**. Se abre un cuadro con tres campos:

- **Nombre**: cómo se llama el fragmento en la lista. Si lo dejas vacío, Shellglow usa el inicio de la primera línea del script.
- **Paquete**: un grupo opcional, como Servidores web o Copias de seguridad. Los fragmentos del mismo paquete aparecen juntos, y la lista los muestra como paquete / nombre.
- **Script**: los propios comandos, uno por línea, exactamente como los escribirías.

Pulsa **Guardar** (o Intro en el campo de nombre) para conservarlo. Un fragmento con el script vacío no se guarda.

Para cambiarlo más tarde, haz clic en su nombre en la lista. Se abre el mismo cuadro, ahora llamado **Editar fragmento**.

Un script puede contener variables que rellenas cada vez que se ejecuta, como el nombre de un servicio o de una carpeta, y algunas que Shellglow rellena por sí solo, como la dirección del servidor. Consulta [Variables](#snippets-blanks).

@index: nuevo fragmento; editar fragmento; paquete; script; nombre del fragmento

## Variables {#snippets-blanks}

Una variable es una palabra entre dobles llaves, como {{service}}. Cada vez que se ejecuta el fragmento, Shellglow la pide en un cuadro pequeño, una variable cada vez, y pone tu respuesta en su lugar.

Por ejemplo, el script

sudo systemctl restart {{service}}

pide **service**; escribe nginx y el comando que se ejecuta es sudo systemctl restart nginx.

Algunas cosas más que pueden hacer las variables:

- **Una respuesta sugerida.** Escribe {{folder:/tmp}} y el cuadro aparece con /tmp ya rellenado. Puedes dejarlo o escribir otra cosa.
- **La misma variable dos veces.** Si {{file}} aparece en varios sitios, se pregunta una sola vez y cada sitio recibe la misma respuesta.
- **Texto que solo parece una variable.** Las llaves que no contienen un nombre simple, como {{.Names}}, que usan algunos programas, se dejan exactamente como están. Para conservar un {{ real en el script, escribe una barra invertida delante.

Lo que escribes se introduce tal cual, así que una respuesta puede ser varios parámetros o una ruta con comodín; pon comillas en el script alrededor de una variable cuya respuesta deba seguir siendo una sola palabra. Un programa de IA nunca las rellena.

Si cierras el cuadro sin responder, el fragmento no se ejecuta.

@index: variables; marcadores; llaves; valor por defecto

### Variables que rellena Shellglow {#snippets-built-in}

Estas cinco nunca se piden. Shellglow las rellena con los datos del servidor en el que se ejecuta el fragmento:

- {{host}}: el nombre del host, tal como se guardó en Shellglow.
- {{address}}: la dirección del servidor, tal como Shellglow se conectó a él.
- {{user}}: el nombre de usuario con el que se ha iniciado sesión.
- {{hostname}}: el nombre de host del propio servidor, que puede ser distinto del nombre guardado.
- {{uptime}}: cuánto tiempo lleva encendido el servidor, como up 3 days, 4 hours.

Por ejemplo, echo {{user}} on {{host}}, up for {{uptime}} se ejecuta en cada servidor con sus propios valores.

Shellglow no pega los valores en tu script. Empieza la línea con las variables que usa el script, como SG_HOST=web-1; y pone la variable donde escribiste {{host}} (y del mismo modo SG_ADDRESS, SG_USER, SG_HOSTNAME y SG_UPTIME), escrita para encajar con las comillas que la rodean: "$SG_HOST" fuera de comillas, ${SG_HOST} dentro de comillas dobles o de un here-document, y '"$SG_HOST"' dentro de comillas simples, que las cierra, lee la variable y las vuelve a abrir. Así el valor se pasa tal cual y nunca se ejecuta como comando en tu script. Las tres primeras ya las conoce Shellglow. Las dos últimas solo las conoce el servidor: Shellglow se las pide a la shell del servidor, con un comando sencillo como $(hostname), cuando se ejecuta el fragmento. Cuando Shellglow no conoce el usuario, la shell del servidor se lo pide de la misma forma. Cuando no conoce la dirección, la shell del servidor da la dirección desde la que llega a otras redes (ip route, en Linux), si no su primera dirección (hostname -I, también solo en Linux), o su nombre de host si no hay ninguna.

Shellglow solo introduce un nombre, una dirección o un usuario guardados que estén formados por letras y dígitos sin acentos y por los signos . _ : @ - (sin empezar por -), y % solo en una dirección IPv6 como fe80::1%eth0. Cualquier otra cosa se rechaza, esté donde esté la variable en el script, porque un programa al que el script se la pase (eval, ssh, sh -c, awk, sudo bash <<EOF y muchos más) podría volver a leerla como código. El mensaje lo indica: cambia el nombre del host, o escribe el valor directamente en el fragmento. Por ejemplo, con un host guardado como web 1, echo {{host}} se rechaza, y con web-1 se ejecuta. Lo que lee el propio servidor ({{hostname}}, {{uptime}}, y una dirección o un usuario que Shellglow no conoce) se permite en cualquier sitio. Un here-document cuya palabra de fin va entre comillas (<<'EOF') no rellena nada, así que una variable ahí también se rechaza; lo mismo ocurre con una variable después de un case dentro de $(…) o de un subshell, o después de comillas o de un comando dentro de $((…)), donde Shellglow no puede distinguir las comillas.

Estas variables necesitan una shell POSIX en el servidor: sh, bash o zsh, como en casi todos los servidores Linux o Unix. fish, csh y PowerShell no las entienden, y en un servidor que Shellglow sabe que ejecuta Windows el fragmento se rechaza con un mensaje. Shellglow averigua el sistema de un servidor la primera vez que se conecta, y reconoce Windows por la forma en que responden su símbolo del sistema o PowerShell. Son variables de shell normales, no exportadas, así que una shell que inicie tu script (sudo sh -c, bash script.sh) no las ve; el texto que le pases en la línea de comandos, como sudo sh -c 'echo {{host}}', sí recibe el valor.

Cuando un programa de IA ejecuta un fragmento, estas cinco se rellenan de la misma forma, con una diferencia: la línea se escribe antes de que se te pregunte y antes de cualquier conexión, así que {{address}} es la dirección guardada y {{user}} se lee en el servidor, como el usuario con el que inicia sesión Shellglow. Como la línea establece variables, Shellglow te pregunta antes de ejecutarla, salvo que hayas permitido otra cosa. Un fragmento que pide otras variables solo puedes ejecutarlo tú: un programa de IA que lo intente recibe un aviso, y no se ejecuta nada.

En el editor de fragmentos, debajo de **Script**, cada una de las cinco aparece con lo que contiene: pulsa una para añadirla al final del script.

@index: variables integradas; host; dirección; usuario; nombre de host; tiempo de actividad; nombre del servidor; dirección del servidor

## Ejecutar un fragmento en un terminal {#snippets-here}

Para usar un fragmento en el terminal que tienes delante:

1. Haz clic en la pestaña del terminal que quieres usar, para que sea la activa.
2. Abre la página **Fragmentos**.
3. Pulsa **Ejecutar en esta terminal** junto al fragmento.
4. Responde a las variables que pida.

Shellglow vuelve al terminal y escribe allí el script, seguido de Intro, igual que si lo hubieras escrito tú. Un script de varias líneas se escribe línea a línea.

Si no hay ningún terminal abierto, verás **Elige algo primero**. Abre primero una sesión: consulta [Terminal](#terminal).

Como el script se escribe en la sesión, se ejecuta con lo que esté haciendo el terminal en ese momento. Asegúrate de que el terminal esté en un indicador de comandos y no en medio de otro programa.

@index: ejecutar en este terminal; insertar fragmento; escribir fragmento; terminal activo

## Ejecutar un fragmento al conectar un host {#snippets-start}

Elige el fragmento en los ajustes del host, en **Terminal**, **Ejecutar al conectar**. Shellglow lo escribe una vez que el servidor está listo, cada vez que se conecta el host, también cuando vuelve a conectarse tras perder la línea.

Se rellena igual que cuando lo ejecutas tú. Pero no hay nadie para responder: una variable con una respuesta sugerida, como {{folder:/tmp}}, recibe esa respuesta, y un fragmento con una variable que no tiene respuesta no se ejecuta. Los ajustes del host lo indican al elegirlo, y un mensaje indica qué pide cuando el host se conecta.

Shellglow también te avisa cuando el fragmento se eliminó después, o cuando tu organización desactivó los fragmentos. El host se conecta igualmente.

@index: ejecutar al conectar; fragmento de inicio; comando de inicio; script de inicio de sesión

## Ejecutar un fragmento en varios hosts {#snippets-hosts}

Puedes ejecutar un fragmento en muchos servidores a la vez, revisar la ejecución antes de que empiece y seguir lo que hace cada servidor.

#### Elegir los hosts

El panel **Ejecutar en** a la derecha de la página **Fragmentos** muestra tus hosts SSH guardados: primero los favoritos, después por nombre, teniendo en cuenta los números (web-2 antes que web-10). Marca los hosts que quieras.

- **Buscar hosts** acota la lista por nombre, dirección, grupo o etiqueta. Solo cambia lo que ves: los hosts que marcaste siguen marcados, y la línea bajo la búsqueda indica cuántos están elegidos.
- **Seleccionar todo** marca todos los hosts. Mientras buscas, cambia a **Seleccionar todos los coincidentes** o **Deseleccionar todos los coincidentes**, y solo afecta a los hosts visibles.
- **Borrar selección** desmarca todos los hosts, estén visibles o no.

Con el teclado: Tab llega a la lista, las flechas, Inicio, Fin, Re Pág y Av Pág se mueven por ella, Espacio o Intro marcan un host, y Ctrl+A marca todos los visibles.

#### Revisar la ejecución

Pulsa **Ejecutar en los hosts elegidos** junto al fragmento y responde a las variables que pida. Shellglow muestra entonces lo que va a ocurrir: el nombre del fragmento, cuántos hosts y cuáles son, sus grupos, el script y tus respuestas (una respuesta cuya variable tiene nombre de contraseña o de token se oculta). También indica qué hosts elegidos se dejan fuera y por qué, cuáles no respondieron en la última comprobación, y avisa cuando el script tiene comandos que pueden borrar o sobrescribir cosas. No se ejecuta nada hasta que pulsas **Ejecutar en … hosts**. Lo que busques o marques después no cambia una ejecución que ya has revisado. Pulsa **Cancelar** o Esc para salir sin ejecutar.

#### Seguir la ejecución

El panel de la derecha muestra cuántos hosts han terminado, han tenido éxito, han fallado, se han detenido, están en ejecución o esperan, y cuánto tiempo ha pasado. Diez hosts se ejecutan a la vez; los demás esperan su turno. Cada host muestra su estado con palabras, como **Conectando**, **Correcto**, **Fallido, código de salida 3**, **Tiempo agotado** o **Resultado desconocido**, y al elegir uno se muestra lo que imprimió. **Solo lo que falló** oculta el resto. Una ejecución se realiza cada vez.

El script se ejecuta por su cuenta, sin ventana de terminal, así que no puede responder a preguntas como una solicitud de contraseña de sudo. Un host cuyo script tarda más de dos minutos se indica como tiempo agotado. Un host que se eliminó, o cuya dirección o inicio de sesión cambió después de revisar la ejecución, se deja fuera.

#### Detener

**Detener** termina toda la ejecución: los hosts que esperan nunca empiezan, y Shellglow pide a cada uno de los que están en marcha que termine su script. **Detener este host** hace lo mismo solo para el host elegido. Detener no puede deshacer lo que un servidor ya ha hecho. Cuando un servidor no confirma que el script terminó, el host aparece como **Detenido aquí, puede seguir ejecutándose allí**: compruébalo antes de volver a ejecutar el script. Los terminales que tengas abiertos en esos hosts no se tocan.

#### Cuando termina

**Reintentar los fallidos** y **Reintentar este host** abren la misma revisión solo para los hosts que fallaron, y te avisan cuando el script ya había empezado en algún sitio. **Copiar resultados** pone el estado y la salida de cada host en el portapapeles, sin el script ni tus respuestas. **Cerrar resultados** vuelve a los hosts; **Mostrar la ejecución** devuelve los resultados.

Los hosts que necesitan contraseña la piden como cuando te conectas. Consulta [Hosts](#hosts).

@index: ejecutar en los hosts elegidos; varios servidores; muchos hosts; Ejecutar en; resultados por host; detener una ejecución; reintentar hosts fallidos; seleccionar todos los hosts

## Grabar y reproducir macros {#snippets-macros}

Una macro recuerda lo que escribiste en un terminal para que Shellglow pueda volver a escribirlo más tarde.

#### Grabar

1. En un terminal, pulsa el botón **Grabar una macro** de la barra situada encima del terminal. Permanece resaltado mientras graba.
2. Escribe tus comandos como de costumbre.
3. Pulsa de nuevo **Grabar una macro** para parar. Un mensaje dice **Macro guardada como** seguido de su nombre.

El nombre es el primer comando que escribiste (acortado si es largo). Cada línea hasta Intro se convierte en un paso, y las pausas de más de un segundo se guardan como esperas (como máximo 30 segundos cada una). Tras una tecla que puede terminar un programa, como **Ctrl+C**, también se guarda una pausa más corta. Las letras que borraste con Retroceso no se incluyen.

Las contraseñas nunca se graban: se descarta todo lo que se escribe mientras el terminal oculta lo que escribes, o que no apareció en pantalla.

#### Reproducir

Las macros aparecen en la página **Fragmentos**, bajo **Macros**. Abre el terminal que quieras usar y luego pulsa **Reproducir** junto a la macro. Shellglow vuelve al terminal y escribe allí los pasos. Cerrar la pestaña lo detiene.

#### Cambiar

Haz clic en una macro para cambiarle el nombre o modificar sus pasos. Mientras la editas, no se reproduce nada.

- **Escribir** escribe texto. Las teclas se escriben como `<Enter>`, `<Tab>`, `<Esc>`, `<Up>` o `<Ctrl+C>`; termina un comando con `<Enter>`. Para escribir esa misma palabra, escribe su `<` como `<lt>`.
- **Esperar** hace una pausa de un número de segundos.
- **Esperar texto** hace una pausa hasta que el texto aparece en el terminal. Si no aparece a tiempo, la macro se detiene ahí.
- **Reproducir una macro** reproduce otra macro, y luego continúa.

`${HOST}`, `${USER}` y `${DATE}` representan la dirección del host, su usuario y la fecha de hoy. Escribe `$${HOST}` para escribir `${HOST}` tal cual.

Las flechas cambian el orden de los pasos. No escribas contraseñas en una macro: se guardarían y se escribirían tal cual. Si inicias una macro con `--run-macro`, usa su nuevo nombre después de cambiarlo.

Tu organización puede desactivar las macros. Aun así puedes cambiarles el nombre, modificarlas y eliminarlas, pero no grabarlas ni reproducirlas.

Pulsa **Quitar** para eliminar una macro; un mensaje ofrece deshacerlo.

@index: macros; grabar una macro; reproducir macro; editar una macro; cambiar el nombre de una macro; grabar pulsaciones; repetir la escritura
