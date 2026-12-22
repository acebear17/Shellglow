# Directivas de la organización {#policies}

Una organización puede configurar Shellglow para las personas que lo usan: elegir ajustes para ellas, bloquear algunos, limitar lo que pueden hacer los programas de IA, dar una lista de hosts y añadir su propio nombre y logotipo. Estas decisiones se llaman directivas. Un administrador las establece, nunca desde dentro de Shellglow.

Hay dos tipos:

- Las directivas **gestionadas** deciden un ajuste. Aparece **Gestionado por tu organización** (o **Gestionado por** y su nombre), y no se puede cambiar en Shellglow.
- Las directivas **recomendadas** solo eligen el valor inicial. El ajuste muestra **Recomendado por tu organización**, y todavía puedes cambiarlo en **Ajustes**. **Usar el recomendado** vuelve a él.

Las directivas se pueden establecer para todo el equipo o para una sola persona. Casi todos los ajustes de Shellglow se pueden establecer mediante directivas, y algunos, como las reglas de la bóveda o la lista de gestores de contraseñas permitidos, solo mediante directivas.

Una organización también puede desactivar funciones completas: la redirección, los fragmentos, las macros, los scripts y la apertura de archivos por SFTP. Sus botones aparecen entonces atenuados, y la página o el botón lo indican junto con quién lo decidió. Lo que guardaste se mantiene.

Un valor que Shellglow no puede usar (fuera de rango, mal escrito, un logotipo demasiado grande) se ignora y aparece como tal en la lista. Nunca impide que Shellglow se inicie.

