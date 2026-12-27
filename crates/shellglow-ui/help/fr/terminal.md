# Terminaux {#terminal}

La page **Terminaux** affiche le terminal de l'onglet où vous vous trouvez. Quand rien n'est ouvert, elle indique **Aucun terminal ouvert** et propose **Hôtes** et **Terminal local**.

La barre d'outils au-dessus du terminal contient, de gauche à droite : **Diviser à droite**, **Diviser en bas**, **Quatre volets**, **Se concentrer sur un volet**, **Taper dans tous les volets**, **Enregistrer la sortie**, **Enregistrer une macro** et **Rechercher**, et à droite **Enregistrer l'espace de travail** et **Fichiers sur cet hôte**.

#### Touches de tous les jours

- **Ctrl+Maj+C** copie le texte sélectionné, et **Ctrl+Maj+V** ou **Maj+Inser** colle.
- Sélectionnez du texte avec la souris ; un double-clic sélectionne un mot. Un clic du milieu colle.
- Faites un clic droit pour ouvrir un menu : **Copier**, **Coller**, **Tout sélectionner**, **Rechercher**, **Diviser à droite**, **Diviser en bas**, **Fichiers sur cet hôte**, **Surlignage…**, **Lecture seule**, **Effacer l'historique de défilement**, **Réinitialiser le terminal** et **Enregistrer le texte dans un fichier**.
- **Maj+Page préc.** et **Maj+Page suiv.** font défiler la sortie précédente. Quand vous êtes remonté, **Revenir au présent** apparaît dans la barre d'outils et vous ramène en bas ; taper au clavier aussi.
- **Ctrl+=** et **Ctrl+-** agrandissent ou réduisent le texte.
- **Ctrl+Espace** suggère des commandes que vous avez déjà tapées.

Quand le terminal devient plus étroit ou plus large, par exemple quand vous ouvrez le volet des fichiers à côté, le texte déjà affiché est remis en forme à la nouvelle largeur, comme dans les autres terminaux : la fin d'une longue ligne passe à la ligne suivante, en commençant au bord gauche. Ce que le serveur a dessiné pour l'ancienne largeur, comme une bannière de connexion, peut paraître cassé jusqu'à ce qu'il soit réaffiché. Le serveur est informé de la nouvelle taille dès que vous arrêtez de redimensionner.

Les liens dans la sortie sont cliquables. Si le texte d'un lien cache sa véritable destination, Shellglow demande d'abord **Ouvrir ce lien ?**. **Lecture seule** empêche ce que vous tapez d'atteindre la session, ce qui est utile quand vous voulez seulement regarder.

Vous pouvez changer la police, les couleurs, le curseur et l'historique de défilement dans les [Paramètres](#settings). Tous les raccourcis clavier sont listés dans [Raccourcis clavier](#shortcuts).

@index: terminal; copier; coller; historique de défilement; Ctrl+Maj+C; Ctrl+Maj+V; zoom; Lecture seule; menu du clic droit; remise en forme; redimensionner; Revenir au présent

## Onglets {#terminal-tabs}

Chaque session s'ouvre dans un onglet le long de la barre de titre. Un point sur l'onglet indique son état : vert quand il est connecté, orange pendant la connexion ou une nouvelle tentative, rouge quand la session est terminée. Un onglet avec une nouvelle sortie que vous n'avez pas vue est affiché en gras, avec un petit point.

