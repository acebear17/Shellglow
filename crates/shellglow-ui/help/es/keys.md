# Claves e inicios de sesión {#keys}

La página **Claves**, llamada **Claves e inicios de sesión** en la parte superior, reúne todo lo que Shellglow usa para demostrar quién eres, y los servidores que ha aprendido a reconocer. Ábrela desde la barra de la izquierda.

Tiene cuatro partes:

- **Claves**: tus claves SSH. Una clave te identifica sin contraseña. Consulta [Crear una clave](#keys-make) e [Importar una clave](#keys-import).
- **Inicios de sesión**: nombres de usuario guardados con sus contraseñas, que varios hosts pueden compartir. Consulta [Inicios de sesión](#keys-signins).
- **Servidores conocidos**: los servidores cuya identidad has aceptado. Consulta [Servidores conocidos](#keys-known).
- **Gestores de contraseñas**: si los gestores de contraseñas que usas son accesibles. Consulta [Gestores de contraseñas en esta página](#keys-managers).

Las partes secretas, como las claves privadas y las contraseñas, se quedan en la bóveda cifrada de Shellglow o en tu gestor de contraseñas. Nunca se muestran en esta página. Consulta [La bóveda](#vault).

@index: claves; claves SSH; inicios de sesión; Claves e inicios de sesión; servidores conocidos; identidades

## Crear una clave {#keys-make}

Para crear una clave SSH nueva:

1. Pulsa **Nueva clave** en la parte superior de la página **Claves**.
2. Escribe un **Nombre**, para reconocerla más adelante (por ejemplo, Portátil del trabajo).
3. Elige un **Tipo**: **Ed25519** (la primera, y una buena elección para casi todos), **ECDSA P-256**, **ECDSA P-384**, **ECDSA P-521** o **RSA 4096**. Elige RSA solo para un servidor antiguo que no acepte otra cosa.
4. Si quieres, escribe una **Frase de contraseña (opcional)**. Bloquea la clave, así que una copia de ella no sirve sin la frase de contraseña.
5. Pulsa **Crear clave**.

La clave nueva aparece en la lista **Claves**, con su tipo y su huella (un código corto que la identifica). Su parte privada va a la bóveda; solo la parte pública se guarda a la vista.

A continuación, pon la clave en los servidores a los que quieras entrar: consulta [Poner una clave en un host](#keys-send). Después elígela en el campo **Clave** del host: consulta [Añadir un host](#hosts-add).

Para eliminar una clave, pulsa **Quitar** junto a ella. Un mensaje te ofrece deshacerlo durante unos segundos.

@index: nueva clave; crear clave; generar clave; Ed25519; RSA; ECDSA; frase de contraseña; huella

## Importar una clave {#keys-import}

Si ya tienes un archivo de clave privada SSH, por ejemplo uno creado con ssh-keygen, puedes importarlo.

1. Pulsa **Importar clave** en la parte superior de la página **Claves**.
2. Elige el archivo de clave privada (no el que termina en .pub).

La clave toma el nombre del archivo, y su parte privada se guarda en la bóveda. El archivo original se queda donde estaba.

Una clave protegida con frase de contraseña sigue protegida: Shellglow pide la frase de contraseña cuando se usa la clave. Como la clave está bloqueada, Shellglow no puede leer su parte pública al importarla, así que su línea en la lista no muestra huella, y copiar o poner su clave pública en un host no funcionará. Para una clave así, usa el archivo .pub que vino con ella.

@index: importar clave; archivo de clave privada; ssh-keygen; id_ed25519; id_rsa; frase de contraseña

## Copiar la clave pública {#keys-copy}

La parte pública de una clave se puede compartir sin riesgo: es lo que necesita un servidor para dejar entrar la clave.

Para copiarla, pulsa **Copiar clave pública** junto a la clave, o simplemente haz clic en la línea de la clave. La clave pública queda ahora en el portapapeles como una línea de texto, lista para pegarla en el archivo authorized_keys de un servidor, en un panel de control web, o en un mensaje a la persona que cuida el servidor.

Para que Shellglow ponga la clave en un servidor por ti, consulta [Poner una clave en un host](#keys-send).

@index: copiar clave pública; clave pública; authorized_keys; portapapeles; compartir clave

## Poner una clave en un host {#keys-send}

Shellglow puede añadir una clave a un servidor por ti, para que a partir de entonces puedas iniciar sesión con ella.

1. Pulsa **Instalar en un host** junto a la clave.
2. En el cuadro que se abre (llamado **Conectar**), escribe el nombre de un host guardado, tal como aparece en tu lista de hosts, o su dirección.
3. Pulsa Aceptar.

Shellglow se conecta a ese host de la forma habitual (con su contraseña, por ejemplo) y añade la clave pública al archivo .ssh/authorized_keys de tu carpeta personal allí. Crea la carpeta y el archivo si hace falta, con permisos que solo tú puedes leer, y no añade la clave dos veces. Cuando termina, ves **Clave añadida a** seguido del nombre del host.

Si el nombre no coincide con ningún host guardado, no pasa nada. Esto funciona en servidores que usan un shell tipo Unix, como Linux, BSD o macOS.

@index: poner en un host; instalar clave; copiar clave al servidor; ssh-copy-id; authorized_keys

## Inicios de sesión {#keys-signins}

Un inicio de sesión es un nombre de usuario con su contraseña, guardado una sola vez y usado por tantos hosts como quieras. Cuando cambia la contraseña, la cambias en un único lugar.

Para añadir uno, pulsa **Nuevo inicio de sesión** y rellena:

- **Nombre**: cómo se llama en las listas. Si lo dejas vacío, se usa el nombre de usuario.
- **Nombre de usuario**: el nombre con el que iniciar sesión.
- **Contraseña, o una referencia como op://vault/item/password**: la contraseña en sí, que va a la bóveda de Shellglow, o una referencia a dónde está en tu gestor de contraseñas. Puedes dejarlo vacío.

Pulsa **Guardar**. El inicio de sesión aparece en **Inicios de sesión**, con su nombre de usuario. Para usarlo, elígelo en el campo **Inicio de sesión** de un host (consulta [Añadir un host](#hosts-add)).

Pulsa **Quitar** junto a un inicio de sesión para eliminarlo; un mensaje ofrece deshacerlo. Para los gestores de contraseñas, consulta [Gestores de contraseñas](#managers).

@index: inicios de sesión; nuevo inicio de sesión; identidades; contraseña guardada; nombre de usuario; referencia de contraseña

## Servidores conocidos {#keys-known}

La primera vez que te conectas a un servidor, Shellglow muestra su huella y pregunta si quieres confiar en él. Cuando dices que sí, el servidor se añade a **Servidores conocidos**, con su nombre y su huella. La próxima vez, Shellglow comprueba que el servidor sigue teniendo la misma clave, lo que te protege de alguien que se haga pasar por él.

Si la clave de un servidor conocido cambia, Shellglow te avisa y no se conecta salvo que lo aceptes. Una clave puede cambiar por una buena razón (el servidor se reinstaló) o por una mala, así que confírmalo con quien lo administra. Consulta [Problemas al conectar](#trouble-connect).

Pulsa **Olvidar** junto a un servidor para quitarlo de la lista; un mensaje ofrece deshacerlo. La siguiente conexión vuelve a preguntar, como en la primera visita. Hazlo cuando sepas que un servidor se reconstruyó y su clave cambió.

@index: servidores conocidos; hosts conocidos; clave del servidor; clave del host; huella; olvidar servidor

## Gestores de contraseñas en esta página {#keys-managers}

El panel **Gestores de contraseñas**, en la parte inferior derecha, muestra cada gestor de contraseñas que está activado, con un tick cuando Shellglow puede acceder a él y una señal de advertencia cuando no puede, además de una nota breve que explica por qué.

Si no hay ninguno configurado, dice **No hay ninguno configurado.** y ofrece **Configúralo en Ajustes**. Si no, el botón dice **Cambiar en Ajustes**. Ambos abren los ajustes de los gestores de contraseñas.

Cómo conectar 1Password, Bitwarden, Passbolt y otros se explica en [Gestores de contraseñas](#managers).

@index: gestores de contraseñas; 1Password; Bitwarden; Passbolt; Cambiar en Ajustes
