# Stratégies de l'organisation {#policies}

Une organisation peut configurer Shellglow pour les personnes qui l'utilisent : choisir des paramètres pour elles, en verrouiller certains, limiter ce que les programmes d'IA peuvent faire, fournir une liste d'hôtes, et ajouter son propre nom et son logo. Ces choix s'appellent des stratégies. Ils sont définis par un administrateur, jamais depuis Shellglow.

Il en existe deux sortes :

- Les stratégies **Gérées** décident d'un paramètre. Il affiche **Géré par votre organisation** (ou **Géré par** suivi de son nom), et ne peut pas être modifié dans Shellglow.
- Les stratégies **Recommandées** ne choisissent que la valeur de départ. Le paramètre affiche **Recommandé par votre organisation**, et vous pouvez toujours le modifier dans **Paramètres**. **Utiliser la valeur recommandée** y revient.

Les stratégies peuvent être définies pour tout l'ordinateur ou pour une seule personne. Presque tous les paramètres de Shellglow peuvent être définis par stratégie, et certains, comme les règles du coffre et la liste des gestionnaires de mots de passe autorisés, uniquement par stratégie.

Une organisation peut aussi désactiver des fonctions entières : la redirection, les extraits, les macros, les scripts et l'ouverture de fichiers par SFTP. Leurs boutons sont alors grisés, et la page ou le bouton le dit et indique qui l'a décidé. Ce que vous avez enregistré est conservé.

Une valeur que Shellglow ne peut pas utiliser (hors plage, mal orthographiée, un logo trop grand) est ignorée et listée comme telle. Elle n'empêche jamais Shellglow de démarrer.

