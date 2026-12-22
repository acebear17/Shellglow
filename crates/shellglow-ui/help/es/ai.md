# Acceso de IA {#ai}

El acceso de IA permite que un programa de IA, como Claude Code, Claude Desktop, Codex, Cursor o VS Code, trabaje con tus hosts a través de Shellglow. Está desactivado hasta que lo actives, y tú mantienes el control: no se permite nada hasta que des una regla, y puedes detenerlo todo de una vez.

Abre la página **Acceso de IA** desde la barra de la izquierda. Cuando está activado, la barra muestra **Acceso de IA: activado**, con el número de preguntas que esperan tu respuesta.

#### Lo que puede hacer un programa de IA

Con tu permiso, un programa de IA puede:

- listar tus hosts y las sesiones abiertas, y leer lo que muestra un terminal;
- ejecutar un comando, escribir en una sesión o ejecutar un fragmento;
- abrir y cerrar sesiones, e iniciar o detener redirecciones de puertos;
- listar, leer, escribir, enviar, descargar y eliminar archivos en un host.

Estas acciones son de tres tipos: herramientas que solo miran, herramientas que actúan (comandos, escritura, sesiones, redirecciones) y herramientas que mueven o eliminan archivos. Una pestaña que ha usado un programa de IA se marca con **Usado por** y el nombre del programa.

#### Tres cosas que tú configuras

Tres cosas están separadas entre sí, y ninguna cambia a otra:

