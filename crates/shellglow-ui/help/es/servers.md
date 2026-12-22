# Servidores locales {#servers}

Shellglow puede convertir este ordenador en un pequeño servidor durante un rato: para pasar un archivo a un switch de red, compartir una carpeta con un compañero, responder al reloj o a las consultas de nombres de un dispositivo, o medir la red. Abre la página **Servidores locales** desde la barra de la izquierda.

Los servidores aparecen listados a la izquierda. Haz clic en uno para ver qué hace y configurarlo a la derecha. Un punto junto al nombre de un servidor indica su estado: verde mientras se ejecuta, gris cuando está activado pero detenido.

Cada servidor está apagado hasta que lo enciendes, y aun así solo se ejecuta cuando pulsas **Iniciar**. Al principio, solo los programas de este ordenador pueden acceder a tus servidores; los demás ordenadores necesitan [Permitir que otros equipos se conecten](#servers-share). Todos los servidores se detienen cuando se cierra Shellglow.

Lo que hay disponible:

- [HTTP](#servers-http), [FTP](#servers-ftp), [TFTP](#servers-tftp) y [SSH](#servers-ssh) comparten una carpeta;
- [Telnet](#servers-telnet) abre un terminal en este ordenador;
- [Programador](#servers-scheduler) ejecuta comandos a horas fijas;
- [DNS](#servers-dns), [DHCP](#servers-dhcp) y [NTP](#servers-ntp) responden a los dispositivos de tu red;
- [Prueba de velocidad](#servers-speed) mide la red hasta otro Shellglow;
- [Syslog](#servers-syslog) recoge los mensajes de registro de los dispositivos.

@index: servidores locales; servidores integrados; compartir archivos; página de servidores; alojar un servidor

## Iniciar y detener un servidor {#servers-start}

1. Haz clic en el servidor de la lista de la izquierda.
2. Activa **Activar este servidor**. Si tu organización lo decide, el interruptor aparece en gris y dice **Gestionado por tu organización**.
3. Rellena lo que necesite: la mayoría de servidores piden una **Carpeta** (pulsa **Elegir** para seleccionarla), y algunos una contraseña o una lista.
4. Si quieres, escribe un **Puerto**; el número gris del campo es el que se usa cuando se deja vacío.
5. Pulsa **Iniciar**.

Mientras se ejecuta, ves **Se ejecuta en** con su dirección y puerto, y una lista de **Clientes** (**Dispositivos** en DHCP) con quién lo ha usado: **conectado**, **salido**, **respondido**, **sin respuesta** o **recibido**, con la hora. El cuadro de abajo muestra lo que ocurre, lo más reciente primero.

Pulsa **Detener** para pararlo. Desactivar **Activar este servidor** también lo detiene.

Los servidores con contraseña usan siempre shellglow como nombre de usuario. El campo de contraseña se vacía al arrancar el servidor, así que vuelve a escribirla la próxima vez. Tras diez contraseñas incorrectas, una dirección debe esperar cinco minutos antes de volver a intentarlo.

En Linux y macOS, los puertos por debajo de 1024 están reservados para el administrador, así que los servidores que normalmente usan uno de ellos arrancan en ese número más 8000 (FTP en 8021, por ejemplo), salvo DHCP.

@index: iniciar servidor; detener servidor; Activar este servidor; puerto; clientes; Se ejecuta en

## Permitir que otros equipos se conecten {#servers-share}

En la parte superior de la página **Servidores locales** está el interruptor **Permitir que otros equipos se conecten**. Cuando está desactivado, solo los programas de este ordenador pueden acceder a tus servidores, que es la opción segura para probar cosas.

Actívalo cuando otro ordenador o un dispositivo de tu red necesite acceder a un servidor. Después:

- inicia (o detén e inicia de nuevo) los servidores que otros necesitan. Un servidor iniciado antes de activar esta opción sigue escuchando solo en este ordenador, y muestra **Solo este ordenador puede acceder: se inició antes de que otros equipos pudieran conectarse. Deténlo e inícialo de nuevo.**;
- cada servidor en marcha indica si otros equipos pueden acceder a él, por ejemplo **Otros equipos pueden acceder (TCP 8080). Su puerto solo está abierto en el cortafuegos mientras se ejecuta.**;
- en la mayoría de ordenadores, el cortafuegos tiene que permitir cada servidor. Consulta [El cortafuegos](#servers-firewall).

Desactivarlo de nuevo detiene todos los servidores que escuchaban para otros equipos y cierra sus puertos en el cortafuegos.

Algunos servidores envían todo sin cifrar, incluidas las contraseñas (HTTP, FTP y Telnet), y HTTP, FTP y TFTP pueden usarse sin contraseña. Compártelos solo en redes de confianza y solo mientras los necesites.

@index: permitir que otros equipos se conecten; compartir en la red; acceso desde la LAN; accesible; sin cifrar

## El cortafuegos {#servers-firewall}

Un cortafuegos mantiene fuera a otros ordenadores a menos que una regla los deje entrar. Shellglow deja entrar solo lo que necesita un servidor en marcha, y solo mientras se ejecuta.

#### En Windows

Cuando pulsas **Iniciar** en un servidor al que pueden acceder otros ordenadores, Shellglow indica **Abriendo … en el cortafuegos: tu ordenador pide la confirmación de un administrador.** y Windows muestra su pregunta habitual pidiendo permiso. Di que sí, y se crea una regla solo para el puerto de ese servidor, solo para Shellglow, en redes Privadas y de trabajo (dominio). Las redes públicas siguen cerradas. Las reglas están en el Firewall de Windows Defender, dentro del grupo Servidores de Shellglow.

La regla se elimina, con otra pregunta, cuando el servidor se detiene, cuando desactivas **Permitir que otros equipos se conecten** (una sola pregunta para todos) y cuando se cierra Shellglow.

- Si respondes No al iniciar, el servidor no arranca.
- Si respondes No al detenerlo, el puerto sigue abierto, un mensaje lo indica y Shellglow lo volverá a intentar la próxima vez que se inicie.
- Si Shellglow se cerró de forma inesperada, cierra lo que dejó abierto la próxima vez que se inicia. Con ufw, una regla que Shellglow aún esperaba solo se elimina si ufw la muestra con la nota de Shellglow (shellglow-server), así que nunca se quita una regla que ya tenías; mientras ufw esté desactivado no puede listarla, así que Shellglow la tiene en cuenta para un inicio posterior. Con nftables, tras reiniciar el ordenador, Shellglow solo pide la confirmación del administrador cuando las reglas guardadas (/etc/nftables.conf, o /etc/sysconfig/nftables.conf en Fedora y RHEL) siguen mencionando su cadena, o no se pueden leer.

FTP también necesita los puertos de 50100 a 50199 para enviar archivos, que se abren junto con él.

#### Mensajes que puedes ver

- **Esta red está configurada como Pública, donde Windows mantiene fuera a otros ordenadores.** Si confías en la red, cámbiala a Privada en Configuración de Windows, Red.
- **Una regla antigua permite que otros ordenadores accedan a todos los puertos en los que escucha Shellglow, incluso cuando no hay ningún servidor en marcha.** Pulsa **Quitarla** para eliminar esa regla (Windows lo pide antes).

#### En Linux

Shellglow funciona con firewalld, ufw o nftables, y pide la contraseña del administrador cada vez. Con ufw, lee la lista de reglas de ufw y hace sus cambios en esa misma solicitud única: si ya tienes una regla propia para ese puerto, Shellglow la deja tal cual y no añade nada (si tu regla deniega o rechaza, el servidor indica **Bloqueado por una regla del cortafuegos que ya tienes**), y si ufw está desactivado, no se añade nada. Si no hay ningún cortafuegos activo, no se pide nada. Si el cortafuegos es uno que Shellglow no puede cambiar de forma segura, la página indica los puertos que tienes que permitir tú mismo.

@index: cortafuegos; Firewall de Windows Defender; administrador; regla de cortafuegos; red pública; ufw; firewalld

## HTTP {#servers-http}

**HTTP** comparte una carpeta como página web. Cualquiera que llegue a ella puede abrir la dirección en un navegador, ver la lista de archivos y descargarlos.

- **Carpeta**: la carpeta que se va a compartir.
- **Contraseña (nombre de usuario: shellglow)**: opcional. Sin ella, cualquiera que pueda acceder al servidor puede leer los archivos.
- **Puerto**: 8080 si se deja vacío.
- **Permitir que otros modifiquen archivos**: permite que otros suban archivos a la carpeta (con un programa que pueda enviarlos, como curl). Desactivado al principio.

En este ordenador, abre http://127.0.0.1:8080 en tu navegador para verla. Desde otro ordenador, usa la dirección que aparece después de **Se ejecuta en** (cambiando 0.0.0.0 por la dirección de red de este ordenador).

@index: servidor HTTP; servidor web; compartir carpeta; navegador; descargar archivos

## FTP {#servers-ftp}

**FTP** comparte una carpeta con programas FTP, como FileZilla o los gestores de archivos integrados en muchos sistemas. FTP no está cifrado: cualquiera en la red podría leer lo que pasa, incluidas las contraseñas.

- **Carpeta**: la carpeta que se va a compartir.
- **Contraseña (nombre de usuario: shellglow)**: opcional. Sin ella, cualquiera que pueda acceder puede iniciar sesión.
- **Puerto**: 21 si se deja vacío.
- **Permitir que otros modifiquen archivos**: permite que otros suban, renombren y eliminen en la carpeta. Desactivado al principio.

Cuando otros ordenadores pueden conectarse, los archivos viajan por los puertos de 50100 a 50199, que el cortafuegos deja entrar junto con el servidor. Consulta [El cortafuegos](#servers-firewall).

@index: servidor FTP; compartir carpeta; FileZilla; puertos pasivos; sin cifrar

## TFTP {#servers-tftp}

**TFTP** envía archivos a dispositivos de red, como switches, routers y teléfonos que cargan así su software o sus ajustes. No tiene contraseñas: cualquiera que llegue a él puede leer los archivos de la carpeta.

- **Carpeta**: la carpeta que contiene los archivos.
- **Puerto**: 69 si se deja vacío.
- **Permitir que otros modifiquen archivos**: permite que los dispositivos envíen archivos también a la carpeta (por ejemplo, una copia de la configuración de un switch). Desactivado al principio.

Para dar servicio a un dispositivo de tu red, activa primero [Permitir que otros equipos se conecten](#servers-share), y detén el servidor cuando el dispositivo ya tenga lo que necesita.

@index: servidor TFTP; firmware; configuración de switch; dispositivos de red; PXE

## SSH {#servers-ssh}

**SSH** comparte una carpeta por SFTP, la forma segura de mover archivos. Cualquier programa SFTP puede usarlo, incluido otro Shellglow.

- **Carpeta**: la carpeta que se va a compartir. Los demás solo ven esta carpeta.
- **Contraseña (nombre de usuario: shellglow)**: obligatoria; el servidor no arranca sin ella.
- **Puerto**: 22 si se deja vacío.
- **Permitir que otros modifiquen archivos**: permite que otros suban, renombren y eliminen. Desactivado al principio.

Mientras el servidor se ejecuta, su tarjeta muestra la **Huella de la clave del host**, con un botón para copiarla. Entrégasela a quien vaya a conectarse: su programa muestra la misma huella la primera vez, y eso le confirma que ha llegado a este ordenador.

Todo está cifrado, así que es la mejor opción para compartir archivos con alguien por una red en la que no confías del todo.

@index: servidor SSH; servidor SFTP; compartir archivos de forma segura; cifrado

## Telnet {#servers-telnet}

**Telnet** abre un terminal en este ordenador para quien inicie sesión, empezando en la carpeta elegida. No está cifrado: cualquiera en la red podría leer lo que se escribe y se muestra, incluidas las contraseñas.

- **Carpeta**: donde empieza el terminal.
- **Contraseña (nombre de usuario: shellglow)**: obligatoria; el servidor no arranca sin ella.
- **Puerto**: 23 si se deja vacío.

Quien inicie sesión puede ejecutar comandos como si fueras tú. Úsalo solo durante poco tiempo, en una red de confianza, para equipos antiguos que no admiten nada mejor.

@index: servidor Telnet; terminal remota; línea de comandos; sin cifrar

## Programador {#servers-scheduler}

**Programador** ejecuta comandos a horas fijas, como copias de seguridad, mientras esté iniciado.

- **Carpeta**: la carpeta en la que se ejecutan los comandos.
- La lista de debajo: **Un trabajo por línea: minuto, hora, día, mes, día de la semana y luego el comando**.

Por ejemplo, 30 2 1-31 1-12 0-6 seguido de un comando lo ejecuta todos los días a las 02:30. También puedes empezar una línea con una palabra en lugar de los cinco números: @hourly, @daily, @weekly, @monthly o @yearly, o @reboot para ejecutarlo una vez cuando arranque el programador. Los días de la semana empiezan en 0 (domingo).

Lo que hace cada comando se muestra en el cuadro de abajo. Los trabajos solo se escriben aquí, nunca se leen de un archivo. El programador no escucha en la red, así que el cortafuegos no interviene.

@index: programador; cron; trabajos programados; copias de seguridad; ejecutar a horas fijas

## DNS {#servers-dns}

**DNS** responde a preguntas sobre los nombres que indiques, y a ningún otro. Es útil para dar nombres sencillos a los dispositivos de una red pequeña.

- En la lista, escribe **Un nombre por línea: una dirección y después sus nombres**, por ejemplo: 192.168.1.10 nas files.
- **Puerto**: 53 si se deja vacío.

El texto que sigue a # en una línea se ignora, así que puedes añadir notas. Para que un dispositivo lo use, configura la dirección de este ordenador como su servidor DNS.

@index: servidor DNS; servidor de nombres; nombres locales; archivo hosts

## DHCP {#servers-dhcp}

**DHCP** asigna direcciones a los dispositivos de tu red cuando se conectan. Úsalo solo donde ningún router u otro servidor ya lo haga: dos de ellos dan a los dispositivos direcciones en conflicto.

Solo funciona con [Permitir que otros equipos se conecten](#servers-share) activado. Shellglow rellena valores razonables a partir de la dirección de este ordenador:

- **Primera dirección** y **Última dirección**: el rango que se asigna.
- **Máscara de red**: normalmente 255.255.255.0.
- **Concesión (minutos)**: cuánto tiempo conserva un dispositivo su dirección; 720 al principio.
- **Dirección de este ordenador**: la dirección desde la que responde el servidor.
- **Router** y **Servidores DNS**: opcionales; se dan a los dispositivos para que puedan llegar a otras redes y resolver nombres. Separa varios servidores DNS con comas.

Mientras se ejecuta, **Dispositivos** muestra cada dispositivo por su dirección de hardware (MAC), con su dirección y cuánto tiempo la conserva, o **ofrecido** mientras sigue decidiendo. Para darle siempre la misma dirección, consulta [Reservas DHCP](#servers-dhcp-reservations).

@index: servidor DHCP; direcciones IP; concesión; router; rango de direcciones

### Reservas DHCP {#servers-dhcp-reservations}

Una reserva hace que un dispositivo obtenga siempre la misma dirección, algo útil para impresoras, cámaras y similares.

- En la lista **Dispositivos**, pulsa **Reservar** junto a un dispositivo para conservar la dirección que tiene ahora.
- O pulsa **Reservas DHCP** para abrir la lista: escribe una **Dirección de hardware (MAC)** y una **Dirección**, y pulsa **Añadir**.

Un mensaje confirma, por ejemplo, que aa:bb:cc:dd:ee:ff **siempre obtiene** 192.168.1.50. Un servidor en marcha lo sabe de inmediato. Pulsa **Quitar** junto a una reserva para eliminarla, y **Hecho** para cerrar la lista.

@index: reservas DHCP; reservar dirección; IP estática; dirección fija; dirección MAC

## Prueba de velocidad {#servers-speed}

**Prueba de velocidad** mide la velocidad de la red entre dos ordenadores que tienen Shellglow.

1. En el primer ordenador, inicia **Prueba de velocidad** (con [Permitir que otros equipos se conecten](#servers-share) activado). Su puerto es el 5201 si se deja vacío.
2. En el segundo ordenador, abre **Prueba de velocidad** en la página **Servidores locales**, escribe la dirección del primero en **Medir hasta otro Shellglow** y pulsa **Medir**.

Al cabo de unos segundos aparece el resultado, por ejemplo 940.0 Mbit/s a 192.168.1.20, en un mensaje y en el cuadro de abajo. Detén el servidor del primer ordenador cuando termines.

@index: prueba de velocidad; velocidad de red; ancho de banda; iperf; Mbit/s

## NTP {#servers-ntp}

**NTP** indica a los dispositivos de la red la hora de este ordenador, para que sus relojes coincidan. Es útil para dispositivos en una red sin acceso a internet.

Hay poco que configurar: el **Puerto** es el 123 si se deja vacío. Apunta el ajuste de servidor de hora de los dispositivos a la dirección de este ordenador.

El **Estrato** indica a qué distancia está este reloj de un reloj de referencia: 1 es justo al lado de uno (un reloj GPS o atómico), y cada paso más lejos suma uno, hasta 15. Un dispositivo que puede llegar a varios servidores de hora prefiere el de estrato más bajo. Si se deja vacío, vale 10: este ordenador se anuncia como una fuente de hora modesta, para que los dispositivos que también llegan a un buen servidor de hora prefieran ese. Elige un número más bajo solo cuando el reloj de este ordenador esté bien ajustado por un buen servidor de hora y quieras que los dispositivos lo prefieran; un número fuera del rango de 1 a 15 no se acepta.

@index: servidor NTP; servidor de hora; reloj; sincronización horaria; estrato

## Syslog {#servers-syslog}

**Syslog** recoge los mensajes de registro que envían dispositivos, como routers, switches y cajas de almacenamiento.

- **Carpeta**: donde se guardan los mensajes, en el archivo syslog.log.
- **Puerto**: 514 si se deja vacío.

Los mensajes se muestran en el cuadro de abajo conforme llegan, y se añaden a syslog.log, que se limita a un máximo de 64 MB. Configura cada dispositivo para que envíe sus registros a la dirección de este ordenador.

@index: servidor syslog; registros de dispositivos; recopilador de registros; syslog.log