La marque d'un onglet se distingue par sa forme autant que par sa couleur : un point plein quand la session est connectée, un anneau pendant la connexion ou une nouvelle tentative, et une croix quand elle est terminée. Au clavier, **Tab** atteint l'onglet affiché ; **Gauche** et **Droite** passent d'un onglet à l'autre, **Entrée** en ouvre un, **F2** le renomme, **Suppr** le ferme et **Maj+F10** ouvre son menu. Dans un terminal, qui garde ces touches, trouvez **Renommer l'onglet** et **Menu de l'onglet** avec **Ctrl+K**, ou attribuez-leur des touches dans [Raccourcis clavier](#shortcuts).

#### Ouvrir et fermer

- **Ctrl+T** ou le bouton **+** (**Nouvel onglet**) ouvre un nouvel onglet avec vos hôtes, prêt pour que vous en choisissiez un ou saisissiez une adresse.
- **Ctrl+Maj+T** ouvre un terminal sur cet ordinateur.
- Fermez un onglet avec son **×** (**Fermer l'onglet**), un clic du milieu, ou **Fermer** dans son menu. Si quelque chose est encore connecté, Shellglow demande d'abord **Fermer cet onglet ?**.
- **Ctrl+Maj+W** ferme le volet où vous vous trouvez, sur la page Terminaux et dans un nouvel onglet.
- Un terminal sur cet ordinateur compte comme connecté jusqu'à la fin de son shell ; une vue des commandes d'un programme d'IA ne compte pas. Pour fermer sans confirmation, désactivez **Confirmer avant de fermer une session en cours** dans [Paramètres › Terminal](#settings-terminal).

#### Passer d'un onglet à l'autre

**Ctrl+Tab** passe à l'onglet suivant et **Ctrl+Maj+Tab** au précédent. **Alt+1** à **Alt+9** vont directement à un onglet.

#### Réorganiser

- Faites glisser un onglet le long de la barre pour changer sa place.
- Faites glisser un onglet hors de la fenêtre pour lui donner sa propre fenêtre. Les onglets de cette fenêtre fonctionnent exactement de la même façon.
- Pour le ramener, faites un clic droit dessus et choisissez **Retour à la fenêtre principale**. **Ouvrir dans sa propre fenêtre**, dans le même menu, fait l'inverse.
- Faites glisser un onglet vers le bas sur le terminal, et quand il indique **Relâchez pour l'afficher à côté de ceux-ci**, relâchez : il devient un volet à côté des autres.
- Maintenez un onglet que vous faites glisser au-dessus d'un autre onglet un instant pour amener cet onglet au premier plan.

Double-cliquez sur un onglet, ou choisissez **Renommer** dans son menu, pour lui donner un autre nom. **Couleur de l'onglet**, dans l'éditeur d'hôte, colore les onglets d'un hôte.

#### Onglets des programmes d'IA

Quand un programme d'IA travaille dans un onglet, l'onglet dit de quel programme il s'agit. Ce que vous tapez dans un terminal tenu par un programme n'est pas envoyé, ni gardé pour être envoyé plus tard ; prenez la main pour y taper. Pour laisser un programme d'IA taper dans un terminal que vous avez ouvert, choisissez **Partager avec un agent IA…** dans le menu de l'onglet. Voir [Qui un terminal écoute](#ai-share).

@index: onglets; nouvel onglet; fermer l'onglet; Ctrl+T; Ctrl+Tab; faire glisser un onglet; propre fenêtre; renommer un onglet; terminal d'IA; Partager avec un agent IA

## Volets divisés {#terminal-split}

Un onglet peut afficher jusqu'à 16 terminaux côte à côte, appelés volets.

- **Diviser à droite** (**Ctrl+Maj+D**) ajoute un volet à côté de celui où vous vous trouvez.
- **Diviser en bas** (**Ctrl+Maj+E**) ajoute un volet en dessous.
- **Quatre volets** remplit l'onglet avec une grille de quatre.

Un nouveau volet ouvre une autre session vers le même hôte, ou un autre shell sur cet ordinateur.

Faites glisser l'espace entre deux volets pour changer leurs tailles. Cliquez sur un volet, ou utilisez **Alt+Maj** avec une touche fléchée, pour passer d'un volet à l'autre. Le volet où vous vous trouvez a une bordure colorée.

#### Redimensionner au clavier

**Ctrl+Alt+Maj** avec une touche fléchée (sous Linux, **Ctrl+Maj** avec une touche fléchée ; sur un Mac, **⇧⌘** avec une touche fléchée) déplace un bord du volet actif dans cette direction, un pas à la fois : son bord droit ou inférieur quand un volet se trouve au-delà, sinon son bord gauche ou supérieur. Aucun volet ne devient trop petit pour servir, et le clavier reste où il était. Avec un seul volet, ces touches vont au programme du terminal. Sur un Mac, elles ne font alors rien.

**Agrandir le volet**, **Réduire le volet** et **Égaliser les volets** sont dans le menu du clic droit et dans la palette de commandes, qui propose aussi les quatre directions. Aucun des trois n'a de touches tant que vous ne lui en donnez pas dans [Paramètres › Raccourcis clavier](#settings-keyboard-shortcuts).

La ligne entre deux volets s'atteint aussi avec **Tab** depuis la barre d'outils : les flèches la déplacent, **Origine** égalise les volets et **Échap** revient au volet. Les tailles sont enregistrées avec l'onglet : un espace de travail les rétablit.

#### Déplacer un volet

Chaque volet a une barre de titre. Faites-la glisser :

- sur un autre volet pour les échanger (**Échanger les places**) ;
- sur les onglets pour en faire un onglet à part (**Onglet séparé**) ;
- hors de la fenêtre pour lui donner sa propre fenêtre (**Fenêtre séparée**).

Fermez un volet avec le **×** de sa barre de titre. Si son terminal est encore connecté, Shellglow demande d'abord **Fermer ce volet ?**. Quand un onglet ne contient qu'un seul volet, la barre de titre est masquée.

@index: volets divisés; diviser à droite; diviser en bas; quatre volets; grille; Ctrl+Maj+D; Ctrl+Maj+E; déplacer un volet

## Mode concentration {#terminal-focus}

Quand un onglet a plusieurs volets, **Se concentrer sur un volet** (le bouton de la barre d'outils) n'affiche que le volet où vous vous trouvez, sur tout l'onglet. Les autres volets continuent de fonctionner hors de vue.

Cliquez à nouveau sur le bouton pour revoir tous les volets. Diviser l'onglet les fait aussi tous réapparaître.

Le mode concentration appartient à l'onglet : les autres onglets gardent leur propre disposition.

@index: mode concentration; un seul volet; plein écran; agrandir un volet

## Taper dans plusieurs volets {#terminal-broadcast}

Il arrive que vous vouliez taper la même chose sur plusieurs serveurs à la fois, par exemple pour vérifier un réglage sur chacun.

1. Ouvrez les serveurs comme volets d'un même onglet (voir [Volets divisés](#terminal-split)).
2. Cliquez sur **Taper dans tous les volets** dans la barre d'outils.
3. La barre de titre de chaque volet a maintenant un bouton **Taper aussi ici**. Activez-le pour chaque volet qui doit recevoir ce que vous tapez.

Ce que vous tapez dans le volet où vous vous trouvez est alors envoyé aussi à chaque volet choisi. Cliquez à nouveau sur **Taper dans tous les volets** pour arrêter.

Attention : une commande tapée ainsi s'exécute sur chaque serveur choisi en même temps. Pour envoyer une commande enregistrée à de nombreux hôtes, un extrait est souvent plus clair (voir [Extraits](#snippets)).

@index: diffusion; taper dans tous les volets; Taper aussi ici; plusieurs serveurs; envoyer à tous

## Enregistrer la sortie et des macros {#terminal-record}

#### Enregistrer la sortie

Cliquez sur **Enregistrer la sortie** dans la barre d'outils pour enregistrer tout ce que le terminal affiche dans un fichier journal. Shellglow indique **Enregistrement de cette session**, et un point rouge apparaît dans le volet. Cliquez à nouveau pour arrêter (**Enregistrement arrêté**).

Pour enregistrer un hôte à chaque fois, activez **Enregistrer la sortie** dans la section **Terminal** de l'éditeur d'hôte. Vos journaux se trouvent dans la page [Journaux](#logs).

#### Enregistrer une macro

Une macro mémorise ce que vous tapez, pour que vous puissiez le rejouer plus tard.

1. Cliquez sur **Enregistrer une macro**.
2. Tapez comme d'habitude.
3. Cliquez à nouveau sur le bouton pour arrêter. Shellglow indique **Macro enregistrée sous**, suivi de son nom.

Vos macros sont conservées avec vos extraits, où vous pouvez les renommer, les modifier et les rejouer (voir [Macros](#snippets-macros)).

Votre organisation peut désactiver les macros.

@index: enregistrer la sortie; journal de session; enregistrement; macro; enregistrer une macro; rejouer

## Rechercher du texte {#terminal-find}

Pour chercher du texte dans un terminal, y compris ce qui a défilé hors du haut de l'écran :

1. Appuyez sur **Ctrl+Maj+F**, cliquez sur **Rechercher** dans la barre d'outils, ou choisissez **Rechercher** dans le menu du clic droit.
2. Tapez dans la zone **Rechercher dans ce terminal**. Les correspondances sont marquées pendant que vous tapez, et la zone indique leur nombre.
3. Appuyez sur **Entrée** ou cliquez sur **Précédent** pour aller à la correspondance au-dessus, et sur **Suivant** pour celle d'en dessous.
4. Appuyez sur **Échap** ou cliquez sur **Fermer** quand vous avez terminé.

Jusqu'où vous pouvez chercher dépend du nombre de lignes que le terminal conserve, que vous pouvez changer dans les [Paramètres](#settings).

@index: rechercher; recherche dans le terminal; Ctrl+Maj+F; recherche dans l'historique de défilement

## Copier et coller en toute sécurité {#terminal-paste}

Coller dans un terminal exécute des commandes : Shellglow examine donc d'abord ce que vous collez. Si le texte a plusieurs lignes, ou semble dangereux, Shellglow l'affiche dans une fenêtre **Coller ceci ?** au lieu de le coller directement.

La fenêtre indique ce qu'elle a trouvé, par exemple que le texte :

- a plusieurs lignes, et que chacune peut s'exécuter aussitôt ;
- télécharge quelque chose et l'exécute aussitôt ;
- modifie un fichier de démarrage de votre shell ;
- décompresse des fichiers sur tout le système, ou peut supprimer ou écraser beaucoup de choses ;
- contient des caractères invisibles, des caractères de contrôle, ou des lettres qui ont seulement l'air normales ;
- se termine par une fin de ligne, et s'exécute donc aussitôt.

Les mots risqués sont marqués dans le texte : en rouge pour **Peut être irréversible**, en orange pour **Modifie le système**. **Vous pouvez d'abord modifier le texte.** Choisissez ensuite **Coller** (ou **Ctrl+Entrée**), ou **Annuler** (ou **Échap**).

Shellglow marque aussi le texte collé pour que les programmes qui le prennent en charge ne l'exécutent pas comme si vous l'aviez tapé. Vous pouvez désactiver ces vérifications, et ajouter une pause après chaque ligne pour les équipements série lents, dans les [Paramètres](#settings).

@index: protection du collage; Coller ceci ?; collage dangereux; collage multiligne; collage entre crochets; bracketed paste; presse-papiers

## Shells locaux {#terminal-local}

Shellglow ouvre aussi des terminaux sur l'ordinateur devant vous.

Les shells qu'il trouve sont listés sous **Cet ordinateur** dans la page **Hôtes**. Sous Windows, il peut s'agir de PowerShell 7, PowerShell, l'Invite de commandes, Git Bash et chaque distribution WSL installée. Sous Linux et macOS, ce sont votre propre shell et les autres installés, comme bash et zsh. Cliquez sur l'un d'eux pour l'ouvrir. Dans le Flatpak, ce sont les shells de votre ordinateur, lancés hors du bac à sable, et non ceux qu'il contient.

**Ctrl+Maj+T**, le bouton **Terminal local** et **Nouveau terminal** dans le menu de la zone de notification ouvrent le premier shell de la liste.

Pour garder un shell particulier avec ses propres réglages, ajoutez un hôte et choisissez le type shell local (avec un **Programme**) ou **WSL** (avec une **Distribution**). Voir [Types de connexion](#hosts-protocols).

Déposer un fichier de votre ordinateur sur un terminal local tape son nom, prêt pour une commande.

Votre organisation peut désactiver les shells locaux.

@index: shell local; PowerShell; Invite de commandes; Git Bash; WSL; bash; terminal local; Ctrl+Maj+T

## Les fichiers à côté d'un terminal {#terminal-files}

Pendant que vous travaillez dans un terminal SSH, vous pouvez voir les fichiers du serveur à côté. À côté d'un shell de cet ordinateur, le volet montre les fichiers de cet ordinateur. Cliquez sur **Fichiers sur cet hôte** (**Fichiers de cet ordinateur** pour un shell local) dans la barre d'outils, ou choisissez-le dans le menu du clic droit. Un volet de fichiers s'ouvre à droite ; faites glisser son bord gauche pour l'élargir ou le rétrécir, et cliquez sur **Masquer les fichiers** pour le fermer.

Avec **Suivre le dossier du terminal** activé, le volet des fichiers va dans le dossier où se trouve le terminal chaque fois que vous changez de dossier. Cela fonctionne avec PowerShell, l'invite de commandes et Git Bash sous Windows, et avec les shells sous Linux. Les autres shells locaux sont suivis quand ils indiquent à Shellglow où ils se trouvent. Si vous activez cette option alors qu'un shell local est ouvert, ouvrez un nouvel onglet pour qu'elle prenne effet. Dans le Flatpak, un shell local n'est suivi que s'il indique à Shellglow où il se trouve.

Dans le volet des fichiers, vous pouvez :

- ouvrir des dossiers et modifier des fichiers, comme dans la page [Fichiers](#files) ;
- choisir des fichiers et cliquer sur **Télécharger** pour les copier dans votre dossier Téléchargements ;
- y déposer des fichiers de votre ordinateur (**Déposez pour copier ici**) pour les copier dans le dossier affiché.

À côté d'un shell local, il n'y a rien à télécharger, et le nom d'un fichier déposé est écrit dans le terminal.

Pour amener le terminal dans un dossier, faites un clic droit sur le dossier dans le volet des fichiers et choisissez **Aller ici dans le terminal**. Shellglow tape la commande qui change de dossier dans ce terminal, et seulement celui-là, même pendant que vous tapez dans plusieurs volets à la fois ; le shell garde tout le reste, comme son historique et ses variables. Le clavier revient ensuite au terminal. C'est proposé pour un seul dossier à la fois, tant que le terminal est connecté et n'est pas en lecture seule.

Shellglow n'exécute la commande que dans le shell avec lequel le terminal a été ouvert, et seulement pendant que ce shell attend à une invite vide : jamais par-dessus ce qui est déjà tapé, dans un programme ou une demande de mot de passe, ni pendant qu'un programme d'IA utilise le terminal. Il peut le voir pour les shells de cet ordinateur (sauf dans le Flatpak) et des serveurs Linux, quand le shell affiche son invite habituelle, une invite qui se termine par $, #, %, > ou ❯ suivi d'une espace, ou une invite dont il marque le début et la fin (OSC 133, souvent appelé intégration du shell ; Fish le fait à partir de la version 4.3). Dans PowerShell, l'Invite de commandes, Ksh, Nushell et Fish avant la version 4, une invite personnalisée doit être marquée ; dans les autres, une invite où un tel signe suivi d'une espace se trouve déjà plus tôt, comme dans un dossier nommé C# Projets. Une invite qui n'est que > compte comme une demande de la suite d'une commande, sauf dans tcsh, où c'est l'invite habituelle. Dans un shell sans éditeur de ligne, comme dash, seule l'invite habituelle compte. Certaines questions ressemblent exactement à une invite, comme celles de **read -e** dans Bash : répondez-y d'abord, sinon la commande sert de réponse. L'invite des lignes suivantes d'une commande peut aussi y ressembler, si vous ou un thème de votre shell l'avez modifiée (**PS2**) : terminez d'abord cette commande ou appuyez sur Ctrl+C, sinon celle de Shellglow en fera partie.

Quand la commande n'est pas exécutée, un message dit pourquoi. Si rien n'y est tapé et que la ligne ressemble quand même à une invite vide, par exemple après **sudo -i** ou tant que tourne un programme que vos fichiers de démarrage ont mis en arrière-plan, il propose **Taper la commande**, qui l'y écrit sans l'exécuter, pour que vous la regardiez et appuyiez vous-même sur Entrée. Dans la plupart des autres cas, il propose **Copier la commande**. Ce que vous tapez compte comme tapé jusqu'à ce que vous appuyiez sur Entrée ou Ctrl+C, même une touche qu'un programme a reçue, comme q.

Une lettre comme é et certains signes peuvent apparaître sous forme de nombres dans la commande, pour que le shell les lise bien. Après **Taper la commande** ou **Copier la commande**, Fish avant la version 3.4 peut ne pas les lire. Un chemin qui ne peut pas être tapé sans risque est refusé. Les shells des serveurs Windows et les dossiers réseau sans lettre de lecteur ne sont pas pris en charge.

Les transferts apparaissent en bas du volet. Quand il n'y a aucun fichier à afficher, le volet dit pourquoi : **Aucun fichier à afficher** quand l'onglet n'est ni une connexion SSH ni un shell de cet ordinateur (WSL a ses propres fichiers), avec **Choisir un hôte** et **Fichiers de cet ordinateur** ; **Connexion…** pendant que le terminal se connecte ; et **Non connecté** une fois sa connexion terminée, avec **Se reconnecter** pour un hôte enregistré. Les fichiers apparaissent d'eux-mêmes dès que le terminal est connecté, y compris après une reconnexion, et le volet n'affiche jamais les fichiers d'une connexion terminée.

@index: volet des fichiers; fichiers à côté du terminal; Suivre le dossier du terminal; Aller ici dans le terminal; cd; télécharger; envoyer; glisser-déposer

## Reconnexion {#terminal-reconnect}

Quand une connexion ne fonctionne pas simplement, une note en bas du volet indique ce qui se passe, comme **Connexion…** ou la raison de la fin de la session. Après la reconnexion, la nouvelle session commence sur sa propre ligne, sous ce que le terminal affiche. Avec un port série, le texte reprend là où il s'était arrêté.

#### Quand la liaison est coupée

Si une connexion est perdue, Shellglow réessaie tout seul et indique **Connexion perdue. Nouvelle tentative dans** tant de secondes. L'attente augmente après chaque tentative, jusqu'à une limite (60 secondes, sauf modification dans les [Paramètres](#settings)).

Vous pouvez désactiver cela pour un hôte avec **Se reconnecter quand la liaison est coupée** dans l'éditeur d'hôte, ou pour tous les hôtes dans les Paramètres.

#### Quand la session est terminée

Quand la session se termine, par exemple parce que vous vous êtes déconnecté ou que le serveur a fermé la connexion, la note dit pourquoi. Choisissez **Se reconnecter**, ou appuyez sur **Entrée** dans le volet, pour la relancer. **Fermer** ferme le volet.

Si une connexion échoue sans cesse, voir [Quand une connexion échoue](#trouble-connect) et [Quand une session se termine](#trouble-ended).

@index: reconnexion; connexion perdue; Se reconnecter; connexion coupée; session terminée

## Clés des serveurs {#terminal-server-keys}

Chaque serveur SSH a une clé qui prouve qu'il est bien le serveur que vous vouliez. Shellglow mémorise la clé de chaque serveur et la vérifie à chaque connexion.

#### Un nouveau serveur

La première fois que vous vous connectez à un serveur, Shellglow demande s'il faut lui faire confiance, et affiche son empreinte. **Vous ne vous êtes jamais connecté à ce serveur. Vérifiez que son empreinte est celle que vous attendez.** Choisissez :

- **Faire confiance** pour vous connecter et mémoriser la clé ;
- **Cette fois seulement** pour vous connecter sans la mémoriser ;
- **Annuler** pour arrêter.

#### Une clé modifiée

Si la clé d'un serveur diffère de celle que Shellglow a mémorisée, il vous avertit que la clé du serveur a changé (**La clé de**, suivi du nom du serveur, **a changé**), et affiche les deux clés (**Avant :** et **Maintenant :**). **Quelqu'un se fait peut-être passer pour ce serveur, ou il a été réinstallé. Ne continuez que si vous savez pourquoi.** Si vous n'êtes pas sûr, choisissez **Annuler** et adressez-vous à la personne qui s'occupe du serveur.

Le réglage **Clés d'hôte inconnues** peut accepter les nouveaux serveurs sans demander, ou refuser tout serveur qui n'est pas déjà connu. Une clé modifiée n'est jamais acceptée en silence.

@index: clé du serveur; clé d'hôte; empreinte; Faire confiance; Cette fois seulement; clé modifiée; hôtes connus; known hosts