- Las [reglas](#ai-rules) dicen lo que puede hacer un programa de IA: en qué hosts, con qué herramientas, qué comandos y qué archivos.
- Un [perfil](#ai-profile) dice con qué frecuencia se te pregunta dentro de esas reglas. Nunca permite nada que las reglas no permitan.
- [Dónde trabajan los programas de IA](#ai-where) dice lo que ves de ello: una pestaña que puedes seguir, o solo el registro.

El programa de IA planifica lo que va a hacer. Shellglow decide si cada paso puede ocurrir, te pregunta cuando debe hacerlo y lo anota. Esto no es AI Assist, que solo sugiere lo que hay que escribir: consulta [AI Assist](#settings-assist).

#### Lo que nunca puede hacer

- Leer tus contraseñas, claves o cualquier cosa de la [bóveda](#vault). Una llamada que nombra un secreto guardado se rechaza, y tras la tercera de esas llamadas el acceso de IA se desactiva solo.
- Leer claves privadas, almacenes de contraseñas y secretos del sistema de un host: **Las claves privadas, los almacenes de contraseñas y los secretos del sistema siempre se rechazan.**
- Hacer nada mientras Shellglow está bloqueado.

Activa el acceso de IA con **Activar** en la parte superior de la página, y luego [conecta un programa](#ai-connect) y [dale reglas](#ai-rules).

@index: acceso de IA; programas de IA; MCP; asistentes; qué puede hacer la IA; Claude; Activar; tres cosas que configuras

## Conectar un programa de IA {#ai-connect}

1. En la página **Acceso de IA**, pulsa **Añadir un programa de IA**.
2. En **Encontrados en este equipo**, pulsa **Conectar** junto al programa. Shellglow se escribe a sí mismo en los ajustes de ese programa.
3. Deja que el programa cargue Shellglow, tal como Shellglow te indica.

Lo que necesita cada programa antes de cargar Shellglow:

- **Claude Desktop** y **LM Studio** deben reiniciarse: ciérralos del todo y vuelve a abrirlos. Cerrar la ventana no basta en los programas que se quedan en la bandeja del sistema, como Claude Desktop: ciérralo también desde la bandeja. En macOS, eso está en la barra de menús.
- **Cursor**, **Windsurf** y **VS Code** necesitan que se recargue su ventana (en VS Code, el comando **Desarrollador: Recargar ventana**), o que se cierren y vuelvan a abrir.
- **Claude Code**, **Codex** y **Gemini CLI** necesitan una sesión nueva: una que ya esté en marcha no ve Shellglow.

Shellglow encuentra Claude Code, Claude Desktop, Codex, Cursor, Gemini CLI, LM Studio, VS Code y Windsurf. Para cualquier otro programa, usa **Otro programa**: **Copiar comando** copia el comando que debe ejecutar, para pegarlo en los ajustes de ese programa.

Los programas que has conectado aparecen en **Programas de IA**, cada uno con el punto en que está:

- **Configurado, pero aún no conectado**: Shellglow está en sus ajustes, pero no ha llegado desde que se inició Shellglow. Reinicia el programa, recarga su ventana o inicia una sesión nueva, según indique la fila.
- **Conectado**: ha llegado y puede usar Shellglow.

La página se actualiza mientras está abierta: un programa que llega muestra **Conectado** al momento, y las entradas nuevas aparecen en el **Registro de auditoría de IA**, sin que tengas que salir de la página y volver.

Claude Code, Codex y Gemini CLI se encuentran por su carpeta de ajustes o por el propio programa: en el PATH, donde npm y tus instalaciones colocan los programas, o (Codex) dentro de la aplicación Codex de Microsoft Store. AI Assist los encuentra del mismo modo.

**Desconectar** quita Shellglow de los ajustes de ese programa; su clave antigua ya no abre nada.

Conectar un programa que ya está conectado le da una clave nueva. Si cancelas esto mientras se hace, el programa sigue conectado, pero con la clave nueva: Shellglow dice **Sigue conectado, con una clave nueva**.

#### Una clave para cada programa

**Cada programa tiene una clave propia, para que pueda tener reglas propias.** Shellglow guarda solo una huella de la clave. Un programa configurado a mano, sin clave, solo recibe las reglas hechas para **Todos los programas de IA**.

Solo los programas que se ejecutan con tu usuario en este equipo pueden llegar a Shellglow: las demás cuentas del mismo equipo son rechazadas por el propio sistema, en Windows, Linux y macOS.

Los asistentes que usas en un navegador web se conectan de otra forma: consulta [Asistentes en la web](#ai-web).

@index: conectar un programa de IA; Añadir un programa de IA; Claude Code; Claude Desktop; Cursor; VS Code; Codex; Desconectar

## Preguntas de aprobación {#ai-approvals}

Cuando un programa de IA quiere hacer algo que tus reglas dicen que hay que consultar, aparece una pregunta en **Esperando tu respuesta**, en la página **Acceso de IA**. Si estás en otra página, un aviso lo muestra allí, con **Abrir acceso de IA**. Si Shellglow no está en primer plano, el sistema muestra una notificación (desactívala con **Avisarme cuando un programa de IA esté esperando**, en **Ajustes**, **Acceso de IA**). La notificación nombra el programa de IA, por el nombre con que Shellglow lo conoce a partir de su clave (nunca un nombre que el propio programa se dé; **Un programa de IA** cuando Shellglow no puede saberlo), y el host, tal como está guardado en Shellglow, pero nunca lo que quiere ejecutar. Nunca responde por ti: solo trae Shellglow al frente.

Cada pregunta indica quién pide y dónde (por ejemplo, **Claude Code quiere hacer esto en web-1**), por qué se pregunta, y muestra el comando completo, por largo que sea. Quién pide es el nombre con que Shellglow conoce el programa por su clave; si el programa se llama de otra forma, eso también aparece, como en **Claude Code (dice: …)**, y el registro de actividad lo escribe entre comillas, como en Claude Code ("…"), recortado a 64 caracteres. Cuando el host ya no está guardado, no se nombra ningún host. Léela y luego:

- **No** lo rechaza.
- **Permitir una vez** lo permite solo esta vez.
- **Permitir siempre**, que solo se ofrece para un comando completo en un host guardado, permite **este comando exacto, en este host, desde este programa, a partir de ahora**. Un comando que difiere en un solo carácter vuelve a preguntarse.

Cuando cambia la lista de preguntas, los botones esperan un momento antes de poder pulsarse, para que no permitas algo por error.

La frecuencia con que llegan las preguntas depende del [perfil](#ai-profile). Una pregunta también puede pedir dónde debe mostrarse un comando: consulta [Dónde trabajan los programas de IA](#ai-where).

#### Siempre permitido

Los comandos que permitiste para siempre aparecen en **Permitido siempre**, en la misma página, cada uno con **Retirar**.

Las preguntas de más de 16 KB o 400 líneas se rechazan sin preguntar, porque nadie puede revisarlas.

@index: aprobación; Esperando tu respuesta; Permitir una vez; Permitir siempre; Permitido siempre; Retirar; notificación; preguntas

## Reglas {#ai-rules}

Las reglas dicen lo que pueden hacer los programas de IA. Están en la página **Acceso de IA**, en **Lo que pueden hacer los programas de IA**. Hasta que haya una, no se comparte nada.

Para añadir una regla, elige:

- **Dónde**: **Todos los hosts**, un grupo (y los grupos que hay dentro) o un host.
- **Cuánto**: **Solo ver** (no se cambia nada), **Preguntarme cada vez** (cada cambio se consulta), **Preguntar una vez por sesión** (se pregunta una vez, y después el mismo programa puede usar la misma herramienta en ese host hasta que se cierre su sesión o Shellglow se cierre) o **Permitir**.
- **Para**: **Todos los programas de IA**, o un programa concreto.

Luego pulsa **Añadir**. Quita una regla con su botón de papelera.

Gana la regla más cercana: la regla de un host va antes que la de su grupo, y la de un grupo antes que la de **Todos los hosts**. En el mismo lugar, una regla para un programa va antes que una para todos los programas. Algunas cosas siempre se consultan, sea cual sea la regla: los programas iniciados desde fuera de las carpetas del sistema, y los comandos que leen carpetas enteras.

#### Límites en Ajustes

**Ajustes**, **Acceso de IA** contiene límites que se aplican a todas las reglas:

- **Máximo permiso de IA**: lo máximo que puede dar cualquier regla. Empieza en **Preguntar cada vez**, así que una regla configurada en **Permitir** se sigue consultando hasta que subas este límite.
- **Programas de IA permitidos**, **Hosts a los que la IA puede acceder**, **Herramientas de IA permitidas** y **Tipos de herramientas de IA permitidos**. Un programa que tu organización deja fuera no se ofrece en **Añadir un programa de IA**, y sus llamadas se rechazan.
- **Comandos que la IA nunca puede ejecutar**: un asterisco representa cualquier texto. Un comando se comprueba completo y pieza a pieza, para que no pueda ocultarse dentro de otro.
- **Carpetas de este equipo desde las que la IA puede enviar y a las que puede descargar**: vacío significa ninguna.
- **Desactivar el acceso de la IA tras (minutos)**: el acceso de IA se desactiva solo pasado este tiempo.

Tu organización solo puede hacer estos límites más estrictos.

Lo que hace un programa sin que se lo pidas tiene límites propios: consulta [Límites y pausa](#ai-limits).

@index: reglas; Lo que pueden hacer los programas de IA; Solo ver; Preguntar cada vez; Preguntar una vez por sesión; Máximo permiso de IA; Comandos que la IA nunca puede ejecutar; caducidad

## Perfiles: con qué frecuencia se te pregunta {#ai-profile}

Un perfil dice con qué frecuencia te pregunta Shellglow antes de que un programa de IA cambie algo. Funciona dentro de tus reglas: nunca da a un programa un host, una herramienta, un comando o un archivo que tus reglas no le den. Las herramientas que solo miran no se ven afectadas, y lo que siempre se rechaza o siempre se consulta sigue igual.

Elige el perfil en **Ajustes**, **Acceso de IA**, en **Cuánto actúan por su cuenta los programas de IA**:

- **Asistido**: revisas y apruebas las acciones antes de que la IA haga cambios. Se consulta cada cambio que permiten tus reglas. Un sí que diste antes no se vuelve a usar, ni **Permitir siempre** ni un sí para la sesión. Ambos se guardan, y vuelven a contar con otro perfil.
- **Semiautónomo**: la IA puede realizar acciones rutinarias aprobadas por su cuenta, y pregunta antes de nada que quede fuera de esos permisos. Los comandos que siempre permitiste y un sí dado para la sesión se vuelven a usar. Una regla configurada en **Permitir** cuenta como **Preguntar una vez por sesión**.
- **Totalmente autónomo**: la IA puede actuar por su cuenta dentro de tus permisos y de los límites de seguridad configurados. Las reglas cuentan tal como están escritas. Los [límites](#ai-limits) indican cuánto puede hacer un programa antes de pausarse.

Un ejemplo: Claude Code tiene una regla configurada en **Permitir** en web-01, y **Máximo permiso de IA** está en **Permitir**. Con **Asistido**, se consulta cada comando. Con **Semiautónomo**, se consulta el primer uso de una herramienta allí, y los siguientes en esa sesión no. Con **Totalmente autónomo**, no se consulta ninguno. Si **Máximo permiso de IA** se deja en **Preguntar cada vez**, la regla cuenta como **Preguntarme cada vez** con los tres perfiles.

Antes de elegir **Totalmente autónomo**, Shellglow te lo pregunta, y muestra qué se haría sin preguntar, qué seguiría consultándose, qué sigue rechazado y los límites. Cuando una regla tuya es para un solo host, grupo o programa, indica lo que el perfil supone allí. El primer perfil que eliges se consulta del mismo modo, sea cual sea.

La misma página resume, en **Permisos**, lo que cada programa de IA puede hacer en cada host. Mientras el acceso de IA está desactivado, ese resumen y la pregunta anterior siguen indicando lo que dan tus reglas, y dicen primero que está desactivado. Cuando **Hosts a los que la IA puede acceder** o **Programas de IA permitidos** nombra solo algunos, indican que las líneas solo cuentan para ellos.

#### El perfil que cuenta

Para un programa en un host, cuenta el perfil que elegiste, con tres excepciones:

- Una regla que alcanza ese host y programa puede nombrar un perfil propio. Entonces cuenta el menor de los dos, aunque una regla más cercana no nombre ninguno.
- Lo elevaste durante un tiempo (ver abajo).
- Tu organización puede fijar el perfil más alto. Nada lo supera.

Una terminal que mantiene un programa de IA indica al pie qué perfil cuenta allí. Lo mismo hace la pregunta antes de compartir una terminal con un programa.

#### Elevar un perfil durante un tiempo

**Elevar durante un tiempo…** da a un programa un perfil más alto en un host guardado, durante algunos minutos. El tiempo máximo es **Elevar un perfil durante como máximo (minutos)** en **Ajustes**, **Acceso de IA**: 15 minutos al principio, y nunca más de 60.

- Sigue sin dar nada que tus reglas no den, y nunca supera el perfil más alto de tu organización. Cuando tus reglas no dan al programa nada que cambiar en ese host, no hay nada que elevar, y Shellglow lo dice.
- Volver a elevar para el mismo programa y host sustituye a la elevación anterior.
- Termina sola cuando se acaba el tiempo. También termina cuando pulsas **Terminar ahora**, cuando Shellglow se bloquea, con **Detener todo ahora**, cuando el acceso de IA se desactiva o se activa, cuando el programa se desconecta o se vuelve a conectar con una clave nueva, cuando tus reglas ya no dan al programa nada que cambiar en ese host, cuando el host se elimina, y cuando Shellglow se cierra.
- **Terminar ahora** también detiene las llamadas que solo se hicieron posibles por ella.

Tu organización puede prohibir elevar.

#### Si usabas el acceso de IA antes

Si usabas el acceso de IA antes de que existieran los perfiles, no cambia nada por sí solo. Tus reglas cuentan como antes: sin perfil, sin límites, y los comandos se ejecutan sin que se vean (**Gestión de sesiones de IA** está en **En segundo plano**). Shellglow lo indica hasta que elijas un perfil. Una vez eliges un perfil, todo cuenta como para cualquier otro: el perfil, y los [límites](#ai-limits) con sus valores en **Ajustes**. Hasta entonces, un límite cuenta solo cuando tú mismo lo configuras. Lo que limita tu organización siempre cuenta. Elegir un perfil acaba con esto para siempre, así que Shellglow te pregunta antes de elegir el primero: puedes cambiar el perfil después, pero no volver a no tener ninguno.

Una cosa es igual para todos, también si usabas el acceso de IA antes: un programa de IA escribe en una terminal que abriste solo después de que la [compartas](#ai-share).

Si empiezas a usar el acceso de IA ahora, empiezas con **Asistido**, los límites en sus valores predeterminados, y los comandos se muestran en una pestaña.

@index: perfil; autonomía; Asistido; Semiautónomo; Totalmente autónomo; Cuánto actúan por su cuenta los programas de IA; Elevar durante un tiempo; Terminar ahora; preguntas con menos frecuencia

## Límites y pausa {#ai-limits}

Los límites acotan cuánto hace un programa de IA sin ti. Solo cuentan los cambios que no te pidieron confirmación: un cambio que aprobaste no se cuenta. Mirar nunca se cuenta, se limita ni se pausa.

Cada programa se cuenta por separado, mientras Shellglow se ejecuta. Los programas configurados a mano, sin clave, se cuentan juntos.

Los límites están en **Ajustes**, **Acceso de IA**, en **Límites**. Pulsa **Cambiar…** junto a **Límites para trabajar sin supervisión** para verlos y configurarlos:

- **Tiempo que un programa de IA puede trabajar por su cuenta (minutos)**: 15 al principio. Empieza con el primer cambio que no te pidieron confirmar. Cuando se acaba, el programa se pausa en su siguiente cambio de ese tipo.
- **Cambios que un programa de IA puede hacer en ese tiempo**: 50 al principio. Tras esa cantidad, el programa se pausa en su siguiente cambio.
- **Cambios que un programa de IA puede hacer en un minuto**: 20 al principio. Los que lleguen después se rechazan hasta que el minuto tenga sitio de nuevo. El programa no se pausa.
- **Cambios fallidos seguidos antes de pausar un programa de IA**: 3 al principio. Cuenta un cambio que no se pudo llevar a cabo. No cuenta un comando que se ejecutó e informó de un error. Tampoco cuenta un programa al que se le dijo que volviera a intentarlo en un momento, por ejemplo mientras su terminal todavía se está conectando: eso no gasta nada.
- **Hosts que un programa de IA puede modificar a la vez**: 1 al principio. Mientras modifica algo en tantos hosts, un cambio en otro host se rechaza. Para este límite, también cuentan los cambios que aprobaste. Una terminal de este equipo no está en ningún host: escribir en ella nunca se rechaza por este límite, y no ocupa el lugar de ningún host.

Tu organización solo puede hacer estos límites más estrictos.

#### Pausado

Un programa pausado no puede cambiar nada: cada cambio se rechaza antes de que te pregunten, y el programa recibe el motivo. Todavía puede mirar. Lo que ya inició en un servidor sigue ejecutándose allí.

Un programa se pausa cuando alcanza un límite, cuando pulsas **Pausar**, o cuando pulsas **Detener** para él en un host. Sigue pausado hasta que pulses **Reanudar**, también después de cerrar y volver a abrir Shellglow. **Reanudar** no es posible mientras el acceso de IA está desactivado o Shellglow está bloqueado.

Tras **Reanudar**, el siguiente cambio del programa se juzga según tus reglas en ese momento, y el tiempo y el contador empiezan desde cero. Los contadores también empiezan de nuevo al volver a abrir Shellglow; una pausa no termina de esa forma.

@index: límites; pausado; Pausar; Reanudar; tiempo que un programa de IA puede trabajar por su cuenta; cambios en un minuto; cambios fallidos; hosts a la vez

## Dónde trabajan los programas de IA {#ai-where}

**Gestión de sesiones de IA**, en **Ajustes**, **Acceso de IA**, pregunta **¿Dónde deben trabajar los agentes de IA?** Tu elección decide lo que ves cuando un programa de IA ejecuta un comando o un fragmento. No cambia lo que el programa puede hacer: cada comprobación se hace primero, dondequiera que se muestre el comando, y los límites cuentan igual.

- **En segundo plano**: no se abre ninguna pestaña. El comando está en [el registro](#ai-record).
- **Terminal dedicada** (la predeterminada): lo que imprime el comando aparece, según llega, en una pestaña con el nombre del host y del programa, como **web-01 · Claude Code**.
- **Preguntarme**: una pregunta indica dónde debe trabajar el comando, en una pestaña o en segundo plano. Cuando el comando se consulta de todos modos, es la misma pregunta. La respuesta puede guardarse para ese programa en ese host, y borrarse después en **Opciones de terminal de IA**, **Respuestas recordadas**, en la misma página. Una respuesta guardada solo cuenta mientras esté elegido **Preguntarme**. Se borra cuando el programa se desconecta o se elimina el host.

Tu organización puede quitar opciones, por ejemplo para que todos los comandos se muestren.

#### Una vista no es una terminal

La pestaña que muestra los comandos de un programa de IA es una vista. Muestra; no es una shell.

- No se puede escribir en ella, y no tiene indicador de comandos.
- Cada comando se ejecuta una vez, por sí solo, y el programa de IA recibe la misma respuesta que si no se mostrara nada: la salida, la salida de error y el código de salida. Nada pasa de un comando al siguiente.
- Muestra el texto y los colores que envió el servidor. Un título o similar que un comando inicia y nunca termina se corta al final de su línea, y el texto marcado como oculto se muestra, de modo que ninguno oculta lo que imprime el comando. Las líneas de Shellglow, que indican qué programa ejecuta qué y cómo terminó, aparecen más tenues y separadas. Un comando puede imprimir texto que se parezca a ellas: lo que realmente se ejecutó, y cómo terminó, está en [el registro](#ai-record).
- Lo que ves es lo que envió el servidor. En la copia del programa de IA, cualquier cosa que parezca un secreto se sustituye, como siempre.
- No se puede compartir ni tomar el control. Un programa de IA no la encuentra entre las sesiones abiertas.
- Un comando que debería mostrarse y no puede mostrarse no se ejecuta.

Con **Volver a usar la misma terminal de IA** activado, un programa mantiene una vista para cada host; puede tener ocho como máximo. Para un noveno host, la vista que lleva más tiempo inactiva se cierra para dejar sitio. Con **Mantener abiertas las vistas de IA después** desactivado, una vista se cierra cinco minutos después de que termine su último comando.

#### Una terminal propia del programa

Cuando un programa de IA abre una sesión, obtiene una terminal real en una pestaña propia, sea cual sea la opción anterior. Escribe en ella, y tú puedes verla y [tomar el control](#ai-step-in). Un programa puede tener ocho como máximo. Con **Volver a usar la misma terminal de IA** activado, obtiene la que ya tiene en ese host. Si los registros de sesión están activados, una terminal así se registra como cualquier otra: consulta [Registros de sesión](#logs).

Con **Preguntarme**, la pregunta sobre una sesión nueva también ofrece las terminales que tienes abiertas en ese host y que se pueden [compartir](#ai-share). Cada una se ofrece como **Compartir mi terminal “…” con él**: al elegirla, se comparte. El programa lee lo que muestra esa terminal, y solo él escribe en ella hasta que tomes el control. Dos terminales con el mismo nombre también indican en qué pestaña están. Una terminal elegida así nunca se guarda como respuesta.

Una pestaña nueva de un programa de IA se abre junto a la tuya, y el teclado se queda donde está, a menos que **Cambiar a una terminal nueva de IA al abrirse** esté activado.

@index: dónde trabajan los programas de IA; En segundo plano; Terminal dedicada; Preguntarme; vista; terminal de IA; ver un programa de IA; Mantener abiertas las vistas de IA después; Volver a usar la misma terminal de IA

## Quién escucha a una terminal {#ai-share}

Una terminal escucha a un solo lado a la vez: tú, o un programa de IA. Cuando un programa mantiene una terminal, su pestaña indica cuál.

Mientras un programa mantiene una terminal, lo que escribas, pegues o envíes allí no se envía, ni se guarda para enviarlo después. Esto vale también para fragmentos, macros, scripts y la escritura en varios paneles. Shellglow te lo indica y ofrece **Tomar el control**. Puedes seguir desplazándote, seleccionar, copiar y buscar. Lo que un host escribe por sí solo al conectarse (**Ejecutar al conectar** y **Macro al conectar**) se escribe igualmente, y el programa espera a que termine.

Un programa de IA solo escribe en una terminal que mantiene: una que abrió, o una que compartiste con él. No puede escribir en una terminal que otro programa mantiene, ni cerrarla. Solo cierra sin preguntar una terminal que él mismo abrió; cerrar una de las tuyas siempre se consulta, también si la compartiste con él.

#### Compartir una terminal

Para que un programa de IA escriba en una terminal que abriste, elige **Compartir con agente de IA…** en el menú de la pestaña, y confirma. Shellglow lo pregunta cada vez. Lo que el programa aún quisiera escribir allí se descarta: lo volverá a enviar.

Un programa también puede pedirlo. Cuando quiere escribir en una terminal tuya, la pregunta dice que un sí comparte la terminal con él, y muestra lo que quiere escribir. Su sí es **Compartir y escribir**. Esto se pregunta sea lo que sea lo que permitan tus reglas, y **Permitir siempre** no se ofrece.

Compartir da al programa solo esa terminal. Lo que escriba allí se sigue comprobando con tus reglas, línea a línea, y tus reglas deben permitir a ese programa escribir en ese host.

Una terminal no se puede compartir:

- mientras pide una contraseña;
- mientras hay abierto un programa a pantalla completa, como un editor;
- mientras hay algo que escribiste y que todavía no se ha enviado;
- mientras no está conectada, o solo muestra;
- mientras **Escribir en todos los paneles** está activado, en cualquier pestaña;
- mientras otro programa de IA la mantiene;
- cuando **Dejar que comparta mis terminales con programas de IA** está desactivado en **Ajustes**, **Acceso de IA**.

Para averiguarlo no se escribe nada en la terminal. Tras quitarte una terminal, el programa no puede volver a pedirla: compártela de nuevo desde el menú de la pestaña.

@index: compartir una terminal; Compartir con agente de IA; quién escucha a una terminal; un programa de IA mantiene una terminal; no se envía lo que escribes; Dejar que comparta mis terminales con programas de IA

## Pausar, tomar el control y detener {#ai-step-in}

Puedes intervenir en cualquier momento:

- **Pausar**: un programa, en todas partes. No cambia nada hasta que pulses **Reanudar**. Todavía puede mirar. Un programa se reconoce por su clave: uno que se conecta sin ella cuenta como programa configurado a mano, no se pausa con el primero, y solo recibe las reglas hechas para **Todos los programas de IA**.
- **Reanudar**: deja seguir a un programa pausado. Su siguiente cambio se juzga como cualquier otro. Un botón **Reanudar** que acaba de aparecer, donde hace un momento estaba **Pausar**, o en una lista que acaba de cambiar, no actúa con la primera pulsación: Shellglow lo indica, y lo pulsas otra vez. Consulta [Límites y pausa](#ai-limits).
- **Tomar el control**: una terminal. Vuelve a escucharte de inmediato. Las llamadas del programa sobre esa terminal se cancelan, con cualquier pregunta sobre ellas. El programa recupera la terminal solo cuando la compartas de nuevo.
- **Detener**: un programa en un host. Sus llamadas en ese host se cancelan, las terminales que mantiene allí vuelven a ser tuyas, y el programa queda pausado. En una terminal de este equipo, que no tiene host, **Detener** detiene el programa en todas partes.
- **Detener todo ahora**: todos los programas. Consulta [Detener todo](#ai-kill).

Dónde encontrarlos:

- Al pie de una terminal que mantiene un programa: **Pausar** o **Reanudar**, **Tomar el control** y **Detener**. En un panel estrecho están en el menú al final de esa línea, que además eleva el perfil del programa durante un tiempo o termina una elevación activa. Con un poco más de espacio, los botones están, pero no el nombre del perfil ni el tiempo restante; las tres barras siguen mostrando el perfil.
- En el menú de la pestaña: **Tomar el control**.
- En la paleta de comandos, para la terminal que está al frente.
- En la página **Acceso de IA**, en la lista de lo que está pasando: **Reanudar** junto a un programa pausado, **Pausar** junto al contador de cambios de un programa, **Tomar el control** junto a una terminal, **Terminar ahora** junto a un perfil elevado, y **Detener** junto a una llamada que ninguna pestaña muestra.

#### Lo que estas acciones no hacen

- Ninguna termina ni deshace lo que un servidor ya está ejecutando. Shellglow cierra su propia conexión con un comando que cancela; si el comando termina después depende del servidor.
- **Tomar el control** no escribe nada y deja intacto lo que se ejecuta en la terminal. Para terminar un programa que corre allí, termínalo tú, por ejemplo con **Ctrl+C**.
- Ninguna cambia tus reglas ni desconecta el programa.

#### Qué más devuelve las terminales

- **Se desactiva el acceso de IA**, por ti o porque ha estado activado durante todo el tiempo que permite tu organización: cada terminal que mantiene un programa vuelve a ser tuya. Los perfiles elevados y los síes de la sesión terminan.
- **Se desactiva Dejar que comparta mis terminales con programas de IA**: las terminales compartidas vuelven a ser tuyas. Una terminal que abrió un programa sigue siendo suya.
- **Un programa se desconecta, o se vuelve a conectar con una clave nueva**: sus llamadas se detienen y sus terminales vuelven a ser tuyas de inmediato.
- **Un programa no ha estado conectado durante un minuto**: sus terminales vuelven a ser tuyas. Un programa que solo reinicia su conexión en ese tiempo las conserva. Una terminal que compartiste con un programa que no está en marcha vuelve de la misma forma.
- **Shellglow se cierra**: al volver a abrirse, todas las terminales son tuyas. Una pausa se conserva, y también una respuesta guardada sobre dónde se muestran los comandos. Las elevaciones de perfil no se conservan.

Bloquear Shellglow rechaza todas las llamadas de IA, detiene las que están en marcha y termina los perfiles elevados. Una terminal que mantiene un programa sigue retenida: no se escribe nada en ella mientras Shellglow está bloqueado, y el programa la recupera al desbloquear, salvo que tomes el control.

@index: Pausar; Reanudar; Tomar el control; Detener; intervenir; recuperar una terminal; detener un programa de IA

## El registro {#ai-record}

Cada llamada que hace un programa de IA, y lo que se le responde, se escribe en un registro. La página **Acceso de IA** muestra sus líneas más recientes bajo **Registro de auditoría de IA**: una marca para lo que se llevó a cabo, una cruz para lo que se rechazó o falló, y en cada línea, cuándo, qué programa, qué tipo de entrada es y el comando o la ruta.

La lista junto al título elige qué tipos de entrada se muestran; al principio se muestran todos. Marca o desmarca:

- **Entrante**: un programa de IA pidió algo, antes de que se decidiera nada.
- **Permitido**: se dejó pasar, por tus reglas o porque lo aprobaste.
- **Te ha preguntado**: Shellglow te preguntó antes.
- **Rechazado**: tus reglas dijeron que no, o lo dijiste tú (o no respondiste a tiempo).
- **Hecho**: lo permitido terminó.
- **Fallido o cancelado**: salió mal, o se detuvo.
- **Acceso de IA activado, desactivado o detenido**: se cambió el acceso de IA, o se pulsó **Detener todo ahora**.

Desmarcar solo cambia lo que muestra la página: todo se sigue escribiendo en el registro.

El registro es el archivo **audit.jsonl** de la carpeta de datos de Shellglow. Cada línea lleva una huella de la anterior, así que se detecta una línea cambiada o eliminada en medio. Shellglow comprueba el registro al abrir la página **Acceso de IA**; si se ha manipulado o movido, Shellglow muestra una advertencia y rechaza las llamadas de IA.

Para que los secretos no lleguen al disco, el registro nunca guarda texto que un programa de IA escribió en una sesión, solo su longitud. Lo que muestra una terminal o una vista nunca se escribe en él.

#### También se registra lo que tú haces

Lo que haces con un programa de IA está en el mismo registro, entre las entradas **Acceso de IA activado, desactivado o detenido**: pausar un programa y dejarlo seguir, detenerlo, retirarle una terminal, compartir una, elevar un perfil y su fin, y cambiar el perfil, los límites, dónde trabajan los programas o si las terminales pueden compartirse. Un programa pausado por un límite también queda registrado allí, con el motivo. Lo que Shellglow hace por sí mismo, como quitar terminales a un programa que ya no está conectado o terminar un perfil elevado cuyo tiempo se acabó, se registra con el nombre Shellglow. Un programa no puede hacerse pasar por ti ni por Shellglow: uno que se da ese nombre se registra con el nombre entre comillas.

Las entradas de lo que se permitió indican qué perfil contaba, y si el comando se mostró en la pestaña del programa o si la sesión se abrió en una terminal que compartiste.

@index: registro; auditoría; Registro de auditoría de IA; filtro del registro de auditoría; audit.jsonl; registro de las llamadas de IA

## Detener todo {#ai-kill}

Para detener el acceso de IA de inmediato, pulsa **Detener todo ahora** en la parte superior de la página **Acceso de IA**, o elige **Detener el acceso de IA** en el menú de la bandeja (en macOS, el menú del icono de Shellglow en la barra de menús).

Esto detiene todas las llamadas en curso, rechaza cualquier llamada nueva y desactiva el acceso de IA. También termina todos los perfiles elevados y devuelve a ti cada terminal que mantenga un programa de IA. Tus reglas y los programas conectados se conservan. El acceso de IA sigue desactivado hasta que pulses **Activar** de nuevo.

Funciona aunque Shellglow esté bloqueado. No termina lo que un servidor ya está ejecutando: consulta [Pausar, tomar el control y detener](#ai-step-in).

Si Shellglow no puede guardar que el uso de IA está desactivado, por ejemplo porque el disco está lleno, queda desactivado igualmente y un aviso permanece en pantalla. Shellglow sigue intentando guardarlo. Si cierras Shellglow antes de eso, el uso de IA podría volver a estar activado la próxima vez que se inicie.

**Desactivar** en la parte superior de la página también desactiva el acceso de IA, pero sin la parada de emergencia. Bloquear Shellglow también rechaza todas las llamadas de IA, hasta que lo desbloquees.

@index: interruptor de emergencia; Detener todo ahora; Detener el acceso de IA; desactivar el acceso de IA; parada de emergencia

## Asistentes en la web {#ai-web}

Los asistentes que usas en un navegador web no pueden llegar directamente a los programas de tu equipo. Shellglow puede abrirles una puerta, a la que llegas con un túnel. Los programas de este equipo no necesitan esto.

1. En **Ajustes**, **Acceso de IA**, activa **Permitir asistentes en la web** (desactivado al principio; tu organización puede prohibirlo).
2. En la página **Acceso de IA**, pulsa **Añadir un programa de IA**, y luego **Activar** junto a **Asistentes en la web**.
3. Si cloudflared está instalado, pulsa **Abrir un túnel**. La línea indicará entonces la dirección, para añadir como conector en tu asistente web. Si no, apunta tu propio túnel al puerto que se muestra (47821, salvo que cambies **Puerto para asistentes en la web**).
4. **Copiar dirección** copia la dirección para dársela al asistente.

La dirección contiene una clave nueva cada vez que se activa esto, así que una dirección dada antes deja de funcionar. Las demás cuentas de este equipo también pueden llegar a la puerta, pero solo con esa clave. Los asistentes en la web pasan por las mismas reglas y preguntas que cualquier programa. **Desactivar** cierra la puerta.

@index: asistentes en la web; asistentes de navegador; túnel; cloudflared; Copiar dirección; conector
