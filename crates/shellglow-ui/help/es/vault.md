# La bóveda {#vault}

La bóveda es donde Shellglow guarda tus secretos: las contraseñas que decides recordar, las partes privadas de tus claves y lo que Shellglow necesita para iniciar sesión por ti en un gestor de contraseñas. Todo lo que contiene está cifrado, y solo se abre con tu **contraseña maestra**.

La bóveda es un único archivo, guardado en la carpeta de datos de tu propia cuenta:

- En Windows: **%APPDATA%\Shellglow\vault.sgv**.
- En Linux: **~/.local/share/shellglow/vault.sgv** (o la carpeta shellglow dentro de **$XDG_DATA_HOME**, cuando esa carpeta está dentro de tu carpeta personal).
- En macOS: **~/Library/Application Support/Shellglow/vault.sgv**.

No hay forma de indicar a Shellglow otro archivo de bóveda, y una copia portátil de Shellglow solo guarda sus ajustes junto a ella, nunca tus secretos.

#### Vinculada a tu cuenta

La bóveda está vinculada a la cuenta con la que has iniciado sesión en el ordenador. Parte de lo que la abre lo guarda el sistema solo para tu cuenta (en Windows, el propio Windows; en macOS, el llavero de inicio de sesión; en Linux, systemd o tu llavero: GNOME Keyring, KWallet o KeePassXC). Por eso, una copia del archivo llevada a otra cuenta u otro ordenador no se abre solo con la contraseña maestra, y Shellglow nunca pide la contraseña de una bóveda que pertenece a otra persona.

En macOS, esa parte es un elemento llamado **Shellglow vault binding** en tu llavero de inicio de sesión. Después de cada actualización de Shellglow, macOS pide una vez tu contraseña de inicio de sesión antes de que Shellglow pueda leerlo: escríbela y elige **Permitir siempre**. Si eliges **Denegar**, la bóveda se queda cerrada; cierra Shellglow y ábrelo de nuevo para que te vuelva a preguntar.

