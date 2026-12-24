# Gestores de contraseñas {#managers}

Si ya guardas tus contraseñas en un gestor de contraseñas, Shellglow puede iniciar sesión en tus hosts con ellas. Funciona con **1Password**, **Proton Pass**, **Passbolt**, **Bitwarden** y **KeePassXC**. LastPass y Keeper todavía no se pueden conectar: consulta [LastPass y Keeper](#managers-others).

- Los inicios de sesión que coinciden se ofrecen al conectarte a un host, y un host puede vincularse a uno de ellos. Consulta [Inicios de sesión ofrecidos al conectar](#managers-logins).
- Las contraseñas solo se leen cuando hacen falta, nunca se muestran y nunca llegan a los programas de IA.
- Un host vinculado a un gestor de contraseñas guarda solo dónde está la contraseña (una referencia), nunca la contraseña en sí.

#### Activar uno

Abre **Ajustes** y luego **Gestores de contraseñas** (justo debajo de **Bóveda**). Cada gestor tiene un interruptor y una línea que indica su estado:

- **Listo. Sus inicios de sesión se ofrecen al conectarte a los hosts para los que son.**: funciona.
- **No instalado**: no se ha encontrado su programa de línea de comandos. Instálalo y vuelve aquí.
- **Instalado, pero sin sesión iniciada**: inicia sesión con ese programa y vuelve aquí.
- **Aún no conectado**: Passbolt y Bitwarden necesitan tu cuenta, y KeePassXC tu aprobación. Pulsa **Conectar**.

Las páginas siguientes indican lo que necesita cada uno. Un gestor que está desactivado se deja en paz: Shellglow no inicia ninguno de sus programas, no se conecta a ninguno de sus servidores y no lee ninguno de sus archivos.

#### Cuánto tiempo se guardan las contraseñas

**Mantener las contraseñas de los gestores de contraseñas**, en **Ajustes**, **Bóveda**, indica cuántos segundos permanece en memoria una contraseña leída de un gestor, para no volver a pedirla. Con 0 (el primer ajuste), se lee cada vez. Se borra cuando Shellglow se bloquea o se cierra, y nunca se escribe en ningún sitio.

Tu organización puede elegir qué gestores se pueden usar, o exigir uno.

@index: gestores de contraseñas; 1Password; Proton Pass; Passbolt; Bitwarden; KeePassXC; mantener contraseñas de gestores de contraseñas

## 1Password {#managers-1password}

Shellglow lee de 1Password a través de su propio programa de línea de comandos, **op**, que instalas desde 1Password. Shellglow no inicia sesión por ti: lo hace 1Password.

1. Instala el programa de línea de comandos de 1Password (op).
2. En la aplicación de 1Password, abre **Ajustes**, **Desarrollador**, y activa **Integrate with 1Password CLI**. O ejecuta **op signin** en una terminal.
3. En Shellglow, abre **Ajustes**, **Gestores de contraseñas** y activa **1Password**.

Cuando la línea diga **Listo**, los inicios de sesión de 1Password se ofrecen al conectarte a un host cuya dirección coincida con ellos. También puedes dar a un host una referencia a mano, como **op://vault/item/password**.

1Password puede mostrar su propia aprobación cuando Shellglow lee una contraseña. Shellglow no guarda nada de tu cuenta de 1Password. Tu organización puede limitar qué cuentas y bóvedas de 1Password se pueden usar.

Shellglow no puede incluir op: las condiciones de 1Password no permiten que sus herramientas se transfieran, y su SDK necesita una parte de la aplicación de 1Password que no es de código abierto. Por eso op lo proporciona 1Password, y la línea de **Ajustes** indica lo que falta.

@index: 1Password; op; Integrate with 1Password CLI; op signin; op://

## Proton Pass {#managers-protonpass}

Shellglow lee de Proton Pass a través de su programa de línea de comandos, **pass-cli**, que instalas desde Proton.

1. Instala el programa de línea de comandos de Proton Pass (pass-cli).
2. Ejecuta **pass-cli login** en una terminal e inicia sesión.
3. En Shellglow, abre **Ajustes**, **Gestores de contraseñas** y activa **Proton Pass**.

El programa de Proton Pass no puede listar sus inicios de sesión, así que no se ofrecen al conectarte. Su línea dice **Listo. No puede listar sus inicios de sesión: indica a un host su referencia (pass://…).** Escribe la referencia en el campo **Referencia del gestor de contraseñas** del host: consulta [Usar un gestor en un host](#managers-hosts).

Shellglow no guarda nada de tu cuenta de Proton Pass. Tu organización puede limitar qué bóvedas se pueden usar.

#### Cuando no se encuentra pass-cli

Shellglow busca pass-cli en su PATH, en las carpetas que usa el instalador de Proton (**%LOCALAPPDATA%\Programs\ProtonPass** en Windows, **~/.local/bin** o **/usr/local/bin** en Linux y macOS), y, en Windows, en el PATH tal como lo tiene ahora tu cuenta; así, un programa instalado después de iniciar Shellglow se encuentra sin reiniciarlo.

Si activas Proton Pass y no se encuentra pass-cli, se abre **Instalar el programa de Proton Pass**. Muestra el comando oficial de Proton para este equipo, tal como lo indica su [página de instalación](https://protonpass.github.io/pass-cli/get-started/installation/):

- Windows: **Invoke-WebRequest -Uri https://proton.me/download/pass-cli/install.ps1 -OutFile install.ps1; .\install.ps1**
- Linux y macOS: **curl -fsSL https://proton.me/download/pass-cli/install.sh | bash**

**Copiar el comando** lo copia, y **Página de instalación** abre la página de Proton en tu navegador. **Instalarlo por mí** pregunta primero y, después, abre una pestaña de terminal nueva que ejecuta exactamente ese comando (en Windows PowerShell, y en tu propio shell en Linux y macOS). Descarga el instalador de Proton desde proton.me y lo ejecuta con los permisos de tu cuenta. Shellglow nunca lo ejecuta sin que lo veas. Cuando termina el comando de la pestaña, Shellglow vuelve a buscar pass-cli; **Comprobar de nuevo** hace lo mismo en cualquier momento. Mientras falte pass-cli, la línea de Proton Pass tiene **Instalar** para abrir esto de nuevo.

Tu organización puede ocultar **Instalarlo por mí**; el comando y la página se siguen mostrando.

@index: Proton Pass; pass-cli; pass-cli login; pass://; referencia; instalar pass-cli; Instalarlo por mí; pass-cli no encontrado

## Passbolt {#managers-passbolt}

Passbolt no necesita instalar nada: Shellglow inicia sesión en tu servidor de Passbolt por sí mismo.

1. En **Ajustes**, **Gestores de contraseñas**, activa **Passbolt** y luego pulsa **Conectar**.
2. En **Conectar Passbolt**, elige **Passbolt en la nube** o **Autoalojado**, y escribe la **Dirección** en la que abres Passbolt en tu navegador (empieza por https://). Si tu organización ha configurado la dirección, ya aparece rellenada.
3. Elige tu archivo de clave privada con **Elegir archivo**: **passbolt-recovery-kit.asc** (descargado al configurar Passbolt) o **passbolt_private.asc** (descargado desde las claves de tu perfil). No el kit de la cuenta.
4. Escribe la **Frase de contraseña de esa clave** y pulsa **Conectar**. Si lo pulsas otra vez mientras funciona, se detiene.

La clave y su frase de contraseña se guardan en la [bóveda](#vault) cifrada de Shellglow, y en ningún otro sitio. La sesión dura solo mientras Shellglow esté abierto y desbloqueado. No se escribe nada en tu servidor de Passbolt.

Todavía no se admiten las cuentas que piden un segundo paso (MFA) al iniciar sesión. **Cambiar de cuenta** conecta otra.

@index: Passbolt; Conectar Passbolt; clave privada; frase de contraseña; passbolt-recovery-kit.asc; MFA

## Bitwarden {#managers-bitwarden}

Shellglow lee de Bitwarden a través de su propio programa de línea de comandos, **bw**. Si no está instalado, **Obtener el programa** en el diálogo abre la página de Bitwarden sobre él.

1. En **Ajustes**, **Gestores de contraseñas**, activa **Bitwarden** y luego pulsa **Conectar**.
2. En **Conectar Bitwarden**, elige **Bitwarden en la nube (EE. UU.)**, **Bitwarden en la nube (UE)** o **Autoalojado**. Para tu propio servidor, escribe su **Dirección** (que empieza por https://).
3. Escribe las dos partes de tu clave de API personal en **Clave de API: client_id** y **Clave de API: client_secret**. Las encuentras en la bóveda web de Bitwarden, en Configuración de la cuenta > Seguridad > Claves > Clave de API.
4. Escribe tu **Contraseña maestra** de Bitwarden y pulsa **Conectar**.

La clave de API y la contraseña maestra se guardan en la [bóveda](#vault) cifrada de Shellglow. La clave que abre tu bóveda de Bitwarden se mantiene solo en memoria y se borra cuando Shellglow se bloquea.

Si también usas bw tú mismo: al conectar, se cierra la sesión de cualquier otra cuenta y bw apunta a este servidor.

@index: Bitwarden; bw; clave de API; client_id; client_secret; Conectar Bitwarden; autoalojado

## KeePassXC {#managers-keepassxc}

KeePassXC no necesita nada más instalado: Shellglow se comunica con la aplicación KeePassXC de este equipo igual que lo hace su extensión del navegador, y KeePassXC te pide permiso antes de entregar nada.

1. En KeePassXC, abre **Herramientas > Configuración > Integración con navegadores** y activa **Habilitar integración con navegadores**. No hace falta marcar ningún navegador.
2. En Shellglow, abre **Ajustes**, **Gestores de contraseñas** y activa **KeePassXC**. La conexión empieza de inmediato.
3. KeePassXC abre su propia ventana para preguntar si permites una conexión nueva. Dale un nombre, como Shellglow, y permítela.

Cuando la línea diga **Listo**, las entradas de KeePassXC cuya **URL** sea la dirección de un host se ofrecen al conectarte a ese host: **ssh://10.0.0.5** para el puerto 22, o **ssh://10.0.0.5:2222** para otro puerto. KeePassXC puede preguntar una vez más, en su propia ventana **Solicitud de acceso del navegador**, antes de entregar una entrada; puede recordar tu respuesta. Shellglow espera esa respuesta mientras el inicio de sesión está abierto, y deja de esperar cuando cierras el inicio de sesión o su pestaña.

- KeePassXC tiene que estar abierto. Si su base de datos está bloqueada, los inicios de sesión no se listan y el inicio de sesión dice **KeePassXC está bloqueado: desbloquéalo para ver sus inicios de sesión**; cuando un host vinculado a una entrada necesita su contraseña, KeePassXC te pide que lo desbloquees.
- Si pulsas **Conectar** otra vez mientras Shellglow ya está conectado, solo se comprueba la conexión: no se vuelve a pedir nada a KeePassXC.
- KeePassXC no puede listar todas sus entradas, así que no se pueden buscar por nombre: se piden de una en una, para cada host.
- Lo que KeePassXC entregó a Shellglow para reconocerlo se guarda en la [bóveda](#vault) cifrada de Shellglow, y en ningún otro sitio. Desactivar **KeePassXC** lo olvida. Para retirar también en KeePassXC el acceso de Shellglow, elimina la conexión en los ajustes de la base de datos de KeePassXC, en **Integración con navegadores**.

KeePassXC también puede entregar claves SSH al agente SSH de tu equipo (en sus ajustes de **SSH Agent**). Shellglow usa esas claves sin estar conectado a KeePassXC: activa **Usar el agente SSH** para el host. Consulta [Iniciar sesión](#hosts-sign-in).

@index: KeePassXC; Integración con navegadores; Habilitar integración con navegadores; ssh://; SSH Agent; KeePassXC bloqueado

## LastPass y Keeper {#managers-others}

Todavía no se pueden conectar.

- **LastPass**: la interfaz de LastPass para aplicaciones gestiona los usuarios de una empresa, no los inicios de sesión de sus bóvedas. El programa de línea de comandos propio de LastPass sí lee inicios de sesión, pero no en Windows. Mientras tanto, indica a un host su contraseña en la [bóveda](#vault) de Shellglow, o pasa tus inicios de sesión SSH a uno de los gestores de arriba.
- **Keeper**: el Secrets Manager de Keeper, del que leen las aplicaciones, solo está disponible para cuentas de Keeper Business, y un administrador tiene que configurarlo antes. Es posible que llegue más adelante para esas cuentas.

@index: LastPass; Keeper; Keeper Secrets Manager

## Inicios de sesión ofrecidos al conectar {#managers-logins}

Cuando un host pregunta con qué usuario quieres iniciar sesión, Shellglow busca en tus gestores de contraseñas conectados los inicios de sesión guardados para la dirección de ese host. Si encuentra alguno, la pregunta de inicio de sesión los muestra, por ejemplo **De Passbolt: Servidor web (admin)**, con los inicios de sesión del nombre de usuario del host primero.

- Elige uno para iniciar sesión con él. La contraseña se lee y se entrega a la conexión sin mostrarse.
- Activa **Vincular este host al inicio de sesión que elijo** para que el host lo use por sí mismo la próxima vez. Solo se guarda dónde está la contraseña, nunca la contraseña.
- O escribe tú el nombre de usuario y la contraseña, debajo de **O escríbelas:**.

Las direcciones se comparan solo por nombre de host o dirección IP: el nombre de usuario, el puerto y la ruta de la dirección guardada no importan, y 10.0.0.1 nunca coincide con 10.0.0.10.

1Password, Passbolt y Bitwarden pueden listar sus inicios de sesión; Proton Pass no puede. A KeePassXC se le pide solo la dirección propia del host, como se ha indicado. Las listas contienen solo nombres, se conservan como máximo un minuto y se olvidan cuando Shellglow se bloquea.

@index: inicios de sesión; iniciar sesión con un gestor de contraseñas; Vincular este host al inicio de sesión que elijo; inicios de sesión coincidentes; De Passbolt

## Usar un gestor en un host {#managers-hosts}

En el editor de hosts (consulta [Añadir un host](#hosts-add)), un host que no tiene contraseña puede tomarla de un gestor de contraseñas:

- Pulsa **Usar un inicio de sesión de un gestor de contraseñas**. Se listan los inicios de sesión guardados para la dirección del host. Para buscar otro, escribe en **Buscar en todos los inicios de sesión por nombre**. Elige uno y guarda el host.
- O, en **Cómo llegar**, escribe una referencia en **Referencia del gestor de contraseñas**, como **op://vault/item/password** para 1Password o **pass://share/item/field** para Proton Pass.

Desde entonces, el host inicia sesión con ese inicio de sesión por sí mismo. Si cambias la contraseña en el gestor, Shellglow usa la nueva la próxima vez.

Los hosts gestionados por tu organización no se pueden vincular. Tu organización también puede permitir solo algunos gestores para los hosts.

@index: Referencia del gestor de contraseñas; Usar un inicio de sesión de un gestor de contraseñas; Buscar todos los inicios de sesión por nombre; contraseña del host; referencia
