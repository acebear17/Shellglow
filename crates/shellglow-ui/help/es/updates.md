# Actualizaciones {#updates}

Shellglow puede buscar, comprobar e instalar versiones nuevas por sí solo, desde las versiones publicadas del proyecto en GitHub. No se abre nada en tu navegador.

- Una vez al día, empezando unos veinte segundos después de abrir Shellglow, busca una versión nueva. El inicio nunca espera a esta comprobación.
- Cuando hay una, aparece en la barra de título un botón **Actualizar a** con el número de la nueva versión.
- Nunca se ofrecen las versiones de prueba ni las versiones anteriores a la tuya.

Lo único que se envía es el nombre y la versión de Shellglow. Para desactivar la comprobación diaria, abre **Ajustes**, **Actualizaciones** y desactiva **Buscar actualizaciones**; a partir de entonces Shellglow no pregunta nada a GitHub.

#### Se comprueba antes de usarla

Cada versión viene con una lista de las sumas de comprobación de sus archivos, firmada por el proyecto. Shellglow conserva un archivo descargado solo si coincide con esa lista, y rechaza una versión cuya firma no se verifica. Una descarga dañada o cambiada nunca se instala. Una compilación de Shellglow que no puede verificar la firma solo ofrece la descarga, para que la instales tú.

@index: actualizaciones; nueva versión; buscar actualizaciones; GitHub; versión publicada; Actualizar a

## Comprobar e instalar {#updates-install}

Para comprobar ahora, abre **Ajustes**, luego **Acerca de**, y pulsa **Buscar actualizaciones**. **Esta es la versión más reciente.** indica que no hay nada más nuevo.

Cuando se ofrece una actualización, pulsa **Actualizar a** (en la barra de título o en la página **Acerca de**). Aparece una ventana que muestra la versión que tienes, las novedades y el archivo que se descargaría. Elige:

- **Instalar (cierra Shellglow)**: descarga, comprueba e instala la versión. Shellglow se cierra y se vuelve a abrir como la nueva versión.
- **Descargar**: guarda el archivo en tu carpeta de Descargas, para que lo instales tú. **Mostrar en la carpeta** lo abre.
- **Omitir esta versión**: esta versión no se vuelve a ofrecer; lo hará una posterior.
- **Recordármelo más tarde**: vuelve a preguntar dentro de un día.

Mientras trabaja, la ventana muestra **Descargando y verificando…** con una barra de progreso; **Cancelar** la detiene.

#### Con sesiones abiertas

Si hay sesiones todavía conectadas, Shellglow no las cierra sin preguntarte. Ofrece **Cerrar sesiones e instalar**, o **Ahora no** para seguir trabajando e instalar más tarde. Si Shellglow está bloqueado, la actualización espera hasta que lo desbloquees.

#### Cómo se instala

- En Windows, el instalador de Windows reemplaza Shellglow y después lo vuelve a abrir. Si Windows necesita reiniciar para terminar, Shellglow lo indica. Si la actualización necesita una versión de Visual C++ de Microsoft más reciente que la del equipo, no se instala y conservas la versión que tenías. Shellglow lo indica, y **Descargar** obtiene Visual C++ de Microsoft con tu navegador. Para instalarlo hace falta un administrador.
- En Debian, Ubuntu, Fedora, RHEL y openSUSE, el gestor de paquetes del sistema la instala, después de pedirte la contraseña del sistema.
- En macOS, Shellglow no puede reemplazarse a sí mismo. **Descargar** guarda la nueva imagen de disco una vez comprobada; sal de Shellglow, abre la imagen de disco y arrastra Shellglow a **Aplicaciones**. macOS puede pedirte que lo vuelvas a permitir, y pide una vez tu contraseña de inicio de sesión para la bóveda.
- En el Flatpak, Shellglow tampoco puede reemplazarse a sí mismo. **Descargar** guarda el nuevo paquete una vez comprobado; instálalo con **flatpak install --user** seguido del archivo, luego sal de Shellglow (también desde la bandeja, si sigue ahí) y vuelve a abrirlo.
- Una copia que no se instaló con un instalador (descomprimida a mano, por ejemplo) no puede reemplazarse a sí misma: descarga el archivo y actualízala de la misma forma en que la instalaste.

Si la instalación falla, conservas la versión que tenías.

#### Instalar sobre un Shellglow abierto

Si ejecutas tú mismo un instalador de Windows (MSI) mientras Shellglow está abierto, pregunta si debe cerrar Shellglow y volver a abrirlo después. Si hay sesiones, transferencias o servidores en ejecución, Shellglow te pregunta antes de cerrarse. Si lo dejas abierto, Windows podría necesitar un reinicio para terminar.

@index: instalar actualización; Descargar; Omitir esta versión; Recordármelo más tarde; Cerrar sesiones e instalar; Ahora no

## Actualizaciones gestionadas por tu organización {#updates-managed}

Cuando tu organización gestiona Shellglow, decide cuándo actualizarlo, así que Shellglow no se actualiza por sí solo. La página **Acerca de** muestra entonces **Las actualizaciones las gestiona tu organización**, y no se comprueba ni se descarga nada.

Esto ocurre cuando:

- una directiva gestionada de tu organización desactiva **Buscar actualizaciones** (consulta [Directivas de la organización](#policies)), o
- Shellglow se instaló para todos los usuarios en un equipo con Windows.

Las demás directivas, sobre cualquier otra cosa, no cambian las actualizaciones. Pregunta a tu servicio de asistencia cuando necesites una versión más nueva.

@index: actualizaciones gestionadas; Las actualizaciones las gestiona tu organización; organización; instalación para todo el equipo