Solo una directiva gestionada que desactive las actualizaciones impide que Shellglow se actualice por sí mismo; las demás directivas dejan las actualizaciones como están. Consulta [Actualizaciones gestionadas por tu organización](#updates-managed).

@index: directivas; organización; gestionadas; recomendadas; administrador; Gestionado por tu organización; Directiva de grupo

## Qué valor se aplica {#policies-order}

Shellglow usa el primero de estos que esté establecido:

1. Directiva gestionada para el equipo.
2. Directiva gestionada para la persona.
3. Tu propio ajuste.
4. Directiva recomendada para el equipo.
5. Directiva recomendada para la persona.
6. El valor predeterminado de Shellglow.

#### El acceso de IA es diferente

Para el acceso de IA, todas las directivas gestionadas que estén establecidas se aplican a la vez, y cada una solo puede hacer las cosas más estrictas que tu propio ajuste: un **Permiso de IA máximo** menor, menos programas, hosts, herramientas o carpetas de IA, más comandos que la IA nunca puede ejecutar, o un tiempo menor antes de que el acceso de IA se desactive solo. La directiva puede desactivar el acceso de IA, pero nunca activarlo: solo tú puedes activarlo. Una regla que no se puede leer desactiva el acceso de IA. Consulta [Reglas](#ai-rules).

Lo mismo ocurre con lo que hacen los programas de IA por su cuenta:

- **Cuánto hacen los programas de IA por su cuenta** (ai_access.autonomy): como directiva, este es el perfil más alto que puede usar la gente, también cuando eleva uno durante un tiempo. Los valores son **assisted**, **semi** y **full**.
- Elevar un perfil durante un tiempo (ai_access.elevation_allowed, no se muestra en Ajustes): la directiva puede prohibirlo, pero nunca permitirlo. **Elevar un perfil durante como máximo (minutos)** (ai_access.elevation_minutes) solo puede hacerse más corto.
- Los límites (ai_access.window_minutes, ai_access.max_changes_per_window, ai_access.max_changes_per_minute, ai_access.max_failures y ai_access.max_hosts): cada uno solo puede hacerse más pequeño.
- Formas en que pueden trabajar los programas de IA (ai_access.session_handling_allowed, no se muestra en Ajustes): cuáles de **background**, **dedicated** y **ask** puede elegir la gente en **Gestión de sesiones de IA**. Omite **background** para que se muestre cada comando. Deja solo **dedicated** para dar a cada programa una pestaña propia. Cuando la elección de una persona no aparece en la lista, se usa la forma más visible de las listadas: dedicated, luego ask y luego background. Incluye **background** o **dedicated** junto con **ask**: **ask** por sí solo no deja nada que elegir, y entonces los programas de IA no pueden ejecutar comandos ni fragmentos.
- **Permitir que comparta mis terminales con programas de IA** (ai_access.share_terminals): la directiva puede desactivarlo, nunca activarlo.

Los demás ajustes de las terminales de IA (ai_terminals.handling, ai_terminals.focus_new, ai_terminals.reuse, ai_terminals.keep_open y ai_terminals.activity_marks) siguen el orden habitual de arriba. Consulta [Perfiles](#ai-profile), [Límites y pausa](#ai-limits) y [Dónde trabajan los programas de IA](#ai-where).

Alguien que usó el acceso de IA antes de que existieran los perfiles, y que no ha elegido ninguno, trabaja sin perfil y sin límites. Para esa persona, el perfil más alto de una directiva se aplica de inmediato, y un límite de una directiva gestionada se aplica siempre. Una recomendada no se aplica hasta que elija un perfil.

Una directiva recomendada solo hace el valor inicial más estricto, y puedes cambiarlo.

Algunas listas de seguridad funcionan igual, como los algoritmos SSH que Shellglow puede ofrecer: la directiva solo puede quitar elementos de ellas.

#### Los valores deben ser exactos

Los valores deben escribirse exactamente como los muestra la explicación de la directiva: la ortografía, los guiones, los guiones bajos y las mayúsculas y minúsculas cuentan. En una lista con valores fijos, una entrada incorrecta hace que Shellglow ignore toda la directiva, no solo esa entrada. Entonces la directiva no tiene efecto, así que lo que pretendía limitar no queda limitado. Las demás directivas y tus propios ajustes siguen aplicándose, y Shellglow se inicia igualmente.

Claude es donde más fácil resulta equivocarse:

- **Programas de IA permitidos** (ai_access.allowed_programs): **claude-code** es Claude Code, y **claude** es Claude Desktop.
- **Aplicaciones de IA que puede usar AI Assist** (ai_assist.allowed_providers): **claude_code** es Claude Code. Claude Desktop no está disponible ahí.

Por ejemplo, para que solo Claude Code y Codex lleguen a Shellglow mediante MCP, establece **Programas de IA permitidos** en **claude-code** y **codex**, cada uno en su propia línea, y desactiva **Permitir asistentes en la web** (ai_access.web_allowed): la lista no limita a los asistentes de la web. Después comprueba que ambas directivas aparecen como **En vigor**, no como **Ignorada**: consulta [Ver las directivas en vigor](#policies-see).

Eso no limita AI Assist, que tiene su propia lista (ai_assist.allowed_providers) y se puede desactivar (ai_assist.enabled). Los programas se distinguen por una clave en sus propios ajustes, que puede leer otro software que ejecutes: la lista deja fuera los programas no aprobados, pero no protege frente a software hostil.

El perfil y las formas en que pueden trabajar los programas de IA también tienen valores fijos: **assisted**, **semi** y **full** para ai_access.autonomy, y **background**, **dedicated** y **ask** para ai_access.session_handling_allowed. Un valor escrito de otra forma, como semi-autonomous, hace que Shellglow ignore esa directiva, y entonces no limita nada.

@index: precedencia; qué valor se aplica; directiva de equipo; directiva de usuario; directiva de acceso de IA; solo más estricta; valores exactos; directiva mal escrita; claude-code; claude_code; perfil más alto; directiva de límites de IA; ai_access.autonomy; ai_access.session_handling_allowed

## En Windows {#policies-windows}

En Windows, las directivas se guardan en el registro:

- Gestionadas, para el equipo: **HKEY_LOCAL_MACHINE\SOFTWARE\Policies\Shellglow**.
- Gestionadas, para la persona: **HKEY_CURRENT_USER\SOFTWARE\Policies\Shellglow**.
- Recomendadas: la clave **Recommended** dentro de cada una de estas.

Cada valor recibe el nombre de la clave del ajuste (por ejemplo, **updates.check**). Los valores de activado y desactivado, y los números, son valores DWORD (1 es activado, 0 es desactivado); el texto es REG_SZ; una lista es REG_MULTI_SZ.

Shellglow incluye una plantilla administrativa, **shellglow.admx** con su **.adml** en inglés, de modo que las directivas se pueden establecer con Directiva de grupo o Microsoft Intune sin editar el registro.

#### Valores predeterminados del instalador

Cuando el instalador de Windows se instala para todas las personas del equipo, acepta tres propiedades, SHELLGLOW_UPDATES_CHECK, SHELLGLOW_AI_ACCESS y SHELLGLOW_LANGUAGE, y las escribe como directiva recomendada para el equipo: las personas aún pueden elegir otra cosa. Si se instala solo para una persona, las ignora, porque una cuenta normal no puede escribir directivas: establécelas con Directiva de grupo. Una instalación silenciosa es para una sola persona, a menos que la línea de comandos incluya ALLUSERS=1.

@index: registro de Windows; ADMX; ADML; Directiva de grupo; Intune; HKEY_LOCAL_MACHINE; propiedades de MSI; ALLUSERS

## En Linux y macOS {#policies-linux}

En Linux y macOS, las directivas son archivos JSON:

- Gestionadas: **/etc/shellglow/policies/managed/**, cualquier archivo que termine en **.json**.
- Recomendadas: **/etc/shellglow/policies/recommended/**, cualquier archivo que termine en **.json**.

Cada archivo contiene un objeto JSON cuyos nombres son las claves de los ajustes, como **"updates.check": false**. Los archivos se leen en orden de nombre, y un archivo posterior prevalece sobre uno anterior. Un límite es la excepción: un archivo posterior puede hacerlo más estricto, nunca menos. Las listas de carpetas se comparan nombre por nombre, así que indica las mismas carpetas en cada una. Shellglow incluye un esquema JSON para estos archivos, para comprobarlos antes de desplegarlos.

Estas carpetas deben poder escribirlas solo los administradores, para que las personas no puedan cambiar sus propias directivas gestionadas. Las carpetas y los archivos deben pertenecer a root, y ni su grupo ni los demás usuarios pueden escribir en ellos. Shellglow informa de cualquier otra situación y no la usa.

El Flatpak lee las mismas carpetas, del equipo en el que se ejecuta. Una persona puede quitar ese acceso a su propio Flatpak con **flatpak override**: entonces Shellglow informa de que las directivas no se pueden leer, pero no puede aplicarlas. Cuando las directivas deben cumplirse sí o sí, instala el `.deb` o el `.rpm`.

@index: directivas de Linux; directivas de macOS; JSON; /etc/shellglow/policies; carpeta gestionada; carpeta recomendada

## Ver las directivas en vigor {#policies-see}

Para ver lo que decidió tu organización:

1. Abre **Ajustes** y luego **Acerca de**.
2. Pulsa **Políticas**. El botón solo aparece cuando hay al menos una directiva establecida.

**Políticas** enumera cada valor establecido por una directiva: su clave y su valor, de dónde viene (**Gestionado para este equipo**, **Gestionado para ti**, **Recomendado para este equipo** o **Recomendado para ti**) y qué ha pasado con ella:

- **En vigor**: Shellglow lo usa.
- **No en vigor: una directiva más fuerte lo decide**, con el origen que prevalece.
- **No en vigor: elegiste otro valor**, para un valor recomendado que cambiaste.
- **Ignorada**, con el motivo, cuando el valor no se puede usar.

Pulsa **Atrás** para volver a **Acerca de**. Los ajustes decididos por una directiva también lo muestran en las propias páginas de **Ajustes**.

@index: Directivas; Acerca de; directivas en vigor; En vigor; Ignorada; Gestionado para este equipo

## Nombre y logotipo de tu organización {#policies-branding}

Una organización puede hacer que Shellglow sea suyo. Cada uno de estos elementos aparece solo cuando está establecido:

- Su **nombre**: entonces Shellglow dice **Gestionado por** y ese nombre en cualquier lugar donde diría **Gestionado por tu organización**. El título de la ventana también lo incluye (**Shellglow para** tu organización).
- Un **color de acento**, en lugar del elegido en **Ajustes**. Un color demasiado claro para leerlo se ajusta.
- Un **logotipo** en la parte superior de la barra de la izquierda, en lugar del de Shellglow (conviene uno cuadrado), un logotipo que se muestra un momento al abrirse Shellglow, y otro en la página **Acerca de**.
- Algo añadido al título de la ventana.
- Un **aviso** que se muestra cada vez que se inicia Shellglow, con el título **Un aviso de tu organización**. Cuando hay que aceptarlo, permanece hasta que eliges **Aceptar** o **Rechazar y salir**, que cierra Shellglow; cerrar la ventana también lo rechaza.
- Un mensaje de bienvenida, que se muestra una vez en cada inicio y en la página **Acerca de**.
- Datos del servicio de asistencia en la página **Acerca de**: un nombre, una dirección de correo, un número de teléfono y un **Sitio web de soporte**, además de enlaces útiles.

La página **Acerca de** conserva siempre las líneas propias de Shellglow, con **Con la tecnología de Shellglow**.

Una organización también puede dar a todas las personas una lista de hosts, que aparece bajo **Gestionado por tu organización** en la lista de hosts: consulta [Hosts](#hosts).

@index: marca; nombre de la empresa; logotipo; color de acento; servicio de asistencia; aviso; mensaje de bienvenida; Con la tecnología de Shellglow