Esto también significa que copiar el archivo de la bóveda no es una copia de seguridad por sí solo. Guarda también a salvo el [código de recuperación](#vault-recovery).

#### La contraseña maestra

Elígela al crear la bóveda: al menos 10 caracteres (tu organización puede pedir más). Una bóveda cuya contraseña maestra sea más corta sigue abriéndose; solo una contraseña nueva o cambiada necesita 10. Nadie puede recuperarla por ti, así que elige una que recuerdes o guarda el código de recuperación. Puedes cambiarla más tarde en **Ajustes**, **Bóveda**: consulta [Ajustes de la bóveda](#vault-settings).

@index: bóveda; contraseña maestra; cifrada; secretos; vault.sgv; vinculada a tu cuenta; copia de seguridad

## Crear la bóveda {#vault-create}

Shellglow funciona sin bóveda: los hosts simplemente piden su contraseña cada vez. Necesitas una bóveda para que se recuerden las contraseñas.

Para crearla:

1. Abre **Ajustes** y luego **Bóveda**. La primera línea dice **Todavía no hay bóveda**. Pulsa **Configurar**.
2. Escribe una contraseña maestra en **Elige una contraseña maestra** y pulsa **Continuar**.
3. Escríbela de nuevo en **Escribe de nuevo la contraseña maestra** y pulsa **Crear bóveda**.
4. Shellglow muestra **Tu código de recuperación**. Anótalo o guárdalo en un gestor de contraseñas, y luego pulsa **Lo he guardado**. Consulta [El código de recuperación](#vault-recovery).
5. Shellglow ofrece **Desbloquear con un PIN**. Elige uno, o cierra la pregunta para no usarlo. Consulta [El PIN](#vault-pin).

Cuando hay que guardar una contraseña y todavía no hay bóveda, el mensaje lo indica y tiene un botón **Configurar** que te lleva por los mismos pasos. Lo que escribiste se mantiene en el formulario.

Si pulsas **Bloquear** cuando todavía no hay bóveda, también te lleva por estos pasos y luego bloquea.

En Linux, si el ordenador no tiene forma de vincular la bóveda a tu cuenta, Shellglow lo indica: instala GNOME Keyring, KWallet o KeePassXC (con su Secret Service activado) y vuelve a intentarlo.

@index: crear bóveda; configurar la bóveda; Crear bóveda; Todavía no hay bóveda

## El PIN {#vault-pin}

Un PIN es un código corto que desbloquea Shellglow en lugar de la larga contraseña maestra. Es opcional, y pertenece a tu cuenta en este ordenador.

- Necesita al menos 4 caracteres (letras, dígitos o ambos), o más si tu organización lo pide (hasta 12). No puede ser igual que la contraseña maestra.
- Lo escribes dos veces. Si no coinciden, Shellglow vuelve a preguntar.
- El propio PIN nunca se guarda. Lo que lo comprueba se guarda dentro de la bóveda, así que solo puede leerse una vez abierta la bóveda, y sigue funcionando después de reiniciar Shellglow.

Shellglow ofrece un PIN justo después de crear la bóveda por primera vez: **Desbloquear con un PIN**. También puedes elegir uno en cualquier momento en **Ajustes**, **Bóveda**, en la línea **PIN**, con **Activar**. Con un PIN, la línea **PIN** tiene **Cambiar**, y **Desactivar el PIN** lo termina al instante. Todas estas opciones requieren que la bóveda esté abierta.

#### Cuándo se pide la contraseña maestra

- La primera vez que se abre Shellglow, mientras **Pedir la contraseña maestra la primera vez que se abre Shellglow** esté activado (lo está al principio). Si lo desactivas, el PIN también abre Shellglow al iniciarse.
- Cuando han pasado las horas indicadas en **Volver a pedir la contraseña maestra tras (horas)** desde la última vez que escribiste la contraseña maestra (12 al principio). Escribir el PIN no los reinicia. Activa **No caducar nunca** para que el PIN siga funcionando; las horas aparecen en gris mientras está activado.
- Tras demasiados PIN incorrectos seguidos (5, salvo que tu organización ponga menos). La pantalla indica **Demasiados PIN incorrectos: escribe la contraseña maestra.** Cerrar Shellglow no da más intentos.
- Cuando el PIN está desactivado, o tu organización no permite usarlo.

Cuando el PIN puede abrir Shellglow al iniciarse, Shellglow guarda junto a la bóveda un archivo que solo tu cuenta en este ordenador puede usar. Alguien que pudiera actuar como tu cuenta podría probar PIN contra él sin límite, así que un PIN más largo es más seguro. Si se pide antes la contraseña maestra, ese archivo no se guarda.

@index: PIN; desbloqueo rápido; Desbloquear con un PIN; Volver a pedir la contraseña maestra tras; Nunca caduca; Pedir la contraseña maestra la primera vez que se abre Shellglow; PIN incorrecto; Activar; Desactivar el PIN; Cambiar

## Desbloquear con tu cuenta {#vault-account}

La cuenta con la que has iniciado sesión en este ordenador puede abrir la bóveda al iniciar Shellglow, así que no necesitas escribir la contraseña maestra. Está desactivado hasta que lo actives: **Ajustes**, **Bóveda**, **Desbloquear con tu cuenta**, **Activar**. Shellglow te pide la contraseña maestra una vez más para hacerlo.

- Al iniciar Shellglow, la pantalla de bloqueo tiene el botón **Desbloquear con tu cuenta**.
- Después de que Shellglow se bloquee, sea por sí solo o porque lo bloqueaste, ese botón no aparece: escribe el PIN o la contraseña maestra. Una vez que tu cuenta ha abierto la bóveda, el PIN funciona cuando has escrito la contraseña maestra.
- La contraseña maestra siempre funciona también, y la sigues necesitando. Guárdala a salvo.

Quien pueda usar tu cuenta en este ordenador puede entonces iniciar Shellglow y usar lo que guarda la bóveda. También puede hacerlo un programa que se ejecute como tú, incluso mientras Shellglow está bloqueado o cerrado. Déjalo desactivado si otras personas usan la misma cuenta, o si dejas el ordenador con la sesión iniciada y desbloqueada.

Si tu cuenta ya no puede abrir la bóveda (se borró el chip de seguridad del ordenador, o se vació tu llavero), Shellglow lo indica y pide la contraseña maestra. Entonces desactiva y vuelve a activar **Desbloquear con tu cuenta**. **Desactivar** lo termina al instante y elimina lo que el sistema guardó para ello. Las copias antiguas del archivo de la bóveda, como las copias de seguridad, siguen pudiendo abrirse con tu cuenta.

La opción solo aparece donde la bóveda está vinculada a tu cuenta. Está bloqueada donde tu organización no lo permite, o donde exige la contraseña maestra cada vez que se abre Shellglow.

@index: Desbloquear con tu cuenta; desbloqueo con cuenta; DPAPI; llavero; iniciar sin la contraseña maestra

## La pantalla de bloqueo {#vault-lock}

Cuando Shellglow está bloqueado, todas las ventanas quedan cubiertas por la pantalla de bloqueo, que dice **Shellglow está bloqueado**. Nada de lo que hay detrás se puede ver, escribir ni alcanzar con el teclado o con un lector de pantalla. Si abres la ayuda desde la pantalla de bloqueo, se abre en esta página.

#### Bloquear

- Shellglow se bloquea solo tras un tiempo sin uso: **Bloquear la bóveda tras (minutos)** en **Ajustes**, **Bóveda** (15 al principio, o **Nunca**). Solo cuenta lo que haces tú: las conexiones que leen una contraseña no lo mantienen abierto.
- Para bloquear ahora, elige **Bloquear** en **Ir a o ejecutar…** (**Ctrl+K**), o **Bloquear** en el menú de la bandeja.
- Bloquear tu ordenador no bloquea Shellglow: su propio tiempo sigue contando. Para bloquear ambos, bloquea antes Shellglow o elige un tiempo más corto.

Bloquear borra la bóveda abierta, así como las contraseñas leídas de los gestores de contraseñas, de la memoria.

#### Desbloquear

Escribe tu **PIN** o tu **Contraseña maestra** en el campo y pulsa **Desbloquear** (o Intro). Cuando el campo pide un PIN, **Usar la contraseña maestra** cambia a la contraseña maestra. Si olvidaste la contraseña maestra, **¿La has olvidado? Usa el código de recuperación**: consulta [El código de recuperación](#vault-recovery). Los intentos fallidos te hacen esperar un poco más cada vez.

#### Qué sigue funcionando bloqueado

Las conexiones, las redirecciones y los servidores que ya están en marcha siguen funcionando. Los programas de IA tienen denegado todo hasta que desbloqueas. Las pantallas remotas en sus propias ventanas también quedan cubiertas. Lo que la línea de comandos pidió abrir en Shellglow espera hasta que vuelves.

#### Salir de la pantalla de bloqueo

Los botones de la barra de título siguen funcionando, así que la ventana se puede mover, reducir o cerrar. Cuando la bóveda no se puede abrir aquí, o no hay bandeja, la pantalla de bloqueo muestra **Salir de Shellglow**. Si algo sigue en ejecución, **Salir de Shellglow**, en la pantalla de bloqueo o en la bandeja, hay que elegirlo dos veces; la primera vez, la pantalla de bloqueo dice: **Algo sigue en ejecución: selecciona Salir de Shellglow de nuevo para terminarlo.** Cuenta como en ejecución todo lo que enumeraría **¿Cerrar Shellglow?** (consulta [La bandeja del sistema y el cierre](#start-tray)), y también los documentos con cambios sin guardar. Las redirecciones de puertos y los servidores locales no cuentan: se detienen cuando se cierra Shellglow. Con cambios sin guardar, el mensaje indica en cambio que desbloquees para guardarlos, o que selecciones **Salir de Shellglow** de nuevo para perderlos. Elegirlo en la bandeja mientras algo está en ejecución también muestra el botón en la pantalla de bloqueo. Cerrar la ventana nunca pregunta mientras Shellglow está bloqueado. Con **Salir** en **Al cerrar la ventana**, o sin bandeja, Shellglow se cierra; si algo sigue en ejecución, la ventana se reduce en su lugar. Si no, la ventana pasa a la bandeja.

Solo al iniciar, si la bóveda todavía no se puede comprobar (por ejemplo, tu llavero sigue bloqueado), **Continuar sin contraseñas guardadas** te deja entrar sin ella. **Bloquear** vuelve a intentar abrir la bóveda más tarde.

@index: pantalla de bloqueo; bloquear; desbloquear; bloqueo automático; Bloquear la bóveda tras; Salir de Shellglow; bloqueado; Continuar sin contraseñas guardadas

## El código de recuperación {#vault-recovery}

El código de recuperación es tu forma de volver a la bóveda si olvidas la contraseña maestra, o si se pierde lo que vinculaba la bóveda a tu cuenta (un ordenador nuevo, una contraseña de Windows restablecida, un perfil perdido). Tiene 52 letras y dígitos, y abre la bóveda en cualquier ordenador.

#### Cuándo se muestra

Shellglow muestra **Tu código de recuperación** una sola vez, al crear la bóveda, y de nuevo cada vez que creas uno nuevo. Nunca vuelve a mostrarse, y Shellglow nunca lo guarda. La ventana solo se cierra con **Lo he guardado**, así que un clic o una tecla por error no pueden hacer que se pierda.

Guárdalo en papel, en un lugar seguro, o en un gestor de contraseñas. Shellglow no ofrece guardarlo en un archivo: cualquiera con ese archivo y una copia de tu bóveda podría abrirla. Tampoco hay botón de copiar, porque el portapapeles lo comparten todos los programas.

#### Usarlo en la pantalla de bloqueo

1. Pulsa **¿La has olvidado? Usa el código de recuperación**.
2. Escribe el código en **Código de recuperación** y pulsa **Continuar**. Los espacios, los guiones y las mayúsculas no importan.
3. Elige una **Nueva contraseña maestra** y escríbela de nuevo en **Repite la nueva contraseña maestra**.

La bóveda se abre, vinculada otra vez a esta cuenta, con la nueva contraseña maestra. **Atrás** vuelve a la contraseña maestra. Una recuperación a medio hacer se olvida tras dos minutos.

Si la bóveda no se puede abrir (porque pertenece a otra cuenta, por ejemplo), **Restaurar con un código de recuperación** hace lo mismo desde el mensaje que muestra Shellglow.

#### Crear uno nuevo

En **Ajustes**, **Bóveda**, pulsa **Nuevo código** en la línea **Código de recuperación** y escribe la contraseña maestra. El código anterior deja de funcionar, y el contenido de la bóveda se vuelve a cifrar con una clave nueva, así que una copia antigua del archivo con el código antiguo no puede leer lo que guardes a partir de ahora.

Tu organización puede desactivar los códigos de recuperación. Entonces no se muestra ninguno, y una contraseña maestra perdida no se puede recuperar.

@index: código de recuperación; olvidé la contraseña maestra; Lo he guardado; Nuevo código; restaurar; Restaurar desde un código de recuperación

## Ajustes de la bóveda {#vault-settings}

Abre **Ajustes** y luego **Bóveda**. Con la bóveda abierta, la página empieza con:

- **Contraseña maestra**, con **Cambiar**: escribe la contraseña maestra que usas ahora, y luego la nueva dos veces. La nueva sustituye a la antigua al instante.
- **Código de recuperación**, con **Nuevo código**: consulta [El código de recuperación](#vault-recovery).
- **PIN**, con **Activar**, o **Cambiar** y **Desactivar el PIN**: consulta [El PIN](#vault-pin).

Debajo:

- **Bloquear la bóveda tras (minutos)**: cuánto tiempo sin uso pasa antes de que Shellglow se bloquee solo, o **Nunca**.
- **Volver a pedir la contraseña maestra tras (horas)**: cuánto tiempo después de la contraseña maestra sigue funcionando el PIN, y **No caducar nunca** para que siga funcionando.
- **Pedir la contraseña maestra la primera vez que se abre Shellglow**: activado al principio. Si está desactivado, el PIN también abre Shellglow al iniciarse.
- **Mantener las contraseñas de los gestores de contraseñas**: consulta [Gestores de contraseñas](#managers).
- **Guardar contraseñas**: si las contraseñas escritas al conectarse se guardan en la bóveda: **Preguntar cada vez**, **Siempre** o **Nunca**. Cuando se pregunta, la pregunta de inicio de sesión muestra **Recordar este inicio de sesión**.

Un ajuste que decide tu organización indica que lo ha fijado ella y no se puede cambiar. Cuando impone un tiempo de bloqueo, no se ofrece **Nunca**.

@index: ajustes de la bóveda; cambiar la contraseña maestra; Bloquear la bóveda tras; Guardar contraseñas; Recordar este inicio de sesión

## Cuando no se puede abrir la bóveda {#vault-problems}

Shellglow comprueba la bóveda antes de pedir nada. Cuando algo va mal, lo indica, deja el archivo tal cual está y muestra las formas de continuar.

- **Esta bóveda pertenece a otra cuenta**: se creó para otra cuenta o en otro ordenador, o se restableció lo que la vinculaba a tu cuenta. Shellglow nunca pide su contraseña. Elige **Restaurar con un código de recuperación** para abrirla aquí, o **Crear una bóveda nueva**. Una bóveda nueva nunca borra la antigua: se aparta, y su código de recuperación todavía puede devolverla más tarde.
- **No se puede leer el archivo de la bóveda**: se modificó o se dañó. Se ofrecen las mismas dos opciones.
- **Esta bóveda la creó una versión más reciente de Shellglow**: actualiza Shellglow para abrirla.
- **No se pudo comprobar la bóveda**: en Linux, tu llavero puede seguir bloqueado; en Windows, el sistema no pudo responder en ese momento. Desbloquea el llavero y luego escribe la contraseña maestra, o pulsa **Reintentar** en **Ajustes**, **Bóveda**.
- En macOS, el mismo mensaje puede significar que el llavero de inicio de sesión no dejó entrar a Shellglow, por ejemplo tras **Denegar**: sal de Shellglow, ábrelo de nuevo y elige **Permitir siempre** cuando macOS lo pida. En cualquier sistema también puede significar que no se pudo leer el archivo de la bóveda, por ejemplo porque el disco donde está dio un error; en ese caso reabrir no sirve de nada, así que revisa ese disco.
- **El archivo de la bóveda ha desaparecido** mientras Shellglow estaba bloqueado: vuelve a colocarlo y luego escribe la contraseña maestra, o usa el código de recuperación.

Si el problema persiste, consulta [Solución de problemas](#trouble).

@index: otra cuenta; bóveda dañada; no se puede comprobar la bóveda; Shellglow más reciente; llavero bloqueado; problemas con la bóveda
