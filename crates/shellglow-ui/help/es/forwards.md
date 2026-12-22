# Redirección de puertos {#forwards}

La redirección de puertos envía tráfico de red a través de una conexión SSH. Te permite **llegar a un servicio del otro extremo como si estuviera aquí**: una base de datos que solo ve el servidor, una página web de una red interna, o al revés.

En la página **Redirección**, cada redirección se guarda como una regla, lista para iniciarse con un clic. Elige **Nueva regla** para crear una. La regla pide:

- el tipo de redirección: **Local**, **Remota** o **Dinámica** (se explican en las páginas siguientes);
- un **Nombre**, para reconocerla;
- **A través de**: el host SSH por el que pasa el tráfico;
- las direcciones y los puertos, que dependen del tipo;
- **Iniciar con Shellglow**, para que se inicie por sí sola (consulta [Inicio automático](#forwards-auto)).

Elige **Guardar**. La regla aparece en la lista, descrita en una línea breve como **localhost:8080 → web → db.internal:5432**.

Haz clic en **Iniciar** para abrir el túnel. Shellglow se conecta al host si todavía no lo está, y pide una contraseña si la necesita. Mientras una redirección funciona, tiene un punto verde y dice **Escuchando en el puerto** seguido del puerto. Haz clic en **Detener** para cerrarla. Una redirección también se detiene cuando termina su conexión con el host.

Cada regla también tiene los botones **Duplicar** y **Quitar**. Haz clic en una regla para cambiarla.

También puedes crear redirecciones al conectarte: la conexión rápida entiende **-L**, **-R** y **-D**, como en **ssh -L 8080:db.internal:5432 anna@web**.

@index: redirección de puertos; túnel; túnel SSH; regla de redirección; Nueva regla; Iniciar; Detener

## Redirección local {#forwards-local}

Elige **Local: abrir aquí un servicio lejano** cuando un servicio es accesible desde el servidor pero no desde tu equipo.

Por ejemplo, una base de datos en **db.internal**, puerto 5432, solo es accesible desde el servidor **web**:

1. Elige **Nueva regla**, y luego **Local: abrir aquí un servicio lejano**.
2. En **A través de**, elige **web**.
3. En **Dirección en este equipo**, deja la dirección vacía y escribe un **Puerto** libre, como 5432 o 15432.
4. En **Va a**, escribe **db.internal** y su **Puerto**, 5432.
5. Elige **Guardar** y luego **Iniciar**.

Ahora apunta tu programa a **localhost** y al puerto que elegiste en el paso 3. Shellglow lleva el tráfico a través de **web** hasta la base de datos.

Cuando **Dirección en este equipo** está vacía, solo este equipo puede usar la redirección. Escribir otra dirección de este equipo permitiría que otros equipos de tu red también la usen, y tu organización puede no permitirlo (consulta [Lo que puede limitar tu organización](#forwards-policy)).

@index: redirección local; -L; llegar a una base de datos; localhost; Va a; Dirección en este equipo

## Redirección remota {#forwards-remote}

Elige **Remota: abrir aquí un servicio hacia el otro extremo** para hacer lo contrario: dejar que el servidor llegue a un servicio de tu lado.

Por ejemplo, para que el servidor **web** llegue a un sitio web de prueba que se ejecuta en tu equipo, en el puerto 3000:

1. Elige **Nueva regla**, y luego **Remota: abrir aquí un servicio hacia el otro extremo**.
2. En **A través de**, elige **web**.
3. En **Dirección en el servidor**, deja la dirección vacía y escribe el **Puerto** en el que debe escuchar el servidor, como 8080. Un puerto 0 deja que el servidor elija uno.
4. En **Va a**, escribe **localhost** y **3000**.
5. Elige **Guardar** y luego **Iniciar**.

Ahora los programas del servidor pueden abrir **localhost:8080** y llegar a tu sitio web.

Con **Dirección en el servidor** vacía, el puerto solo está abierto para el propio servidor. Que otros equipos puedan llegar a él depende también de cómo esté configurado el servidor SSH.

@index: redirección remota; túnel inverso; -R; Dirección en el servidor; exponer un servicio local

## Redirección dinámica {#forwards-dynamic}

Elige **Dinámica: un proxy SOCKS** para crear un proxy en tu equipo que envía cada conexión a través del servidor. Es útil para navegar por una red interna como si estuvieras sentado en el servidor.

1. Elige **Nueva regla**, y luego **Dinámica: un proxy SOCKS**.
2. En **A través de**, elige el host.
3. En **Dirección en este equipo**, deja la dirección vacía y escribe un **Puerto**, como 1080.
4. Elige **Guardar** y luego **Iniciar**.

Aquí no hay **Va a**: cada programa decide adónde va. Configura tu navegador u otro programa para que use un proxy SOCKS5 en **localhost**, puerto 1080. Los nombres se resuelven en el otro extremo, así que los nombres internos también funcionan.

Un programa que se conecta al proxy y luego no dice nada se cierra tras unos segundos.

@index: redirección dinámica; proxy SOCKS; SOCKS5; -D; navegar a través del servidor

## Inicio automático {#forwards-auto}

Activa **Iniciar con Shellglow** en una regla, y esa redirección se inicia por sí sola cada vez que Shellglow se inicia. Si no puede iniciarse, por ejemplo porque no se puede llegar al host, Shellglow te lo indica con un mensaje que menciona la regla.

Las redirecciones siguen funcionando mientras la ventana está cerrada si Shellglow sigue en la bandeja del sistema (consulta [La bandeja del sistema y el cierre](#start-tray)).

Una redirección necesita su conexión con el host. Si el host pide una contraseña cada vez, Shellglow te la pide cuando la redirección se inicia. Para iniciarla sin que te lo pida, guarda la contraseña en [la bóveda](#vault), o usa una clave (consulta [Iniciar sesión](#hosts-sign-in)).

Tu organización puede impedir que las redirecciones se inicien solas. En ese caso, las inicias con **Iniciar** como de costumbre.

@index: iniciar automáticamente; Iniciar con Shellglow; inicio automático; redirecciones al arrancar

## Lo que puede limitar tu organización {#forwards-policy}

Si tu organización gestiona Shellglow, puede limitar la redirección de puertos (consulta [Directivas de la organización](#policies)):

- Puede desactivar la redirección de puertos. Al iniciar una redirección, se indica que tu organización desactivó la redirección de puertos.
- Puede permitir redirecciones solo en la propia dirección de este equipo. Una regla que escucha en cualquier otra dirección se rechaza, indicando que tu organización solo permite redirecciones en la propia dirección de este equipo. Deja la dirección vacía, o usa 127.0.0.1, y funcionará.
- Puede impedir que las redirecciones se inicien solas con Shellglow.

Los programas de IA también pueden iniciar y detener redirecciones, pero solo si les permites actuar (consulta [Acceso de IA](#ai)).

@index: directiva; organización; redirección desactivada; solo bucle local; ajustes gestionados
