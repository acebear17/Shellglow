# Herramientas {#tools}

La página **Herramientas** reúne pequeñas comprobaciones de red y ayudas para archivos. Ábrela desde la barra de la izquierda. Las herramientas aparecen listadas a la izquierda; haz clic en una para usarla.

La mayoría de herramientas funcionan igual:

1. Rellena el campo o los campos de la parte superior. El texto gris de cada campo indica lo que pide.
2. Pulsa **Iniciar** (o Intro en un campo).
3. Lee la respuesta en el cuadro grande de debajo, donde aparece **Los resultados aparecen aquí.**

Mientras una herramienta trabaja, el botón dice **Detener**: púlsalo para abandonar. Iniciar otra herramienta también detiene la anterior. Puedes seleccionar y copiar los resultados como cualquier texto.

Algunas herramientas funcionan de forma distinta: la [Calculadora de subredes](#tools-subnet) tiene su propio botón **Calcular**, y [Comparar archivos](#tools-compare-files) y [Comparar carpetas](#tools-compare-folders) tienen un botón **Comparar** y pueden acceder a archivos de tus servidores.

Tu organización puede desactivar el escaneo de puertos, el escaneo de red y Wake-on-LAN. Si lo ha hecho, la herramienta se rechaza con un mensaje. Consulta [Reglas de tu organización](#policies).

Escanea solo equipos y redes que sean tuyos o para los que tengas permiso de comprobación.

@index: herramientas; herramientas de red; herramientas de archivos; página de herramientas; Detener; Iniciar

## Escaneo de puertos {#tools-ports}

**Escaneo de puertos** averigua qué puertos de un equipo aceptan conexiones, es decir, qué servicios ofrece.

- En el primer campo, escribe el **Host**: un nombre o una dirección.
- En el segundo, escribe los puertos que quieres probar. Déjalo vacío para probarlos todos (1-65535), o indica una lista como 22,80,443 o un rango como 8000-8100. Puedes mezclar ambos: 22,80,8000-8100.

La respuesta empieza con la dirección y el tiempo que tardó, después indica cuántos puertos están **abiertos**, **cerrados** o **silenciosos** (silencioso significa que nadie respondió, normalmente porque un cortafuegos descarta el intento). Luego se listan los puertos abiertos con el nombre habitual de su servicio, cuando se conoce, y la rapidez con la que respondieron.

Un escaneo completo de todos los puertos puede tardar un rato; pulsa **Detener** si ya has visto suficiente.

@index: escaneo de puertos; puertos abiertos; escáner de puertos; servicios; escanear host

## Escaneo de red {#tools-network}

**Escaneo de red** busca los equipos y dispositivos que están encendidos en una red.

Escribe las direcciones que quieres revisar, por ejemplo:

- una red completa: 192.168.1.0/24;
- un rango: 10.0.0.1-10.0.0.50, o la forma corta 10.0.0.1-50;
- una sola dirección, o varias de estas separadas por comas.

Se pueden cubrir hasta 65.536 direcciones a la vez. Para averiguar quién está, Shellglow hace ping a cada dirección con el ping de tu sistema y, al mismo tiempo, prueba unos cuantos puertos habituales (como 22, 80, 443, 445 y 3389). Un equipo que responde de cualquiera de las dos formas aparece como **activo**, aunque rechace la conexión: un rechazo también demuestra que está ahí.

Junto a las direcciones, elige el **Tipo de escaneo**:

- **Escaneo por ping**: solo averigua qué equipos están activos. No se prueba ningún puerto.
- **Escaneo rápido**: además prueba rápidamente los 100 puertos TCP más comunes de cada equipo encontrado.
- **Escaneo normal** (el que viene elegido al principio): prueba 1.000 puertos TCP comunes en cada equipo encontrado, a un ritmo normal.
- **Escaneo intenso**: prueba rápidamente todos los puertos TCP (1-65535), consulta 13 servicios UDP comunes (como DNS, NTP, SNMP, NetBIOS, SSDP y mDNS), lee lo que cada puerto abierto dice de sí mismo, y deduce el sistema que ejecuta cada equipo. Una pequeña advertencia bajo las direcciones recuerda que puede tardar mucho.

La respuesta indica cuántas direcciones respondieron y luego lista cada una con su dirección de hardware (MAC) y el fabricante de su tarjeta de red, cuando se conocen. Salvo en un escaneo por ping, a continuación aparecen los puertos abiertos de cada equipo, con el nombre habitual del servicio, y cuántos puertos estaban **cerrados** o **silenciosos**. Mientras un escaneo trabaja, el cuadro de resultados muestra hasta dónde ha llegado; pulsa **Detener** en cualquier momento.

Sobre UDP: Shellglow envía a cada servicio UDP una pregunta a la que normalmente responde. Un puerto se considera **abierto** solo cuando llega una respuesta. Cuando el equipo dice que allí no escucha nada, el puerto está cerrado y no se lista. Cuando no llega nada en absoluto, el puerto aparece como **abierto|filtrado (sin respuesta)**: puede estar abierto, o un cortafuegos puede haber descartado la pregunta. Los demás puertos UDP no se prueban, porque sin respuesta no se pueden distinguir.

La suposición del sistema se basa en la respuesta al ping (Linux y macOS suelen responder con un tiempo de vida de 64, Windows con 128, y muchos routers e impresoras con 255) o, si no hay respuesta, en los puertos que solo abre Windows. Es una pista, no una prueba.

@index: escaneo de red; encontrar dispositivos; rango IP; escaneo de subred; dirección MAC; quién está en la red; escaneo por ping; escaneo rápido; escaneo normal; escaneo intenso; escaneo UDP; tipo de escaneo

## Prueba de alcance {#tools-reach}

**Prueba de alcance** comprueba si se puede llegar a un equipo por un puerto concreto, y lo rápido que responde.

- En el primer campo, escribe el **Host**.
- En el segundo, escribe el puerto. Déjalo vacío para usar el 443 (páginas web seguras); usa el 22 para probar SSH.

Shellglow intenta conectarse cuatro veces, con un segundo de diferencia. Una conexión que el equipo rechaza también cuenta como respuesta: significa que el equipo está ahí. La respuesta indica cuántos intentos fueron respondidos, y los tiempos más rápido, medio y más lento en milisegundos.

Esta prueba usa conexiones normales en lugar de los mensajes de ping que algunas redes bloquean, así que funciona incluso donde el ping no.

@index: prueba de alcance; ping; latencia; ¿está activo el servidor?; tiempo de respuesta

## Consulta de nombres {#tools-lookup}

**Consulta de nombres** pregunta al sistema de nombres (DNS) por un nombre o una dirección.

Escribe un **Nombre o dirección** y pulsa **Iniciar**.

- Para un nombre, como example.org, ves las direcciones a las que apunta, seguidas de otros registros que tiene: alias (CNAME), servidores de correo (MX), servidores de nombres (NS), registros de texto (TXT) y los datos de la zona (SOA). Cada uno viene con su tiempo de vida, en segundos.
- Para una dirección, ves el nombre al que pertenece (PTR), si tiene uno.

Las consultas se envían al primer servidor DNS que este equipo tenga configurado.

@index: consulta de nombres; DNS; nslookup; dig; registro MX; búsqueda inversa

## Tiempos web {#tools-web}

**Tiempos web** mide cuánto tarda un servidor web en responder, paso a paso.

Escribe una dirección como http://example.org (o simplemente example.org) y pulsa **Iniciar**. Shellglow lo pide cuatro veces, y cada línea muestra:

- el código de estado de la respuesta (200 significa que todo va bien);
- **búsqueda**: tiempo para encontrar la dirección del servidor;
- **conexión**: tiempo para conectarse;
- **primer byte**: tiempo hasta que el servidor empezó a responder;
- **total**: el tiempo completo.

En las direcciones que empiezan por https://, solo se mide la búsqueda y la conexión al servidor.

@index: tiempos web; HTTP; tiempo de respuesta; velocidad de un sitio web; primer byte

## Whois {#tools-whois}

**Whois** indica a nombre de quién está registrado un nombre de dominio o una dirección, y cuándo, tal como lo registran las entidades registradoras.

Escribe un **Dominio**, como example.org, o una dirección, y pulsa **Iniciar**. La respuesta muestra el texto que devolvió cada servidor whois, bajo una línea que empieza por # y que indica el servidor. Algunas consultas pasan por más de un servidor, así que puedes ver varias partes.

Lo que muestra cada registro varía mucho: muchos ocultan los datos personales del titular.

@index: whois; titular del dominio; registrador; registro de dominio

## Despertar un equipo {#tools-wake}

**Despertar un equipo** envía un mensaje de Wake-on-LAN para encender un equipo que está en suspensión o apagado, si está configurado para permitirlo.

- En el primer campo, escribe la dirección de hardware (MAC) del equipo, como AA:BB:CC:DD:EE:FF.
- En el segundo, puedes escribir la dirección de difusión de la red, como 192.168.1.255. Déjalo vacío para usar 255.255.255.255.

Pulsa **Iniciar**. La respuesta confirma a dónde se envió el mensaje. Shellglow no puede saber si el equipo se despertó de verdad: prueba una [Prueba de alcance](#tools-reach) un minuto después.

El equipo debe tener activado Wake-on-LAN en sus propios ajustes, y normalmente tiene que estar en la misma red que tú.

@index: Wake-on-LAN; WOL; despertar equipo; paquete mágico; dirección MAC; encender a distancia

## Calculadora de subredes {#tools-subnet}

**Calculadora de subredes** calcula los detalles de una red a partir de su dirección.

- En **Dirección IP o CIDR**, escribe una dirección con su tamaño, como 10.0.0.0/22, o solo una dirección.
- Si escribiste un tamaño después de la barra, **Máscara de subred** se rellena sola y aparece en gris. Si no, escribe la máscara, como 255.255.252.0.

Pulsa **Calcular**. La respuesta muestra la red en formato CIDR, su máscara de subred, la dirección de red, la primera y la última dirección que pueden usar los dispositivos, la dirección de difusión, y cuántas direcciones utilizables tiene. Las redes muy pequeñas (una sola dirección o un par) muestran solo lo que les corresponde.

Las direcciones IPv6 también funcionan.

@index: calculadora de subredes; CIDR; máscara de subred; máscara de red; dirección de difusión; rango IP

## Puertos abiertos aquí {#tools-listening}

**Puertos abiertos aquí** lista las conexiones de red de este equipo, incluidos los puertos en los que escucha.

No hay nada que rellenar: pulsa **Iniciar**. Cada línea muestra el protocolo (TCP o UDP), la dirección y el puerto locales, la dirección del otro extremo en una conexión activa, el estado de la conexión y el número del programa que la posee.

Para averiguar a qué programa pertenece un número, búscalo con [Programas en ejecución](#tools-programs).

@index: puertos abiertos aquí; netstat; puertos en escucha; conexiones; puertos locales

## Programas en ejecución {#tools-programs}

**Programas en ejecución** lista los programas que se están ejecutando en este equipo.

Escribe parte de un nombre en **Filtrar** para ver solo los programas que coinciden, o déjalo vacío para verlos todos, y luego pulsa **Iniciar**. Cada línea muestra el número del programa (su id de proceso), su nombre, cuánta memoria usa y el usuario con el que se ejecuta.

Esto muestra solo los programas de este equipo. Para ver los de un servidor, usa su terminal.

@index: programas en ejecución; procesos; lista de tareas; id de proceso; uso de memoria

## Este equipo {#tools-computer}

**Este equipo** muestra un resumen del equipo en el que se ejecuta Shellglow. Pulsa **Iniciar**; no hay nada que rellenar.

Ves su nombre, el sistema operativo y su versión, el tipo de máquina, el procesador, la memoria (con cuánta está libre), y cuánto tiempo lleva en marcha desde el último arranque, seguido de más detalles que informa el sistema.

Resulta útil cuando alguien que te ayuda pregunta qué equipo tienes.

@index: este equipo; información del sistema; hardware; procesador; memoria; tiempo de actividad

## Comparar archivos {#tools-compare-files}

**shellglow --compare-files "a 1" "b 2"** · **shellglow --compare-folders a b**

Las dos rutas son locales y empiezan en la carpeta desde la que ejecutaste el comando, salvo que sean absolutas. **--compare-files** muestra los dos archivos uno al lado del otro en una pestaña (consulta [Comparar archivos](#files-compare)); **--compare-folders** abre [Comparar carpetas](#tools-compare-folders).

**Comparar archivos** muestra las diferencias entre dos archivos de texto, que pueden estar en este equipo o en tus servidores.

Para cada lado:

1. Elige dónde está el archivo en la lista situada encima de su campo: **Este equipo**, o uno de tus hosts guardados de SSH, SFTP, FTP, S3, WebDAV, Azure Blob Storage o Google Cloud Storage.
2. Escribe la ruta del archivo, o pulsa **Examinar** (el botón de carpeta) para elegirlo.

Pulsa **Comparar**. Si los archivos son iguales, la respuesta es un único =. Si no, ves las líneas cambiadas en el formato unificado habitual: las líneas que empiezan por - están solo en el primer archivo, las que llevan + solo en el segundo, con unas pocas líneas sin cambios alrededor de cada cambio como contexto.

Se pueden comparar archivos de hasta 16 MB. Cuando los archivos difieren demasiado, una nota indica que algunos cambios se muestran como bloques más grandes de lo que realmente son.

**Lado a lado** abre los mismos dos archivos en una pestaña, uno junto al otro, con las líneas que difieren marcadas y teclas para ir de un cambio a otro. Consulta [Comparar archivos](#files-compare).

@index: comparar archivos; diff; diferencias; comparación de texto; archivo en servidor; lado a lado

## Comparar carpetas {#tools-compare-folders}

**Comparar carpetas** muestra qué archivos difieren entre dos carpetas, en este equipo o en tus servidores.

Elige un lugar y una carpeta para cada lado, como en [Comparar archivos](#tools-compare-files), y pulsa **Comparar**. Cada archivo que no es igual en ambos lados aparece listado con una marca:

- ≠ el archivo está en las dos carpetas pero difiere;
- ← está solo en la primera carpeta;
- → está solo en la segunda carpeta;
- ? Shellglow no pudo determinarlo.

Los archivos iguales no se listan. Si todo coincide, la respuesta es un único =.

Para ver qué cambió dentro de un archivo, compáralo con [Comparar archivos](#tools-compare-files).

@index: comparar carpetas; diferencias entre carpetas; comprobación de sincronización; archivos que faltan

## Archivos duplicados {#tools-duplicates}

**Archivos duplicados** encuentra archivos con exactamente el mismo contenido dentro de una carpeta y sus subcarpetas, aunque sus nombres sean distintos.

Escribe la **Carpeta** (en este equipo), o pulsa **Examinar** (el botón de carpeta) para elegirla, y pulsa **Iniciar**. Cada grupo de archivos idénticos se muestra con su tamaño, seguido de los archivos que contiene, uno por línea.

Los archivos vacíos y todo lo que hay dentro de las carpetas .git se dejan fuera. Shellglow solo lista los duplicados: nunca borra nada. Decide tú qué copias conservar.

@index: archivos duplicados; encontrar duplicados; archivos idénticos; espacio libre en disco

## Buscar en archivos {#tools-find}

**Buscar en archivos** busca el texto de todos los archivos de una carpeta y sus subcarpetas.

- En el primer campo, escribe la **Carpeta** de este equipo, o pulsa **Examinar** (el botón de carpeta) para elegirla.
- En el segundo, escribe el **Texto** que buscas.

Pulsa **Iniciar**. Cada coincidencia se muestra como la ruta del archivo y el número de línea, seguido de la propia línea. Las mayúsculas y las minúsculas no importan, y el texto se busca tal como lo escribiste (no es un patrón).

@index: buscar en archivos; buscar texto; grep; carpeta de búsqueda

## Convertir texto {#tools-convert}

**Convertir texto** muestra un fragmento de texto en varias formas a la vez. Escribe el **Texto** y pulsa **Iniciar** para ver:

- **base64**: el texto codificado en Base64. Si lo que escribiste ya estaba en Base64, la línea de debajo lo muestra decodificado;
- **hex**: cada byte como dos dígitos hexadecimales;
- **url**: el texto preparado para una dirección web;
- **md5**, **sha1** y **sha256**: sumas de comprobación del texto;
- **uuid**: un nuevo identificador único aleatorio, distinto cada vez.

@index: convertir texto; base64; hex; codificar URL; suma de comprobación; SHA-256; MD5; UUID
