# Prise en main {#start}

Bienvenue dans Shellglow. Ce chapitre vous fait faire le tour de la fenêtre, explique ce qui se passe à la première ouverture et vous aide à établir votre première connexion.

Si vous êtes pressé :

1. Tapez une adresse comme **ssh anna@192.168.1.20** dans la zone en haut de la page **Hôtes**.
2. Appuyez sur **Entrée**.
3. Répondez aux questions que pose Shellglow : s'il faut faire confiance au serveur, et votre mot de passe.

Tout le reste de cette aide peut attendre que vous en ayez besoin. Appuyez sur **F1** sur n'importe quelle page pour aller directement à la partie de l'aide qui concerne cette page.

@index: prise en main; premiers pas; démarrage; bienvenue; introduction

## Qu'est-ce que Shellglow {#start-about}

Shellglow est un espace de travail pour atteindre d'autres ordinateurs : serveurs, équipements réseau, machines virtuelles et l'ordinateur devant vous. Il les réunit tous dans une seule fenêtre.

Avec Shellglow, vous pouvez :

- tenir une liste de vos **Hôtes**, organisés en groupes, avec leurs informations d'identification ;
- ouvrir des terminaux dans des onglets, et diviser un onglet en plusieurs volets ;
- parcourir des fichiers et les copier entre votre ordinateur et un serveur ;
- ouvrir des tunnels pour atteindre des services visibles uniquement de l'autre côté (**Redirection**) ;
- garder les commandes que vous utilisez souvent sous forme d'**Extraits**, et enregistrer des macros ;
- écrire des **Scripts** qui travaillent sur de nombreux hôtes et rapportent ce qu'ils ont trouvé ;
- créer et gérer des clés SSH, tenir des journaux, utiliser des outils réseau et faire tourner de petits serveurs sur cet ordinateur ;
- vous faire aider par des programmes d'IA, mais seulement avec votre permission.

