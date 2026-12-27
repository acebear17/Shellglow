# Hôtes {#hosts}

La page **Hôtes** est votre carnet d'adresses. Chaque hôte est un endroit auquel vous vous connectez : un serveur, un routeur, une machine virtuelle, un bureau à distance ou un shell sur cet ordinateur.

En haut de la page :

- la zone **Trouvez un hôte, ou tapez ssh user@host** recherche dans vos hôtes pendant la saisie, et se connecte à ce que vous avez tapé quand vous appuyez sur **Entrée** (voir [Se connecter pour la première fois](#start-quick)) ;
- **Se connecter**, **Nouvel hôte** et **Nouveau groupe** ;
- les étiquettes que vous utilisez, un choix de tri (**Par nom**, **Par dernière utilisation**, **Par adresse**).

Tant que vous n'avez pas encore d'hôtes, la page propose **Importer** pour les faire venir. Une fois que vous en avez, **Importer** et **Exporter** se trouvent dans **Paramètres** › **Hôtes**.

En dessous, la page liste vos **Groupes**, vos **Hôtes**, les shells de **Cet ordinateur** et votre **Historique**.

Cliquez sur un hôte pour vous y connecter. Le point sur un hôte est le même que celui de son onglet : vert quand il est connecté, orange pendant qu'il se connecte ou réessaie, et rouge quand sa session n'a pas pu se connecter ou que la connexion est tombée. Une icône grisée signifie que l'hôte ne répond pas (voir [Hôtes hors ligne](#hosts-offline)), et une étoile signifie qu'il est en favori. Le bouton crayon ouvre l'éditeur d'hôte, et le bouton **Plus** (ou un clic droit) ouvre un menu avec **Se connecter**, **Fichiers sur cet hôte**, **Modifier**, **Dupliquer**, **Favori**, **Copier le lien** et **Supprimer**. Un hôte supprimé peut être récupéré avec **Annuler** pendant quelques secondes.

Au clavier, **Tab** va à une liste de cartes et les flèches passent de l'une à l'autre. **Entrée** connecte, et la touche **Menu** ou **Maj+F10** ouvre le menu.

Vous pouvez aussi appuyer sur **Ctrl+Maj+H** depuis n'importe où pour revenir sur cette page.

@index: hôtes; liste des hôtes; carnet d'adresses; serveurs; Ctrl+Maj+H

## Ajouter et modifier un hôte {#hosts-add}

Choisissez **Nouvel hôte** pour ouvrir l'éditeur d'hôte. Il glisse depuis la droite. Pour modifier un hôte plus tard, cliquez sur son bouton crayon (**Modifier**).

Les champs courants viennent en premier :

- **Type** : le genre de connexion, SSH sauf si vous en choisissez un autre (voir [Types de connexion](#hosts-protocols)).
- **Libellé** : le nom affiché dans votre liste. Il est facultatif ; sans libellé, l'adresse est utilisée.
- **Adresse** et **Port** : où se trouve l'hôte. Laissez le port vide pour utiliser le port habituel.
- **Groupe** : l'endroit de votre liste où va l'hôte (voir [Groupes](#hosts-groups)).
- **Nom d'utilisateur** et **Mot de passe** : voir [S'identifier](#hosts-sign-in).
- **Clé** et **Identité** : voir [Clés sur un hôte](#hosts-keys).
- **Étiquettes** : des mots séparés par des virgules, comme **prod, web**.

Plus bas se trouvent des sections que vous ouvrez en cliquant sur leur nom :

- **Accès** : hôtes de rebond, proxys, **Maintenir la connexion toutes les (secondes)** et une **Référence du gestionnaire de mots de passe** (voir [Hôtes de rebond et proxys](#hosts-jump)).
- **SSH** : **Utiliser l'agent SSH**, **Transférer l'agent**, **Transférer X11**, **Transfert X11 non fiable** (affiché quand X11 est transféré), **Compression**, **Autoriser les anciens algorithmes** (seulement pour les vieux équipements ; ces algorithmes sont faibles), **Afficher la charge du serveur**, **Exécuter à la place du shell** et **Environnement (NOM=valeur)**.
- **Terminal** : **Couleurs**, **Surlignage**, **Exécuter à la connexion** (un extrait, voir [Exécuter un extrait à la connexion d'un hôte](#snippets-start)), **Macro à la connexion**, **Type de terminal**, **Se reconnecter quand la liaison est coupée**, **Enregistrer la sortie** et **Lecture seule**.
- **Texte, touches et collage** : **Taille du texte**, **Retour arrière envoie** (Ctrl+H pour un équipement où cette touche affiche ^?), **Attente après chaque ligne collée (millisecondes)** pour un équipement lent, et **Titre de l'onglet** : si le serveur peut le changer.
- **Fichiers** : **Ouvrir dans ce dossier du serveur** et **Suivre le dossier du terminal** : si l'explorateur de fichiers va là où va le terminal.
- **Notes et couleur** : une **Couleur de l'onglet** et vos propres **Notes**.

Si vous laissez un de ces réglages ouvert, le champ dit ce qui s'applique et d'où cela vient, comme **Production : 14** pour un groupe ou **Paramètres : 13**. Un champ décidé par votre organisation est grisé.

**Échange de clés post-quantique**, sous **SSH**, empêche qu'un futur ordinateur quantique lise ce qui est envoyé aujourd'hui. Désactivez-le seulement pour un serveur qui ne peut pas se connecter avec.

Shellglow affiche chaque terminal en UTF-8. Un hôte importé avec un autre jeu de caractères l'indique sous **Texte, touches et collage**.

Choisissez **Enregistrer**, ou appuyez sur **Entrée** dans un champ. **Annuler** ou **Échap** ferme l'éditeur sans enregistrer, et **Supprimer** supprime l'hôte.

Les terminaux ouverts de l'hôte suivent aussitôt un changement de couleurs, de taille du texte ou de surlignage, sauf si vous avez choisi un profil de surlignage pour la session. Un groupe fait de même pour les hôtes qui les reprennent de lui. Ce qui touche à la connexion et à l'identification sert à partir de la prochaine connexion.

**Afficher la charge du serveur** place sous le terminal une barre indiquant l'utilisation du processeur, de la mémoire, du disque et du réseau du serveur.

Les hôtes gérés par votre organisation sont affichés dans leur propre groupe, **Géré par votre organisation**, et ne peuvent pas être modifiés. Utilisez **Dupliquer** pour en faire votre propre copie.

@index: nouvel hôte; modifier un hôte; éditeur d'hôte; libellé; adresse; port; étiquettes; charge du serveur

## Types de connexion {#hosts-protocols}

La liste **Type** de l'éditeur d'hôte propose ces types de connexion. Les champs de l'éditeur s'adaptent à chacun.

- **SSH** : un terminal sécurisé. C'est le choix habituel.
- **Mosh** : un terminal qui résiste à un réseau changeant ou instable. Shellglow démarre le programme Mosh installé sur votre ordinateur (sous Windows, via WSL).
- **Telnet** et **Rlogin** : des terminaux plus anciens, sans chiffrement, encore utilisés par certains équipements réseau.
- Port série : un équipement sur un port COM ou un adaptateur USB, avec **Port série**, **Vitesse**, **Bits de données**, **Parité**, **Bits d'arrêt** et **Contrôle de flux**. Laissez le port sur **Choisir au démarrage** pour le choisir à chaque fois.
- Shell local : un terminal sur cet ordinateur. **Programme** est le shell à lancer (vide pour le **Shell par défaut**).
- **WSL** : une distribution Linux installée dans Windows, choisie sous **Distribution**.
- **SFTP**, **FTP** et **S3** : stockage de fichiers, ouvert sur la page [Fichiers](#files). FTP a un choix de **Chiffrement** ; S3 a **Clé d'accès**, **Clé secrète**, **Région** et **Compartiment**. Un serveur dont l'adresse commence par http:// n'est pas chiffré.
- **WebDAV** : stockage de fichiers sur des serveurs comme Nextcloud, ownCloud et de nombreux NAS, ouvert sur la page [Fichiers](#files). **Adresse du dossier** est l'adresse complète du dossier à ouvrir, par exemple https://cloud.example.com/remote.php/dav/files/moi. Laissez **Nom d'utilisateur** vide pour un serveur qui n'en demande pas. Les fichiers de plus de 16 Mo ne peuvent pas être envoyés à un serveur qui a besoin de la taille d'un fichier avant qu'il arrive.
- **Azure Blob Storage** : le stockage de fichiers de Microsoft, ouvert sur la page [Fichiers](#files). Saisissez le nom du compte dans **Compte de stockage**, choisissez **Clé du compte** ou **Jeton SAS** dans **Se connecter avec**, et collez la clé ou le jeton. Les conteneurs apparaissent comme des dossiers ; remplissez **Conteneur** quand la clé ou le jeton ne peut en utiliser qu'un. Laissez **Serveur (vide pour Azure)** vide, ou donnez une autre adresse, par exemple http://127.0.0.1:10000/devstoreaccount1 pour l'émulateur Azurite.
- **Google Cloud Storage** : le stockage de fichiers de Google, ouvert sur la page [Fichiers](#files). Choisissez **Clés HMAC** dans **Se connecter avec** et donnez la **Clé d'accès** et la **Clé secrète**, ou choisissez **Clé du compte de service** et collez tout le fichier JSON fourni par Google pour le compte de service. Les compartiments apparaissent comme des dossiers ; remplissez **Compartiment** quand la clé ne peut en utiliser qu'un. Laissez **Serveur (vide pour Google)** vide.
- **VNC** et **RDP** : l'écran d'un autre ordinateur, dans un onglet ou un volet à côté de vos terminaux. Voir [Bureaux à distance](#hosts-desktops).
- **XDMCP** : un bureau X distant, ouvert avec un serveur X installé sur votre ordinateur.
- Page web, et fichier, dossier ou lien : ouverts avec votre navigateur ou le programme qu'utilise votre système.

Votre organisation peut désactiver certains de ces types. La connexion indique alors qu'elle n'est pas autorisée.

@index: protocoles; types de connexion; SSH; Telnet; port série; Mosh; WSL; RDP; VNC; SFTP; FTP; S3; WebDAV; Nextcloud; Azure; Azure Blob Storage; Google Cloud Storage; GCS; bureau à distance

## Bureaux à distance {#hosts-desktops}

Un hôte de type **RDP** (un bureau à distance Windows) ou **VNC** s'ouvre dans un onglet, comme un terminal. Vous pouvez le diviser, le faire glisser à côté d'un terminal, le déplacer dans une fenêtre à part et le conserver dans un espace de travail. Ce que vous tapez n'est jamais envoyé à plusieurs bureaux à distance à la fois. La **Mise à l'échelle** et le **Presse-papiers**, choisis dans la barre d'outils, sont gardés avec l'hôte : l'éditeur d'hôte les affiche et peut les changer, et une nouvelle connexion utilise ce que l'hôte indique alors.

#### La barre d'outils

La barre au-dessus de l'image indique comment la connexion est protégée et contient ses outils :

- **À propos de cette connexion** : le protocole, la façon dont elle est chiffrée, si vous vous êtes authentifié avant que l'ordinateur distant n'affiche quoi que ce soit (authentification au niveau du réseau), et l'empreinte de son certificat.
- **Envoyer les touches à l'ordinateur distant** et **Rendre le clavier** : tant que l'ordinateur distant a le clavier, la barre le dit, et les raccourcis de Shellglow y sont tapés au lieu d'agir ici. **Ctrl+Alt+Début** rend toujours le clavier.
- **Envoyer des touches spéciales** : Ctrl+Alt+Suppr, la touche Windows, Alt+Tab et d'autres que votre ordinateur garde pour lui. **Garder la touche Windows pour cet ordinateur** se trouve dans le même menu.
- **Presse-papiers** : si le texte copié peut aller vers l'ordinateur distant, en venir, les deux, ou ni l'un ni l'autre. Au départ, ni l'un ni l'autre. Seul le texte est partagé, jamais des fichiers ni des images.
- **Regarder seulement : ne rien envoyer** : aucune touche, aucun clic ni aucun texte du presse-papiers n'est envoyé.
- **Ajuster au volet**, **Taille réelle** et **Échelle et résolution**, pour le zoom, l'étirement et une taille fixe de l'écran distant. Changer la taille de l'écran distant reconnecte.
- **Plein écran** (**Ctrl+Alt+Entrée**) : amenez le pointeur au bord supérieur pour faire revenir la barre d'outils.
- **Se reconnecter**, **Déconnecter** et **Paramètres de ce bureau**.

#### La saisie

En RDP, ce que vous tapez est envoyé sous forme de caractères, quel que soit votre clavier. Certains serveurs, comme xrdp sous Linux, ne peuvent taper que ce qu'un clavier américain possède : un caractère comme é, ç ou € n'y arrive pas. Un accent seul, comme ^ ou ~ sur une touche qui attend la lettre suivante, n'arrive sur aucun serveur. Copiez ces caractères et collez-les ; le **Presse-papiers** doit laisser le texte aller vers l'ordinateur distant. Dans une telle session, gardez la disposition de clavier américaine : avec une autre, d'autres caractères arrivent.

#### Certificats et chiffrement

La première fois que vous vous connectez à un serveur RDP dont votre ordinateur ne reconnaît pas encore le certificat, Shellglow affiche l'empreinte du certificat et demande avant de s'authentifier. Si ce certificat change plus tard, Shellglow vous avertit avant d'envoyer quoi que ce soit, comme pour une clé SSH qui a changé. Ne l'acceptez que si vous savez pourquoi il a changé.

Une connexion VNC est **Chiffré**, **Par un tunnel SSH** ou **Non chiffré**, et la barre d'outils dit toujours lequel. Avant d'afficher un écran non chiffré, Shellglow demande. La connexion au serveur est alors déjà faite : si celui-ci demande un mot de passe, quelqu'un sur le réseau pourrait le découvrir. N'utilisez ce mot de passe nulle part ailleurs. Pour le protéger, donnez à l'hôte un hôte de rebond (voir [Hôtes de rebond et proxys](#hosts-jump)).

Quand Shellglow se verrouille, les bureaux à distance restent connectés, mais rien d'eux n'est affiché et rien ne leur est envoyé jusqu'à votre retour.

#### Dans l'éditeur d'hôte

- **Ouvrir dans** : **Comme l'indiquent les Paramètres**, **Un onglet Shellglow** ou **Le programme du système** (Connexion Bureau à distance ou FreeRDP pour RDP, une visionneuse VNC pour VNC).
- **Taille de l'écran distant** : vide pour suivre le volet, ou une taille comme 1920x1080.
- Pour RDP : **Domaine**, **Couleurs** et **Qualité**. Pour VNC : **Couleurs** et **Encodage**.
- **Utiliser tous les écrans de cet ordinateur** : pour RDP dans le programme du système.

Les mêmes choix pour tous les hôtes se trouvent dans les Paramètres, sous **Bureaux à distance**.

#### Ce qui demande le programme du système

Le client RDP de Shellglow s'authentifie avec un nom et un mot de passe. Il ne passe pas par une passerelle Bureau à distance, ne s'authentifie pas avec le compte Windows que vous utilisez déjà, ne s'étend pas sur plusieurs écrans et ne partage ni lecteurs, ni imprimantes, ni cartes à puce, ni son, ni fichiers. Pour cela, choisissez **Le programme du système**. Votre organisation peut décider lequel des deux peut être utilisé et ce que le presse-papiers peut faire.

@index: bureau à distance; RDP; VNC; plein écran; Ctrl+Alt+Suppr; presse-papiers; certificat; empreinte; regarder seulement; échelle; résolution; NLA; passerelle Bureau à distance; touches spéciales; disposition de clavier; xrdp

## Groupes {#hosts-groups}

Les groupes gardent votre liste en ordre, et vous évitent de taper sans cesse les mêmes paramètres.

Choisissez **Nouveau groupe** pour en créer un. Un groupe a un **Nom**, et peut se trouver dans un autre groupe : choisissez celui-ci sous **Groupe**. Cliquez sur un groupe pour l'ouvrir ; le chemin en haut de la liste (comme **Tous les hôtes / Lab / Switches**) vous permet de remonter.

Chaque carte de groupe a deux boutons : **Se connecter à tous**, qui ouvre chaque hôte du groupe, et **Modifier le groupe**.

#### Mettre un hôte dans un groupe

Faites glisser la carte d'un hôte sur la carte d'un groupe : le groupe s'éclaire, et quand vous relâchez, l'hôte y est. Pour sortir un hôte, ouvrez son groupe et faites-le glisser sur un nom du chemin en haut : sur **Shellglow**, il revient hors de tout groupe ; sur un autre nom, il va dans ce groupe. Appuyez sur Échap pendant le glisser pour laisser l'hôte où il était. Un message indique où il est allé, avec **Annuler**.

Au clavier, ouvrez l'hôte avec **Modifier** et choisissez son **Groupe**.

#### Masquer les groupés

Au niveau supérieur, la liste affiche tous les hôtes, y compris ceux qui sont dans des groupes. Dans un groupe, elle affiche les hôtes directement dans ce groupe, et une recherche ou une étiquette y cherche aussi dans les groupes en dessous. Activez **Masquer les groupés**, à côté de **Masquer hors ligne**, et chaque hôte ne s'affiche que dans son propre groupe, y compris pendant une recherche : au niveau supérieur, seuls les hôtes hors de tout groupe. Shellglow s'en souvient.

#### Paramètres transmis

Un groupe a la plupart des paramètres d'un hôte : nom d'utilisateur, mot de passe, clé, identité, hôte de rebond, proxy, maintien de connexion, options SSH, couleurs et plus. Tout ce qu'un hôte laisse vide, il le prend de son groupe. Si le groupe le laisse vide aussi, cela vient du groupe au-dessus, et ainsi de suite. Le groupe le plus proche l'emporte toujours.

Les informations d'identification vont ensemble. Un hôte qui a son propre mot de passe, sa propre clé ou sa propre identité enregistrée ne prend rien de tout cela de ses groupes, de sorte qu'un mot de passe venant d'un endroit n'est jamais mélangé à une clé venant d'un autre.

Les variables d'environnement sont combinées : celles de l'hôte viennent d'abord, puis celles qu'ajoutent ses groupes.

@index: groupes; dossiers; paramètres hérités; paramètres transmis; héritage; Se connecter à tous; groupes imbriqués; glisser-déposer; déplacer vers un groupe; Masquer les groupés

## S'identifier {#hosts-sign-in}

Shellglow peut vous identifier sur un hôte de plusieurs façons. Il essaie ce avec quoi l'hôte est configuré, et vous demande quand il lui faut davantage.

- **Mot de passe** : tapez-le dans l'éditeur d'hôte pour le conserver dans le coffre chiffré (le champ indique alors **Conservé dans le coffre**). Laissez-le vide, et il indique **Demander à chaque fois**. Le champ du mot de passe n'apparaît qu'une fois que vous avez [un coffre](#vault).
- **Clé** : une clé SSH, choisie sous **Clé** (voir [Clés sur un hôte](#hosts-keys)).
- **Agent SSH** : activez **Utiliser l'agent SSH** pour utiliser les clés que détient l'agent SSH de votre système. **Transférer l'agent** permet au serveur d'utiliser ces clés pendant que vous êtes connecté ; ne l'activez que pour des serveurs de confiance.
- Shellglow lit le premier **CertificateFile** à chaque connexion. Le certificat doit correspondre à la clé privée. Les certificats de l’agent SSH fonctionnent aussi.
- **Identité** : un nom d'utilisateur et un mot de passe enregistrés que vous pouvez partager entre plusieurs hôtes, créés sur la page **Clés** sous **Clés et identités**.

#### Quand Shellglow demande

Si un hôte n'a pas de nom d'utilisateur ou de mot de passe, Shellglow demande **S'identifier sur** l'hôte, avec des champs pour le nom d'utilisateur et le mot de passe. Laissez le mot de passe vide pour vous identifier avec une clé. Si le mot de passe est faux, il indique **Cela n'a pas fonctionné. Vérifiez le nom d'utilisateur et le mot de passe.** et redemande.

Activez **Mémoriser cette identification** pour garder ce que vous avez tapé pour la prochaine fois : le mot de passe va dans le coffre. Pour une connexion rapide, l'hôte est aussi enregistré dans votre liste.

Une clé protégée par une phrase secrète demande **Phrase secrète de la clé**, suivi de son nom.

@index: s'identifier; identification; mot de passe; Demander à chaque fois; Mémoriser cette identification; agent SSH; certificat; phrase secrète; authentification

### Clés sur un hôte {#hosts-keys}

Une clé SSH vous identifie sans mot de passe, et elle est plus sûre qu'un mot de passe.

Dans l'éditeur d'hôte, choisissez une clé sous **Clé**. La liste contient les clés de la page **Clés**, où vous pouvez créer une nouvelle clé, en importer une que vous avez déjà, et placer sa moitié publique sur un serveur (voir [Clés](#keys)).

Si la clé a une phrase secrète, Shellglow la demande quand il en a besoin.

**Identité**, à côté de **Clé**, choisit plutôt une identité enregistrée : un nom d'utilisateur avec un mot de passe (ou une référence de gestionnaire de mots de passe) que plusieurs hôtes partagent. Créez-en une sur la page **Clés** avec **Nouvelle identité**.

Comme les autres paramètres, une clé peut être définie sur un groupe et transmise à chaque hôte qu'il contient (voir [Groupes](#hosts-groups)).

@index: clés; clé SSH; clé sur un hôte; identité enregistrée; Nouvelle identité

### Identifiants des gestionnaires de mots de passe {#hosts-managers}

Si vous avez connecté un gestionnaire de mots de passe dans Shellglow (Passbolt, Bitwarden, 1Password ou Proton Pass, voir [Gestionnaires de mots de passe](#managers)), Shellglow peut vous identifier sur vos hôtes avec les identifiants qu'il conserve.

#### Quand vous vous connectez

Quand une connexion demande sous quel nom s'identifier, Shellglow cherche dans vos gestionnaires de mots de passe les identifiants dont l'adresse web correspond à l'adresse de l'hôte. Quand l'adresse d'un identifiant indique un port, ce doit être le port par lequel on atteint l'hôte. Ils sont affichés sous forme de boutons, comme **De Passbolt : web-01 (deploy)**. Choisissez-en un pour vous identifier avec : le mot de passe est lu et utilisé sans jamais être affiché. Ou tapez vous-même le nom d'utilisateur et le mot de passe, sous **Ou saisissez-les :**.

Activez **Lier cet hôte à l'identifiant que je choisis**, et la fois suivante l'hôte s'identifie avec lui tout seul. Seul l'endroit où le mot de passe est conservé est enregistré, jamais le mot de passe.

#### Dans l'éditeur d'hôte

Un hôte sans mot de passe propose **Utiliser un identifiant d'un gestionnaire de mots de passe**. Cela liste les identifiants correspondant à l'adresse de l'hôte, et **Rechercher tous les identifiants par nom** en trouve n'importe quel autre. En choisir un remplit la référence (et le nom d'utilisateur, s'il était vide). Vous pouvez aussi taper vous-même une référence sous **Accès**, dans **Référence du gestionnaire de mots de passe**, par exemple **op://vault/item/password**.

Proton Pass ne peut pas lister ses identifiants, il n'est donc utilisé que par référence. Shellglow ne propose que les identifiants des gestionnaires de mots de passe que votre organisation autorise.

@index: gestionnaire de mots de passe; Passbolt; Bitwarden; 1Password; Proton Pass; identifiants; référence du gestionnaire de mots de passe; lier un identifiant

## Hôtes de rebond et proxys {#hosts-jump}

Certains serveurs ne peuvent être atteints qu'en passant par un autre, ou par un proxy. Vous configurez cela sous **Accès** dans l'éditeur d'hôte.

#### Hôtes de rebond

Sous **Passer par**, choisissez un autre hôte SSH de votre liste. Shellglow se connecte d'abord à cet hôte, et atteint celui-ci à travers lui. Rien de plus ne s'ouvre sur votre ordinateur : le rebond reste à l'intérieur de la connexion. Shellglow refuse une chaîne d'hôtes de rebond qui revient sur elle-même.

Pour passer par plusieurs hôtes à la suite, tapez-les dans la connexion rapide avec **-J**, par exemple **ssh -J gate1,gate2 anna@inner**, ou importez-les depuis un fichier de configuration SSH.

#### Proxys

Sous **Proxy**, choisissez **SOCKS5**, **HTTP** ou **Commande** :

- pour SOCKS5 et HTTP, indiquez l'**Adresse du proxy** et son **Port**, ainsi que le **Nom d'utilisateur du proxy** et le **Mot de passe du proxy** s'il les demande. Le mot de passe est conservé dans le coffre, pour cette adresse seulement : changez l'adresse ou le port et Shellglow l'oublie ;
- pour **Commande**, tapez le programme à lancer, en utilisant **%host**, **%port** et **%user** là où vont les informations de l'hôte.

#### Garder la liaison ouverte

**Maintenir la connexion toutes les (secondes)** envoie de temps en temps un petit message, pour que les routeurs ne coupent pas une connexion silencieuse. La valeur par défaut est toutes les 60 secondes ; 0 le désactive.

@index: hôte de rebond; bastion; ProxyJump; proxy; SOCKS5; proxy HTTP; commande proxy; maintien de connexion; keep-alive

## Recherche, étiquettes et favoris {#hosts-search}

#### Rechercher

Tapez dans la zone en haut de la page **Hôtes** et la liste se réduit au fil de la saisie. La recherche porte sur le libellé, l'adresse, le nom d'utilisateur, les étiquettes, les notes et le type de chaque hôte, dans tous les groupes situés sous celui où vous êtes. Si vous tapez plusieurs mots, tous doivent correspondre.

Si rien ne correspond, la page indique **Rien trouvé**, et **Entrée** se connecte à ce que vous avez tapé comme à une adresse.

#### Étiquettes

Donnez des étiquettes à un hôte dans l'éditeur d'hôte, séparées par des virgules. Chaque étiquette utilisée apparaît comme un bouton en haut de la liste. Cliquez sur une étiquette pour n'afficher que les hôtes qui l'ont ; cliquez sur plusieurs pour afficher les hôtes qui les ont toutes. Cliquez de nouveau pour désactiver une étiquette.

#### Favoris et tri

Choisissez **Favori** dans le menu d'un hôte pour le marquer d'une étoile. Quand la liste est triée **Par nom**, les favoris viennent en premier.

Le choix de tri propose aussi **Par dernière utilisation**, et **Par adresse**, qui met les adresses dans leur ordre naturel (10.0.0.9 avant 10.0.0.10).

@index: recherche; trouver un hôte; étiquettes; tags; filtre; favoris; étoile; tri

## Historique des sessions {#hosts-history}

En bas de la page **Hôtes**, **Historique** liste les sessions que vous avez ouvertes récemment, y compris les connexions rapides que vous n'avez jamais enregistrées. Cliquez sur l'une d'elles pour la rouvrir. Les bureaux à distance auxquels vous vous êtes connecté y figurent aussi, sous le nom actuel de leur hôte. Celui dont l'hôte a été supprimé ne peut pas être ouvert d'ici.

Faites un clic droit sur une entrée pour **Se connecter** et **Retirer de l'historique**. **Effacer l'historique** vide toute la liste et oublie aussi les commandes que vous avez tapées.

#### Garder une connexion rapide

Une connexion rapide peut être enregistrée comme hôte pendant qu'elle est ouverte : faites un clic droit sur son onglet et choisissez **Enregistrer la session**. Si vous avez renommé l'onglet, **Enregistrer ce nom** enregistre l'hôte sous le nouveau nom. Shellglow indique alors que l'hôte fait maintenant partie de vos hôtes.

#### Commandes que vous avez tapées

Shellglow retient aussi les commandes que vous tapez, pour pouvoir vous les suggérer : dans un terminal, appuyez sur **Ctrl+Espace** pour obtenir une liste, puis utilisez les flèches et **Entrée**. Les mots de passe et autres secrets ne sont jamais conservés dans cet historique. Il contient les 5 000 commandes les plus récentes ; **Effacer l'historique**, ici ou dans **Paramètres** › **Historique**, les oublie toutes.

Votre organisation peut désactiver l'historique. La section **Historique** n'apparaît alors pas.

@index: historique; sessions récentes; Effacer l'historique; Enregistrer la session; suggestions de commandes; Ctrl+Espace

## Hôtes hors ligne {#hosts-offline}

Shellglow vérifie de temps en temps si chaque hôte enregistré répond, et grise l'icône d'un hôte qui ne répond pas. Pointez une icône grisée pour voir ce que la dernière vérification a trouvé et quand ; un lecteur d'écran l'annonce avec l'hôte.

Une vérification ouvre une connexion vers le port de l'hôte, le même port qu'utiliserait une session, et la referme aussitôt : rien n'est envoyé et personne ne s'identifie. Une session qui se connecte compte aussi comme une réponse, et une session qui échoue ou tombe déclenche aussitôt une nouvelle vérification.

Pour qu'un hôte ne clignote pas entre les deux états, un hôte n'est dit hors ligne qu'après trois vérifications de suite en échec sur au moins une minute. Une seule réponse suffit pour l'afficher de nouveau en ligne. Tant qu'un hôte n'a pas été vérifié, rien n'est affiché. Une vérification qui ne dit rien de l'hôte, par exemple quand cet ordinateur n'a pas de réseau ou aucune sortie, ou qu'un nom est encore en cours de résolution depuis la vérification précédente, ne change rien.

Les hôtes qui répondent sont vérifiés toutes les deux minutes. Les hôtes hors ligne sont vérifiés de moins en moins souvent, jusqu'à toutes les dix minutes. Seules quelques vérifications ont lieu en même temps, et rien n'est vérifié tant que Shellglow est verrouillé.

Certains hôtes ne sont jamais vérifiés par le réseau : les ports série, les shells et WSL de cet ordinateur, les fichiers et les pages web, le stockage S3, WebDAV, Azure et Google, XDMCP, et les hôtes atteints via un hôte de rebond ou un proxy. Les shells et systèmes WSL de cet ordinateur sont affichés en ligne quand leur programme est trouvé (PowerShell, l'Invite de commandes et Git Bash sous **Cet ordinateur** le sont toujours), et grisés avec **Introuvable sur cet ordinateur** quand il ne l'est pas.

**Masquer hors ligne**, à côté du choix de tri, retire de la liste les hôtes hors ligne. Shellglow s'en souvient. Quand tous les hôtes sont masqués, la page le dit, avec **Afficher les hôtes hors ligne**.

Pour arrêter les vérifications, désactivez **Indiquer les hôtes hors ligne** dans [Paramètres](#settings), sous **Hôtes**. Votre organisation peut aussi les désactiver.

@index: hors ligne; en ligne; joignabilité; injoignable; grisé; Masquer hors ligne; point rouge; état de l'hôte

## Importer et exporter {#hosts-import}

#### Importer

Choisissez **Importer des hôtes** › **Importer** dans **Paramètres** › **Hôtes**, ou **Importer** sur la page **Hôtes** tant qu'elle est encore vide. Shellglow demande **Où sont vos hôtes actuellement ?** et liste les sources qu'il sait lire :

- **OpenSSH** : le fichier « config » de votre dossier .ssh ;
- **PuTTY** : **Lire depuis cet ordinateur**, ou un fichier .reg exporté depuis un autre ordinateur ;
- **SecureCRT**, **mRemoteNG** et **SuperPuTTY** : un fichier .xml exporté depuis ces programmes (Shellglow vous explique comment) ;
- **Un autre programme, ou un tableur** : un fichier CSV. Si votre programme ne sait pas exporter, choisissez **Enregistrer une feuille vide**, remplissez une ligne par hôte, puis choisissez-la ici ;
- **Un autre Shellglow** : un fichier créé avec **Exporter**.

Shellglow lit le fichier et affiche **Voici ce qui a été trouvé** avant d'ajouter quoi que ce soit. Les hôtes que vous avez déjà sont marqués comme déjà présents, ou comme recevant des informations en plus. Choisissez **Importer** pour les ajouter.

Si le fichier n'indique pas quelle colonne contient l'adresse, Shellglow demande **Que contient chaque colonne ?** et montre un exemple de chacune. Indiquez laquelle est l'**Adresse**, puis choisissez ce que contiennent les autres ou laissez-les de côté. Désactivez **La première ligne nomme les colonnes** si la première ligne est déjà un hôte. Pour les autres feuilles, **Modifier les colonnes** y mène aussi. Une ligne inutilisable, par exemple parce que son port n'est pas un nombre, est laissée de côté, et Shellglow dit laquelle.

**Les mots de passe ne sont jamais importés.** Vous les tapez la première fois que vous vous connectez.

**Lire depuis cet ordinateur** lit aussi les fichiers que votre configuration OpenSSH inclut depuis votre dossier .ssh et le dossier SSH du système. Si vous choisissez plutôt un fichier de configuration, les fichiers qu'il inclut sont indiqués, mais pas lus. Rien de ce qu'elle contient n'est exécuté pendant la lecture. Si un hôte lance un programme sur cet ordinateur à la connexion (ProxyCommand), la commande est affichée avant l'importation. Votre organisation peut empêcher ces programmes. Shellglow ne modifie jamais vos fichiers SSH.

Pour actualiser, sélectionnez **OpenSSH** et choisissez à nouveau le même fichier. Vous pouvez rechercher chaque alias. **Paramètres OpenSSH effectifs** indique l’origine des valeurs. Vérifiez l’adresse, le port, le nom d’utilisateur et l’intervalle de maintien de connexion, puis appliquez les changements ensemble ou annulez. Les hôtes retirés, les noms locaux, les notes, les moyens de connexion et les relais restent enregistrés. Rétablissez les fichiers manquants au chemin indiqué ou choisissez une autre clé dans la fiche de l’hôte. Shellglow ignore les clés manquantes et essaie les autres méthodes autorisées.

#### Exporter

Dans **Paramètres** › **Hôtes**, choisissez **Exporter les hôtes** › **Exporter** pour enregistrer vos hôtes et groupes dans un fichier, afin de les déplacer vers un autre ordinateur ou de les partager. Le fichier ne contient aucun mot de passe, ni aucune référence à l'endroit où vous les conservez.

@index: importer; exporter; importation; exportation; configuration OpenSSH; PuTTY; SecureCRT; mRemoteNG; CSV; colonnes d'une feuille; déplacer les hôtes vers un autre ordinateur
