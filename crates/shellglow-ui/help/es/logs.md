# Registros de sesión {#logs}

Un registro de sesión es un archivo con lo que apareció en pantalla en una terminal: las respuestas de los comandos, los prompts, los mensajes. Es útil cuando necesitas revisar lo que dijo un servidor, o enseñarle a alguien lo que ocurrió.

Lo que escribes nunca se graba como tal, así que las contraseñas que escribes en un prompt no acaban en el registro. Solo se guarda lo que el servidor envía de vuelta a la pantalla.

La página **Registros**, que en la parte superior se llama **Registros de sesión**, enumera todos los registros con el nombre de su sesión y la fecha en que empezó, del más reciente al más antiguo. Haz clic en un registro para leerlo en el panel de la derecha.

Desde aquí puedes:

- grabar una sesión: consulta [Grabar una sesión](#logs-record);
- buscar en todos los registros a la vez: consulta [Leer y encontrar](#logs-find);
- evitar que un registro se elimine: consulta [Conservar un registro para siempre](#logs-keep);
- eliminar registros y elegir cuánto tiempo se conservan: consulta [Quitar registros](#logs-remove) y [Cuánto tiempo se conservan los registros](#logs-retention).

@index: registros de sesión; registros; salida de la terminal; grabación; página Registros

## Grabar una sesión {#logs-record}

Hay tres formas de grabar la salida de una terminal.

- **Ahora, para una pestaña.** Pulsa **Grabar la salida** en la barra situada encima de la terminal. Aparece el mensaje **Grabando esta sesión** y una pequeña marca roja en la esquina superior derecha de la terminal. Pulsa el botón otra vez para detener: **Grabación detenida**.
- **Siempre, para un host.** Activa **Grabar la salida** en los ajustes del host. Cada sesión con ese host se graba desde el principio. Consulta [Añadir un host](#hosts-add).
- **Siempre, para todas las terminales.** Activa **Registrar la salida de la terminal** en [Ajustes](#settings).

Cada grabación es un archivo nuevo, con nombre según la fecha, la hora y la sesión. Los registros se guardan en la carpeta de datos de Shellglow, a menos que elijas otra en **Carpeta de registros de terminal**. Con **Marcas de tiempo en los registros de terminal** activado (lo está al principio), cada línea empieza con la hora en que apareció.

Si el espacio para registros se llena y no se puede borrar nada más, la grabación se detiene sola. Consulta [Cuánto tiempo se conservan los registros](#logs-retention).

@index: grabar la salida; empezar a grabar; registrar la salida de la terminal; carpeta de registros; marcas de tiempo; marca roja

## Leer y encontrar {#logs-find}

Haz clic en un registro de la lista para leerlo a la derecha. Los colores y otros códigos de pantalla se quitan, así que ves texto sin formato. En un registro muy largo se muestra la última parte, porque normalmente es lo que quieres ver.

Para buscar, escribe en **Buscar en todos los registros**, en la parte superior de la página. A partir de dos letras, Shellglow revisa todos los registros y muestra cada línea que coincide a la derecha con este formato:

nombre de la sesión, número de línea: la propia línea

La lista de la izquierda se reduce a los registros que contienen tu texto. No importan las mayúsculas ni las minúsculas. Se muestran hasta 200 líneas coincidentes; escribe más palabras para afinar la búsqueda. Vacía el cuadro de búsqueda para volver a ver todos los registros.

También puedes leer los archivos de registro con cualquier editor de texto: son archivos de texto normales en la carpeta de registros.

@index: buscar registros; encontrar en registros; Buscar en todos los registros; leer registro; texto del registro

## Conservar un registro para siempre {#logs-keep}

Los registros se eliminan al cabo de un tiempo (consulta [Cuánto tiempo se conservan los registros](#logs-retention)). Para conservar uno importante, pulsa **Conservar para siempre**, la estrella que aparece junto a él. La estrella se ilumina, y el icono del registro en la lista también pasa a ser una estrella.

Un registro marcado así nunca se elimina por su antigüedad, ni se elimina para liberar espacio cuando el espacio para registros está lleno. Aun así, tú puedes borrarlo.

Pulsa la estrella otra vez para desmarcarlo. A partir de entonces vuelve a seguir las reglas habituales.

@index: conservar para siempre; marcar registro; estrella; proteger registro

## Quitar registros {#logs-remove}

Para eliminar un registro, pulsa **Quitar** junto a él. Shellglow pregunta **¿Eliminar … para siempre?** con el nombre del registro, y te recuerda que esto no se puede deshacer. Pulsa **Eliminar** para confirmar: el archivo se borra del disco y el registro desaparece de la lista.

Tu organización puede exigir que los registros se conserven durante un número mínimo de días. Un registro más reciente que eso no se puede eliminar, ni por ti ni por nadie, y Shellglow lo indica si lo intentas. Consulta [Normas de tu organización](#policies).

@index: quitar registro; eliminar registro; no se puede eliminar un registro; días mínimos

## Cuánto tiempo se conservan los registros {#logs-retention}

Shellglow ordena los registros cada vez que se inicia, según estos ajustes de [Ajustes](#settings):

- **Eliminar registros tras (días)**: los registros más antiguos que esto se eliminan. Al principio son 90 días; 0 los conserva para siempre.
- **Conservar los registros al menos (días)**: los registros más recientes que esto nunca se eliminan, ni a mano, ni por antigüedad, ni para liberar espacio. Al principio es 0, lo que significa que se pueden eliminar en cualquier momento.
- **Espacio para todos los registros (MB)**: cuánto pueden ocupar en total todos los registros. Al principio son 2048 MB; 0 significa sin límite.
- **Cuando se llene el espacio**: **Eliminar los registros más antiguos** (la primera opción) libera espacio quitando los más antiguos; **Dejar de registrar** detiene la grabación en su lugar.

Algunos registros siempre se conservan:

- los registros marcados como **Conservar para siempre**;
- el registro más reciente de cada host, que nunca se elimina por su antigüedad.

Si no se puede liberar espacio, la grabación se detiene hasta que borres algunos registros o les des más espacio.

@index: retención; eliminar registros tras; conservar registros al menos; espacio para registros; limpieza de registros; 90 días