Shellglow parle SSH, mais aussi Telnet, les ports série, VNC et plusieurs autres types de connexion (voir [Types de connexion](#hosts-protocols)). Les mots de passe sont conservés dans un coffre chiffré sur votre ordinateur (voir [Le coffre](#vault)), ou lus dans votre gestionnaire de mots de passe.

Votre organisation a peut-être réglé certaines choses pour vous. Dans ce cas, le paramètre est indiqué comme géré et ne peut pas être modifié (voir [Stratégies de l'entreprise](#policies)).

@index: Shellglow; ce qu'il fait; fonctionnalités; client SSH; programme de terminal; émulateur de terminal

## La fenêtre {#start-window}

La fenêtre de Shellglow comporte trois parties.

#### Le rail

Sur le côté gauche se trouve le rail, avec une entrée pour chaque page : **Hôtes**, **Terminaux**, **Fichiers**, **Redirection**, **Extraits**, **Scripts**, **Clés**, **Journaux**, **Outils** et **Serveurs locaux**. En bas se trouvent **Accès IA** et **Paramètres**. Le nombre à côté de **Terminaux** indique combien de terminaux sont ouverts.

Cliquez sur le logo de Shellglow en haut pour replier le rail sur ses icônes, et cliquez de nouveau pour faire revenir les libellés. Dans une fenêtre étroite, le rail se replie de lui-même. Quand il est déplié, vos **Espaces de travail** enregistrés y sont aussi listés (voir [Espaces de travail](#start-workspaces)).

#### La barre de titre

En haut se trouvent vos onglets, avec un bouton **+** (**Nouvel onglet**) après le dernier. À droite se trouvent la zone **Aller à ou exécuter…**, le bouton d'aide et les boutons de fenêtre **Réduire**, **Agrandir** et **Fermer la fenêtre**. Faites glisser une partie vide de la barre de titre pour déplacer la fenêtre, et double-cliquez dessus pour que la fenêtre occupe tout l'écran.

Quand une nouvelle version de Shellglow est prête, un bouton comme **Mettre à jour vers 1.4** apparaît dans la barre de titre (voir [Mises à jour](#updates)).

#### La page

Le reste de la fenêtre affiche la page choisie dans le rail. De petits messages apparaissent dans le coin inférieur droit pendant quelques secondes ; certains ont un bouton comme **Annuler**.

@index: fenêtre; rail; barre latérale; barre de titre; pages; disposition

### La palette de commandes {#start-palette}

La palette de commandes est le moyen le plus rapide d'aller n'importe où dans Shellglow. Ouvrez-la avec **Ctrl+K**, ou cliquez sur la zone **Aller à ou exécuter…** dans la barre de titre.

Commencez à taper, et la palette liste ce qui correspond :

- vos hôtes, pour vous connecter immédiatement à l'un d'eux ;
- les pages de Shellglow, comme **Paramètres** ou **Clés** ;
- vos extraits ;
- vos scripts, une fois que la page Scripts les a listés ;
- les outils, par leur nom, comme **Scan de ports** ou **Comparer des fichiers** ;
- des actions, comme ouvrir un nouvel onglet, **Taper dans tous les volets**, **Enregistrer la sortie**, exporter les hôtes ou ouvrir cette aide.

Ce que votre organisation a désactivé reste dans la liste, qui l'indique.

Inutile de taper des mots entiers : les premières lettres de chaque mot, dans l'ordre, suffisent. Utilisez les touches **Flèche haut** et **Flèche bas** pour choisir, et **Entrée** pour exécuter ce qui est choisi. **Échap** ferme la palette.

Vous pouvez aussi taper directement une connexion, par exemple **ssh admin@10.0.0.5**. Si rien ne correspond, la palette le dit et vous rappelle que vous pouvez taper **ssh user@host** pour vous connecter.

@index: palette de commandes; Ctrl+K; Aller à ou exécuter; recherche rapide; clavier

### L'aide dans l'application {#start-help}

Cette aide est intégrée à Shellglow : elle fonctionne donc sans connexion à Internet.

- Appuyez sur **F1** pour ouvrir l'aide à la partie qui concerne la page où vous êtes.
- Ou cliquez sur le bouton rond **?** (**Aide**), juste à gauche de la zone **Aller à ou exécuter…** dans la barre de titre.

L'aide comporte un sommaire, un index des mots et une zone de recherche. Les liens dans le texte mènent à d'autres parties de l'aide.

@index: aide; F1; manuel; guide de l'utilisateur; mode d'emploi; bouton point d'interrogation

## Le premier démarrage {#start-first}

À la première ouverture, Shellglow va directement à la page **Hôtes**. Votre liste est vide : la page indique donc **Votre parc est vide** et propose **Nouvel hôte** et **Importer**.

Si votre organisation a un avis à vous communiquer, il est affiché en premier : lisez-le et choisissez **Accepter**. S'il doit être accepté, **Refuser et quitter** ferme Shellglow.

#### Configurer le coffre

Shellglow ne vous oblige à rien créer pour commencer. Mais pour conserver des mots de passe sur cet ordinateur, il a besoin de son coffre chiffré. Tant qu'il n'y en a pas, Shellglow demande simplement un mot de passe à chaque connexion.

Pour créer le coffre, ouvrez **Paramètres**, trouvez **Coffre** et, à côté de **Pas encore de coffre**, choisissez **Configurer**. Vous allez :

1. choisir un mot de passe principal et le saisir deux fois, puis choisir **Créer le coffre** ;
2. voir **Votre code de récupération** une seule fois : notez-le ou gardez-le dans un gestionnaire de mots de passe, puis choisissez **Je l'ai conservé** ;
3. vous voir proposer un PIN, pour revenir rapidement après que Shellglow s'est verrouillé de lui-même.

Le chapitre [Le coffre](#vault) explique tout cela en détail, y compris [le PIN](#vault-pin) et [le code de récupération](#vault-recovery).

@index: premier démarrage; coffre; mot de passe principal; configurer; code de récupération; liste d'hôtes vide

## Se connecter pour la première fois {#start-quick}

Il n'est pas nécessaire d'enregistrer un hôte avant de vous y connecter. Sur la page **Hôtes**, la zone en haut indique **Trouvez un hôte, ou tapez ssh user@host**. Tapez où vous voulez aller et appuyez sur **Entrée**, ou choisissez **Se connecter**.

Shellglow comprend ce que vous taperiez dans un terminal, par exemple :

- **anna@server.example.com** ou **server.example.com**
- **ssh anna@server.example.com -p 2222**
- **anna@server.example.com:2222**
- **telnet 192.168.1.1**, **mosh**, **sftp**, **ftp**, **ftps**, **vnc**, **rdp** suivis d'une adresse
- **serial COM3 115200**
- des liens comme **sftp://anna@server.example.com**

Si ce que vous avez tapé correspond exactement à un seul hôte enregistré, Shellglow se connecte plutôt à cet hôte. Un mot de passe tapé dans l'adresse est ignoré, et il vous est demandé correctement.

La première fois que vous atteignez un serveur, Shellglow demande s'il faut faire confiance à sa clé (voir [Clés de serveur](#terminal-server-keys)). Il demande ensuite le nom d'utilisateur et le mot de passe, sauf si une clé ou l'agent SSH vous identifie (voir [S'identifier](#hosts-sign-in)).

La session s'ouvre dans un nouvel onglet. Pour la garder pour la prochaine fois, faites un clic droit sur l'onglet et choisissez **Enregistrer la session** (voir [Historique des sessions](#hosts-history)).

@index: connexion rapide; se connecter; ssh user@host; première connexion; adresse; port

## Espaces de travail {#start-workspaces}

Un espace de travail retient un ensemble d'onglets, avec leurs volets divisés, pour que vous puissiez tous les rouvrir d'un coup. C'est pratique pour un travail auquel vous revenez, comme « serveurs web » ou « le labo ».

#### Enregistrer un espace de travail

1. Ouvrez les onglets et les volets que vous voulez garder.
2. Sur la page **Terminaux**, cliquez sur **Enregistrer l'espace de travail** dans la barre d'outils (l'icône de disquette), ou trouvez cette action dans la palette de commandes.
3. Tapez un **Nom de l'espace de travail** et confirmez.

#### Ouvrir un espace de travail

Les espaces de travail enregistrés sont listés sous **Espaces de travail** dans le rail (dépliez le rail si vous ne voyez que des icônes). Cliquez sur l'un d'eux pour rouvrir ses onglets et ses volets : chaque volet se connecte à son hôte ou ouvre son shell local. Une connexion rapide qui n'a jamais été enregistrée comme hôte ne peut pas être rouverte : elle est donc omise. Chaque shell local s'ouvre avec le shell que vous aviez choisi, dans son dossier. Si un volet ne peut pas être ouvert, par exemple parce que son hôte a été supprimé ou que son shell n'est plus installé, les autres volets s'ouvrent quand même et un message indique l'onglet où il se trouvait. Un espace de travail enregistré par une version plus ancienne n'indique pas quel shell utilisait un volet local : rouvrez ces shells et enregistrez de nouveau l'espace de travail.

Pour supprimer un espace de travail, pointez dessus et cliquez sur le **×** qui apparaît, ou sélectionnez-le au clavier et appuyez sur **Suppr**.

#### Rouvrir la dernière session

Quand vous démarrez Shellglow et que votre dernière session avait des onglets ouverts, la page **Hôtes** indique **Votre dernière session avait des onglets ouverts.** Choisissez **Les rouvrir** pour les rouvrir.

@index: espaces de travail; enregistrer l'espace de travail; restaurer les onglets; Les rouvrir; ensembles d'onglets

## La zone de notification et la fermeture {#start-tray}

Shellglow place une icône dans la zone de notification, près de l'horloge. Cliquez dessus pour faire revenir la fenêtre. Faites un clic droit dessus pour un menu :

- **Afficher Shellglow**
- **Nouveau terminal**
- **Aller à ou exécuter…**
- **Verrouiller**
- **Arrêter l'accès IA** (voir [L'arrêt d'urgence de l'IA](#ai-kill))
- **Quitter Shellglow**

#### Fermer la fenêtre

La première fois que vous fermez la fenêtre principale, Shellglow demande **Garder Shellglow dans la zone de notification ?** Choisissez **Garder dans la zone de notification** pour laisser les connexions, les redirections et les serveurs locaux fonctionner en arrière-plan, ou **Quitter** pour tout fermer. Vous pouvez changer votre réponse plus tard dans les [Paramètres](#settings).

Quand la fermeture arrêterait quelque chose, Shellglow demande **Fermer Shellglow ?** et indique ce qui s'arrêterait, avec leur nombre : terminaux connectés, bureaux à distance connectés, transferts en cours ou en attente, transferts qui ne pourront pas reprendre après un redémarrage, fichiers modifiés dans un autre programme qui n'ont pas encore été renvoyés à leur serveur, hôtes qui exécutent encore un extrait et scripts encore en cours d'exécution. Une question sur les documents aux modifications non enregistrées est posée avant : voir [Modifier des fichiers](#files-edit). Choisissez **Fermer** pour quitter, ou **Annuler** pour continuer comme avant. Les transferts qui pourront reprendre après un redémarrage attendent dans la liste au prochain démarrage de Shellglow (voir [Copie et transferts](#files-transfers)), et les fichiers modifiés qui n'ont pas été renvoyés restent sur cet ordinateur. Demander à nouveau pendant que la question est ouverte n'en ouvre pas une deuxième. La même question vient du bouton de fermeture et de **Quitter Shellglow** dans la zone de notification, sauf quand Shellglow est verrouillé : voir [L'écran de verrouillage](#vault-lock).

Quand il ne reste que des transferts qui pourront reprendre après un redémarrage, **Fermer à la fin des transferts** garde Shellglow ouvert jusqu'à ce qu'ils soient terminés, puis le ferme ; **Laisser ouvert** dans le message qui apparaît annule ce choix.

Les terminaux et les bureaux à distance sont mentionnés selon **Confirmer avant de fermer une session en cours** et **Demander avant de fermer un bureau connecté** dans les [Paramètres](#settings). Tout le reste de ce que la question énumère est toujours mentionné.

Sous Linux, le bureau doit avoir une zone de notification. KDE Plasma, Cinnamon, Xfce et Ubuntu en ont une ; sur les autres bureaux GNOME, installez et activez l'extension **AppIndicator and KStatusNotifierItem Support**. Sans zone de notification, fermer la fenêtre quitte Shellglow.

Sous macOS, la zone de notification est la barre des menus, en haut de l'écran, et les questions et réglages de Shellglow disent **barre des menus** là où ils diraient zone de notification. Cliquez sur l'icône de Shellglow pour ouvrir le même menu ; **Afficher Shellglow** fait revenir la fenêtre. Cliquer sur Shellglow dans le Dock, ou le rouvrir, la fait revenir aussi, même quand l'icône de la barre des menus n'est pas visible, par exemple derrière le boîtier de la caméra.

Quand quelque chose s'arrêterait, ⌘Q pose la question **Fermer Shellglow ?**, comme **Quitter Shellglow** dans le menu de l'icône de Shellglow, **Quitter** dans le Dock, la fermeture de session, le redémarrage et l'extinction. Quand Shellglow pose la question, le Mac renonce à fermer la session, à redémarrer ou à s'éteindre : répondez, puis réessayez. Quand Shellglow est verrouillé et que quelque chose tourne ou qu'un document n'est pas enregistré, il faut plutôt quitter une seconde fois, ce qui arrête ce qui tourne et perd ce qui n'est pas enregistré. Pas encore disponibles sous macOS : les scripts importés (vos propres scripts Lua fonctionnent), les outils qui lisent les informations du système (matériel, ports utilisés, analyse du réseau), Option comme Méta dans le terminal et des raccourcis par défaut propres au Mac (certaines touches par défaut sont réservées par macOS ou tapent des caractères, y compris pour changer d'onglet ; voir [Raccourcis clavier](#shortcuts)).

@index: zone de notification; icône de notification; barre d'état système; barre des menus; fermer; quitter; garder en arrière-plan; réduire dans la zone de notification; Dock; fermer la session; éteindre