Seule une stratégie gérée qui désactive les mises à jour empêche Shellglow de se mettre à jour lui-même ; les autres stratégies laissent les mises à jour telles quelles. Voir [Mises à jour gérées par votre organisation](#updates-managed).

@index: stratégies; politiques; organisation; gérée; recommandée; administrateur; Géré par votre organisation; stratégie de groupe; Group Policy

## Quelle valeur s'applique {#policies-order}

Shellglow utilise la première de ces sources qui est définie :

1. Stratégie gérée pour l'ordinateur.
2. Stratégie gérée pour la personne.
3. Votre propre paramètre.
4. Stratégie recommandée pour l'ordinateur.
5. Stratégie recommandée pour la personne.
6. La valeur par défaut de Shellglow.

#### L'accès IA est différent

Pour l'accès IA, toutes les stratégies gérées définies s'appliquent à la fois, et chacune ne peut que rendre les choses plus strictes que votre propre paramètre : une **Permission IA maximale** plus basse, moins de programmes d'IA, d'hôtes, d'outils ou de dossiers, davantage de commandes que l'IA ne peut jamais exécuter, ou un délai plus court avant que l'accès IA se désactive de lui-même. Une stratégie peut désactiver l'accès IA, mais jamais l'activer : vous seul pouvez l'activer. Une règle illisible désactive l'accès IA. Voir [Règles](#ai-rules).

Il en va de même pour ce que les programmes d'IA font seuls :

- **Ce que les programmes d'IA font seuls** (ai_access.autonomy) : comme stratégie, c'est le profil le plus élevé que les personnes peuvent utiliser, y compris quand elles en relèvent un pour un moment. Les valeurs sont **assisted**, **semi** et **full**.
- Relever un profil pour un moment (ai_access.elevation_allowed, absent des Paramètres) : une stratégie peut l'interdire, jamais l'autoriser. **Relever un profil pendant au plus (minutes)** (ai_access.elevation_minutes) ne peut qu'être raccourci.
- Les limites (ai_access.window_minutes, ai_access.max_changes_per_window, ai_access.max_changes_per_minute, ai_access.max_failures et ai_access.max_hosts) : chacune ne peut qu'être abaissée.
- Façons dont les programmes d'IA peuvent travailler (ai_access.session_handling_allowed, absent des Paramètres) : lesquelles de **background**, **dedicated** et **ask** les personnes peuvent choisir sous **Gestion des sessions d'IA**. Omettez **background** pour que chaque commande soit affichée. Ne laissez que **dedicated** pour donner à chaque programme un onglet à lui. Quand le choix d'une personne n'est pas dans la liste, c'est la façon la plus visible de la liste qui est utilisée : dedicated, puis ask, puis background. Indiquez **background** ou **dedicated** avec **ask** : **ask** seul ne laisse rien à choisir, et les programmes d'IA ne peuvent alors exécuter ni commandes ni extraits.
- **Me laisser partager mes terminaux avec des programmes d'IA** (ai_access.share_terminals) : une stratégie peut le désactiver, jamais l'activer.

Les autres paramètres des terminaux d'IA (ai_terminals.handling, ai_terminals.focus_new, ai_terminals.reuse, ai_terminals.keep_open et ai_terminals.activity_marks) suivent l'ordre habituel ci-dessus. Voir [Profils](#ai-profile), [Limites et mise en pause](#ai-limits) et [Où travaillent les programmes d'IA](#ai-where).

Une personne qui utilisait l'accès IA avant qu'il y ait des profils, et qui n'en a pas encore choisi, travaille sans profil et sans limites. Pour elle, le profil le plus élevé d'une stratégie s'applique aussitôt, et une limite d'une stratégie gérée s'applique toujours. Une limite recommandée ne s'applique que lorsqu'elle choisit un profil.

Une stratégie recommandée ne rend plus stricte que la valeur de départ, et vous pouvez la modifier.

Certaines listes de sécurité fonctionnent de la même façon, comme les algorithmes SSH que Shellglow peut proposer : une stratégie ne peut qu'en retirer.

#### Les valeurs doivent être exactes

Les valeurs doivent être écrites exactement comme l'explication de la stratégie les montre : l'orthographe, les traits d'union, les tirets bas, les majuscules et les minuscules comptent. Dans une liste à valeurs fixes, une seule entrée incorrecte fait ignorer à Shellglow toute la stratégie, pas seulement cette entrée. La stratégie n'a alors aucun effet : ce qu'elle devait limiter n'est pas limité par elle. Les autres stratégies et vos propres paramètres s'appliquent toujours, et Shellglow démarre quand même.

C'est avec Claude que l'erreur est la plus facile :

- **Programmes d'IA autorisés** (ai_access.allowed_programs) : **claude-code** est Claude Code, et **claude** est Claude Desktop.
- Applications d'IA que l'Assistant IA peut utiliser (ai_assist.allowed_providers) : **claude_code** est Claude Code. Claude Desktop n'y est pas disponible.

Par exemple, pour que seuls Claude Code et Codex puissent accéder à Shellglow via MCP, définissez **Programmes d'IA autorisés** sur **claude-code** et **codex**, chacun sur sa propre ligne, et désactivez **Autoriser les assistants sur le web** (ai_access.web_allowed) : la liste ne limite pas les assistants sur le web. Vérifiez ensuite que les deux stratégies sont **En vigueur** et non **Ignorée** : voir [Voir les stratégies en vigueur](#policies-see).

Cela ne limite pas l'Assistant IA, qui a sa propre liste (ai_assist.allowed_providers) et peut être désactivé (ai_assist.enabled). Les programmes se distinguent par une clé placée dans leurs propres paramètres, que d'autres logiciels que vous exécutez peuvent lire : la liste écarte les programmes non approuvés, mais ne protège pas contre un logiciel malveillant.

Le profil et les façons dont les programmes d'IA peuvent travailler ont aussi des valeurs fixes : **assisted**, **semi** et **full** pour ai_access.autonomy, et **background**, **dedicated** et **ask** pour ai_access.session_handling_allowed. Une valeur écrite autrement, comme semi-autonomous, fait ignorer cette stratégie à Shellglow, et elle ne limite alors rien.

@index: priorité; quelle valeur s'applique; stratégie ordinateur; stratégie utilisateur; stratégie d'accès IA; plus strict uniquement; valeurs exactes; stratégie mal orthographiée; claude-code; claude_code; profil le plus élevé; stratégie des limites d'IA; ai_access.autonomy; ai_access.session_handling_allowed

## Sous Windows {#policies-windows}

Sous Windows, les stratégies sont conservées dans le registre :

- Gérées, pour l'ordinateur : **HKEY_LOCAL_MACHINE\SOFTWARE\Policies\Shellglow**.
- Gérées, pour la personne : **HKEY_CURRENT_USER\SOFTWARE\Policies\Shellglow**.
- Recommandées : la clé **Recommended** sous chacune d'elles.

Chaque valeur porte le nom de la clé du paramètre (par exemple **updates.check**). Activé et désactivé, ainsi que les nombres, sont des valeurs DWORD (1 pour activé, 0 pour désactivé) ; le texte est en REG_SZ ; une liste est en REG_MULTI_SZ.

Shellglow est fourni avec un modèle d'administration, **shellglow.admx** avec son fichier **.adml** anglais, de sorte que les stratégies peuvent être définies avec la Stratégie de groupe ou Microsoft Intune sans modifier le registre.

#### Valeurs par défaut du programme d'installation

Quand le programme d'installation Windows installe pour tous les utilisateurs de l'ordinateur, il accepte trois propriétés, SHELLGLOW_UPDATES_CHECK, SHELLGLOW_AI_ACCESS et SHELLGLOW_LANGUAGE, et les écrit comme stratégie recommandée pour l'ordinateur : chacun peut toujours choisir autrement. Quand il installe pour une seule personne, il les ignore, car un compte ordinaire ne peut pas écrire de stratégies : définissez-les plutôt par Stratégie de groupe. Une installation silencieuse est pour une seule personne, sauf si la ligne de commande contient ALLUSERS=1.

@index: registre Windows; ADMX; ADML; stratégie de groupe; Group Policy; Intune; HKEY_LOCAL_MACHINE; propriétés MSI; ALLUSERS

## Sous Linux et macOS {#policies-linux}

Sous Linux et macOS, les stratégies sont des fichiers JSON :

- Gérées : **/etc/shellglow/policies/managed/**, tout fichier se terminant par **.json**.
- Recommandées : **/etc/shellglow/policies/recommended/**, tout fichier se terminant par **.json**.

Chaque fichier contient un objet JSON dont les noms sont les clés des paramètres, comme **"updates.check": false**. Les fichiers sont lus dans l'ordre de leur nom, et un fichier lu plus tard l'emporte sur un fichier lu plus tôt. Les limites font exception : un fichier lu plus tard peut les resserrer, jamais les assouplir. Les listes de dossiers sont comparées nom par nom : indiquez les mêmes dossiers dans chacune. Un schéma JSON pour ces fichiers est fourni avec Shellglow, pour les vérifier avant de les déployer.

Ces dossiers ne doivent être modifiables que par les administrateurs, pour que les utilisateurs ne puissent pas changer leurs propres stratégies gérées. Les dossiers et les fichiers doivent appartenir à root, et ni leur groupe ni les autres utilisateurs ne doivent pouvoir y écrire. Shellglow signale tout le reste et ne l'utilise pas.

Le Flatpak lit les mêmes dossiers, sur l'ordinateur où il s'exécute. Une personne peut retirer cet accès à son propre Flatpak avec **flatpak override** : Shellglow signale alors les stratégies comme illisibles, mais ne peut pas les appliquer. Là où les stratégies doivent s'imposer, installez plutôt le `.deb` ou le `.rpm`.

@index: stratégies Linux; stratégies macOS; JSON; /etc/shellglow/policies; dossier managed; dossier recommended

## Voir les stratégies en vigueur {#policies-see}

Pour voir ce que votre organisation a décidé :

1. Ouvrez **Paramètres**, puis **À propos**.
2. Appuyez sur **Stratégies**. Le bouton n'est là que si au moins une stratégie est définie.

**Stratégies** liste chaque valeur définie par une stratégie : sa clé et sa valeur, sa provenance (**Gérée pour cet ordinateur**, **Gérée pour vous**, **Recommandée pour cet ordinateur** ou **Recommandée pour vous**) et ce qu'il en est advenu :

- **En vigueur** : Shellglow l'utilise.
- **Sans effet : une stratégie plus forte en décide**, avec la source qui l'emporte.
- **Sans effet : vous avez choisi une autre valeur**, pour une valeur recommandée que vous avez modifiée.
- **Ignorée**, avec la raison, quand la valeur ne peut pas être utilisée.

Appuyez sur **Retour** pour revenir à **À propos**. Les paramètres décidés par une stratégie l'indiquent aussi sur les pages **Paramètres** elles-mêmes.

@index: Stratégies; À propos; stratégies en vigueur; En vigueur; Ignorée; Gérée pour cet ordinateur

## Le nom et le logo de votre organisation {#policies-branding}

Une organisation peut s'approprier Shellglow. Chacun de ces éléments n'apparaît que s'il est défini :

- Son **nom** : Shellglow affiche alors **Géré par** suivi de ce nom partout où il afficherait **Géré par votre organisation**. Le titre de la fenêtre le contient aussi (**Shellglow pour** votre organisation).
- Une **couleur d'accentuation**, à la place de celle choisie dans les **Paramètres**. Une couleur trop pâle pour être lisible est ajustée.
- Un **logo** en haut de la barre de gauche, à la place de celui de Shellglow (un logo carré convient le mieux), un logo affiché un instant pendant l'ouverture de Shellglow, et un logo sur la page **À propos**.
- Un ajout au titre de la fenêtre.
- Un **avis** affiché à chaque démarrage de Shellglow, intitulé **Un avis de votre organisation**. Quand il doit être accepté, il reste affiché jusqu'à ce que vous choisissiez **Accepter** ou **Refuser et quitter**, qui ferme Shellglow ; fermer la fenêtre le refuse aussi.
- Un message d'accueil, affiché une fois à chaque démarrage et sur la page **À propos**.
- Les coordonnées du service d'assistance sur la page **À propos** : un nom, une adresse e-mail, un numéro de téléphone et un **Site du support**, ainsi que des liens utiles.

La page **À propos** garde toujours les lignes propres à Shellglow, avec **Propulsé par Shellglow**.

Une organisation peut aussi fournir à tous une liste d'hôtes, affichée sous **Géré par votre organisation** dans la liste des hôtes : voir [Hôtes](#hosts).

@index: personnalisation; image de marque; nom de l'entreprise; logo; couleur d'accentuation; service d'assistance; support; avis; message d'accueil; Propulsé par Shellglow
