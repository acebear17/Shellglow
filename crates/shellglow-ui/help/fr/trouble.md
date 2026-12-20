# Dépannage {#trouble}

Quand quelque chose ne va pas, Shellglow le dit en termes simples : dans le volet de terminal d'une connexion, ou dans un court message en bas de la fenêtre. Les premiers mots disent de quel genre de problème il s'agit ; la suite vient de la connexion elle-même et dit exactement ce qui s'est passé. Cette seconde partie peut être en anglais.

Les pages de ce chapitre expliquent les messages que vous risquez le plus de voir et ce qu'il faut essayer :

- [Erreurs de connexion](#trouble-connect) : la connexion ne s'est pas ouverte.
- [Quand une session se termine](#trouble-ended) : elle était ouverte, puis s'est fermée.
- [La clé du serveur a changé](#trouble-host-key).
- [L'identification échoue sans cesse](#trouble-sign-in).
- [Fichiers et transferts](#trouble-files).
- [Un port de redirection est déjà utilisé](#trouble-port).
- [Shellglow s'est fermé de manière inattendue](#trouble-crash).
- [Linux : le coffre a besoin d'un trousseau](#trouble-keyring).
- [Lancer Shellglow en ligne de commande](#trouble-command-line).
- [Où Shellglow conserve vos données](#trouble-data).

Si votre organisation assure une assistance, ses coordonnées figurent dans **Paramètres**, **À propos** (voir [À propos](#settings-about)).

@index: dépannage; problèmes; erreurs; messages d'erreur; assistance; support

## Erreurs de connexion {#trouble-connect}

Une connexion qui ne peut pas s'ouvrir affiche un message qui commence par l'un de ceux-ci :

- **Connexion impossible.** Le serveur n'a pas pu être atteint, ou la connexion s'est rompue pendant son établissement.
- **Échec de l'identification.** Le serveur a été atteint mais n'a pas accepté votre identité. Voir [L'identification échoue sans cesse](#trouble-sign-in).
- **L'identité du serveur n'est pas fiable :** la clé du serveur n'a pas été acceptée. Voir [La clé du serveur a changé](#trouble-host-key).
- **Non autorisé.** Une règle l'empêche : souvent une règle de votre organisation.
- **Cela n'a pas fonctionné.** Tout le reste ; la suite du message dit quoi.

#### Détails fréquents et que faire

- "did not answer on port ... It may be off, or you may need to turn on a VPN" : rien n'a répondu en 15 secondes. Vérifiez l'adresse et le port de l'hôte, que le serveur est allumé, et si vous avez besoin d'un VPN.
- Un message du système après l'hôte et le port, comme une connexion refusée ou un nom inconnu : vérifiez l'orthographe de l'adresse, et qu'un serveur SSH fonctionne sur ce port.
- "the server closed the connection. It may be restarting, or refusing this computer after several failed sign-ins" : attendez un peu, puis réessayez ; si cela se reproduit, adressez-vous à l'administrateur du serveur.
- "took too long to sign in" : le serveur ou le réseau est très lent. Réessayez.
- "this computer and the server have no ... in common" : le serveur ne parle que d'anciens algorithmes. Si vous lui faites confiance, ouvrez l'éditeur de l'hôte et activez **Autoriser les anciens algorithmes** (uniquement pour les anciens équipements : ces algorithmes sont faibles). Si votre organisation ne les autorise pas, le message nomme le paramètre qui les limite.
- "the SOCKS proxy ...", "the proxy answered ...", "the proxy command didn't start" : le problème vient du proxy de l'hôte. Vérifiez son adresse, son port et son identification.
- "... through (un hôte de rebond) ..." : l'hôte de rebond a été atteint, mais il n'a pas pu atteindre l'hôte suivant.
- "no X server is running" : l'hôte a le transfert X11 activé, mais aucun serveur X ne fonctionne sur cet ordinateur. Démarrez-en un, ou désactivez le transfert X11 pour cet hôte.
- Le transfert non fiable n'a pas pu être mis en place, ou nécessite xauth ou un serveur X : rien n'a été transféré. Installez xauth, utilisez un serveur X doté de l'extension SECURITY, ou désactivez **Transfert X11 non fiable** pour cet hôte si vous confiez votre écran et votre clavier au serveur. Un seul programme X11 peut aussi être refusé à part (aucun cookie n'a pu être créé, ou le serveur X a disparu) : il ne s'ouvre pas, et les programmes déjà connectés continuent tant que le serveur X fonctionne.

Une connexion qui a fonctionné puis s'est coupée, c'est autre chose : voir [Quand une session se termine](#trouble-ended).

@index: connexion impossible; connexion refusée; délai dépassé; expiration; VPN; proxy; hôte de rebond; anciens algorithmes; aucun algorithme en commun

## Quand une session se termine {#trouble-ended}

Quand une session se ferme, son volet dit pourquoi, et le volet d'un hôte a un bouton **Se reconnecter**. Appuyer sur **Entrée** dans le volet fait la même chose.

- **Déconnecté : le shell sur le serveur s'est terminé.** Vous avez tapé exit ou logout, ou la commande s'est terminée. Rien d'anormal.
- **Le shell sur le serveur s'est terminé avec le code (un nombre).** Le shell ou la commande s'est terminé avec un code d'erreur.
- **Le serveur a arrêté le shell (signal ...).** Le serveur l'a arrêté, par exemple parce que le processus a été tué.
- **Le serveur a fermé la connexion.** Le serveur a mis fin à toute la connexion, sans dire pourquoi : il est peut-être en train de redémarrer.
- **Le serveur a fermé la connexion avec le message : ...** La même chose, avec la raison donnée par le serveur.
- **Le serveur a fermé cette session.** Le serveur a fermé ce terminal, mais pas la connexion.
- **Le serveur ne répondait plus, la connexion a donc expiré.** Plusieurs vérifications de maintien de la connexion sont restées sans réponse : le réseau ou le serveur s'est figé.
- **La connexion a été perdue : le réseau ou le serveur a disparu.** Le réseau a été coupé, ou le serveur s'est arrêté.
- **Le programme s'est terminé.** Un terminal sur cet ordinateur s'est terminé.
- **Session terminée :** suivi de toute autre raison.

#### Reconnexion automatique

Quand une connexion qui fonctionnait se coupe (et non quand le shell sur le serveur se termine) et que **Se reconnecter automatiquement** est activé, le volet affiche **Connexion perdue. Nouvelle tentative dans (secondes) s** et réessaie. L'attente double après chaque tentative échouée, jusqu'à **Attente maximale entre les reconnexions (secondes)**. Voir [Paramètres SSH](#settings-ssh). Fermer l'onglet arrête les tentatives.

@index: session terminée; déconnecté; connexion perdue; expiration; reconnexion; se reconnecter; code de sortie

## La clé du serveur a changé {#trouble-host-key}

Chaque serveur SSH a une clé qui prouve qu'il s'agit du même serveur que la dernière fois. Shellglow mémorise la clé de chaque serveur auquel vous faites confiance, et la vérifie à chaque connexion.

La première fois que vous vous connectez à un serveur, Shellglow demande **Faire confiance à (serveur) ?** avec son empreinte. Si vous le pouvez, comparez-la avec celle que vous donne l'administrateur du serveur.

Si un serveur connu présente une clé différente, un avertissement apparaît à la place : **La clé de (serveur) a changé**, avec « Quelqu'un se fait peut-être passer pour ce serveur, ou il a été réinstallé. Ne continuez que si vous savez pourquoi. ». Il indique le type de clé et l'empreinte **Avant** et **Maintenant**. Vous pouvez choisir :

- **Annuler** : ne pas se connecter. Le volet indique alors **L'identité du serveur n'est pas fiable : its key has changed**, avec la nouvelle empreinte.
- **Cette fois seulement** : se connecter maintenant sans mémoriser la nouvelle clé.
- **Faire confiance** : mémoriser la nouvelle clé à partir de maintenant.

Ne faites confiance à une clé modifiée que si vous savez pourquoi elle a changé, par exemple parce que le serveur a été réinstallé ou remplacé. Si vous ne savez pas, demandez d'abord à son administrateur.

Les clés que Shellglow mémorise sont listées sous **Serveurs connus** dans la page **Clés**, où **Oublier** en supprime une (voir [Clés](#keys)). Le paramètre **Clés d'hôte inconnues** décide de ce qui se passe avec les serveurs jamais vus ; avec **Serveurs connus uniquement**, un nouveau serveur est refusé avec "its key is not known". Une clé modifiée n'est jamais acceptée sans demander.

@index: clé d'hôte modifiée; clé du serveur a changé; empreinte; serveurs connus; faire confiance au serveur; homme du milieu; identité du serveur

## L'identification échoue sans cesse {#trouble-sign-in}

Quand un serveur ne vous laisse pas entrer, le message nomme le serveur et l'utilisateur, puis dit ce qui n'a pas fonctionné et quoi faire, par exemple "web1 n'a pas accepté l'identification de admin. Votre clé SSH n'a pas fonctionné, et le serveur n'autorise pas les mots de passe. Vérifiez le nom d'utilisateur, ou ajoutez votre clé au serveur." :

- **Votre clé SSH** : la clé choisie dans l'hôte. Si vous avez fermé la demande de sa phrase secrète, le message dit qu'elle n'a pas été essayée.
- **Les clés de votre agent SSH** : les clés que détient l'agent SSH de votre système.
- **Le serveur n'autorise pas les mots de passe** : il n'accepte que des clés, Shellglow n'a donc pas demandé de mot de passe.
- **Les questions du serveur** : ce que le serveur a demandé, comme un code à usage unique.
- **Le serveur a accepté une partie de l'identification, mais en demande davantage** : il veut deux méthodes d'identification, et Shellglow n'a pas pu fournir la seconde.

Que faire :

- Vérifiez le nom d'utilisateur dans l'hôte. Quand un mot de passe est erroné, Shellglow redemande avec « Cela n'a pas fonctionné. Vérifiez le nom d'utilisateur et le mot de passe. »
- Sur le serveur, vérifiez que le compte a le droit d'utiliser SSH. Certains systèmes, comme OPNsense, refusent un compte sans shell de connexion ou hors d'un groupe autorisé, même avec la bonne clé.
- Pour une clé avec phrase secrète, "the passphrase is wrong, or the key is damaged" signifie que la phrase secrète ne l'a pas ouverte.
- Un mot de passe enregistré dans le coffre ou lu dans un gestionnaire de mots de passe peut être périmé : modifiez-le dans l'éditeur de l'hôte.
- Les serveurs raccrochent après quelques tentatives échouées. Si vous voyez ensuite "the server closed the connection", attendez avant de réessayer.
- "(serveur) keeps asking" : le serveur a posé question sur question sans jamais finir ; adressez-vous à son administrateur.

Voir [Ajouter et modifier un hôte](#hosts-add) et [Clés](#keys).

@index: échec de l'identification; échec de l'authentification; mot de passe erroné; phrase secrète; clé SSH; agent; permission refusée

## Fichiers et transferts {#trouble-files}

Les transferts apparaissent dans la liste sous le navigateur de fichiers. Chacun peut être mis en pause avec **Pause**, repris avec **Reprendre**, relancé avec **Réessayer** quand il a échoué, et arrêté ou effacé avec **Arrêter ou effacer**. **Réessayer** garde les fichiers terminés et continue ceux qui étaient à moitié copiés.

Messages fréquents :

- **Non autorisé. the server doesn't let you do that** : votre utilisateur n'a pas l'autorisation à cet endroit sur le serveur. Choisissez un autre dossier, ou adressez-vous à l'administrateur du serveur.
- **Cela n'a pas fonctionné. not found: there is no such file or folder** : l'élément a été déplacé ou supprimé entre-temps. Actualisez.
- **Connexion impossible. the connection was lost during the download** (ou upload) : la connexion a été coupée. Utilisez **Réessayer** une fois qu'elle est rétablie.
- "the file has changed meanwhile" : un fichier à moitié copié ne peut pas être continué parce que l'original a changé. Recommencez-le.
- "it isn't certain where that path leads" : Shellglow a refusé un chemin dont il ne pouvait pas vérifier l'emplacement réel sur le serveur.

Si Shellglow demande avant de remplacer des fichiers, c'est **Confirmer avant d'écraser** ; les fichiers cachés ne s'affichent qu'avec **Afficher les fichiers cachés**. Voir [Paramètres de transfert de fichiers](#settings-file-transfer) et [Fichiers](#files).

@index: échec du transfert; envoi; téléchargement; permission refusée; relancer un transfert; fichier introuvable

## Un port de redirection est déjà utilisé {#trouble-port}

Une redirection écoute sur un port de cet ordinateur (ou du serveur, pour une redirection distante). Un seul programme à la fois peut écouter sur un port : démarrer une redirection peut donc échouer avec :

- **Connexion impossible. can't listen on (adresse): port (numéro) is already in use by another program** : un autre programme, ou une autre redirection, utilise déjà ce port. Choisissez un autre port, ou arrêtez l'autre programme.
- "the system or another program keeps port (numéro) for itself" : sous Windows, certaines plages de ports sont réservées par le système. Choisissez un autre port.
- "only the system may listen on ports below 1024" : sous Linux et macOS, les ports inférieurs à 1024 demandent une autorisation. Sous Linux, le message donne la commande exacte pour l'accorder ; sinon, choisissez un port supérieur à 1023.
- "(adresse) isn't an address of this computer" : l'adresse d'écoute n'appartient pas à cet ordinateur.
- **Non autorisé. the server won't listen on port (numéro)** : pour une redirection distante, le serveur a refusé, peut-être parce que le port y est déjà utilisé ou que ses réglages l'interdisent.
- **Non autorisé. forwards listen only on localhost until Allow forwards reachable from the network is turned on in Settings** : par défaut, une redirection n'écoute que sur cet ordinateur (ou sur le serveur, pour une redirection distante). Laissez l'adresse vide, ou activez **Autoriser les redirections accessibles depuis le réseau** dans [Paramètres de redirection de ports](#settings-port-forwarding).
- **Non autorisé. your organisation only allows forwards on this computer's own address** : voir **Autoriser les redirections accessibles depuis le réseau** dans [Paramètres de redirection de ports](#settings-port-forwarding).

Les mêmes messages "can't listen" peuvent apparaître au démarrage d'un serveur local. Voir [Redirection de ports](#forwards).

@index: port déjà utilisé; adresse déjà utilisée; échec de la redirection; écoute; ports réservés; ports inférieurs à 1024

## Shellglow s'est fermé de manière inattendue {#trouble-crash}

Si Shellglow se ferme un jour tout seul à cause d'une erreur, il écrit d'abord un rapport de plantage sur cet ordinateur. Rien n'est envoyé nulle part.

Au démarrage suivant, un message indique **Shellglow s'est fermé de manière inattendue la dernière fois. Un rapport a été enregistré.** avec un bouton **Ouvrir le dossier** qui ouvre le dossier des rapports.

Chaque rapport est un fichier texte nommé d'après l'heure à laquelle l'erreur s'est produite. Il contient :

- la version de Shellglow, le système et le type de compilation ;
- ce qui n'a pas fonctionné et à quel endroit du programme ;
- les dernières lignes notées par Shellglow avant l'erreur.

Les mots de passe et autres secrets sont retirés avant toute écriture. Les dix rapports les plus récents sont conservés ; les plus anciens sont supprimés.

Si le problème revient, le rapport aide la personne qui le corrige : donnez-le à votre assistance, ou joignez-le à un signalement sur la page GitHub du projet après l'avoir relu. Quand une erreur n'arrête qu'une tâche et pas la fenêtre, un rapport est quand même écrit, mais aucun message n'apparaît.

Les rapports se trouvent dans le dossier **crashes** du dossier de données de Shellglow (voir [Où Shellglow conserve vos données](#trouble-data)).

@index: plantage; rapport de plantage; fermeture inattendue; ouvrir le dossier; rapport de bogue; crash

## Linux : le coffre a besoin d'un trousseau {#trouble-keyring}

Sous Linux, le coffre est lié à votre compte, de sorte que son fichier ne sert à rien sur un autre compte ou un autre ordinateur. Pour cela, Shellglow utilise les identifiants propres à systemd (systemd 256 ou plus récent) quand ils sont présents, et sinon le trousseau de votre bureau via le Secret Service : **GNOME Keyring**, **KWallet** ou **KeePassXC** (avec son Secret Service activé).

Messages que vous pouvez voir :

- **Cet ordinateur ne peut pas lier le coffre à votre compte. Installez GNOME Keyring, KWallet ou KeePassXC (avec son Secret Service activé), puis réessayez.** Affiché quand vous configurez un coffre et qu'aucun des deux n'est disponible. Les installations minimales et certains gestionnaires de fenêtres en mosaïque n'ont pas de trousseau : installez l'un de ceux-ci, vérifiez qu'il fonctionne, puis configurez à nouveau le coffre.
- **Le trousseau de votre compte est verrouillé ou ne fonctionne pas.** Déverrouillez le trousseau (souvent en ouvrant une session sur le bureau), puis réessayez.
- Au démarrage, sur l'écran de verrouillage : **Le coffre ne peut pas encore être vérifié : le trousseau de votre compte est peut-être encore verrouillé.** Déverrouillez le trousseau, puis saisissez le mot de passe principal pour réessayer. Si le coffre n'a pas encore été ouvert pendant cette exécution, **Continuer sans mots de passe enregistrés** vous permet d'utiliser Shellglow sans lui pour le moment.

Sans coffre, Shellglow fonctionne toujours, mais les mots de passe que vous saisissez ne sont pas enregistrés. Si votre organisation a désactivé le lien entre le coffre et votre compte, il affiche **Ce coffre n'est pas lié à votre compte** à la place. Voir [Le coffre](#vault).

@index: Linux; trousseau; Secret Service; GNOME Keyring; KWallet; KeePassXC; systemd-creds; le coffre ne peut pas être vérifié

## Un seul Shellglow à la fois {#trouble-one}

Chaque compte exécute un seul Shellglow. Si vous le démarrez à nouveau, la fenêtre ouverte passe au premier plan, même depuis la zone de notification. Ce que vous avez demandé, comme un hôte, un script ou un dossier, s'ouvre dans cette fenêtre ; tant qu'elle est verrouillée, la demande attend que vous la déverrouilliez. Sous macOS, rouvrir Shellglow ne fait pas encore revenir une fenêtre laissée dans la barre des menus : choisissez **Afficher Shellglow** dans le menu de l'icône de Shellglow, dans la barre des menus.

Parfois ce n'est pas possible, et Shellglow dit pourquoi :

- **Shellglow est déjà ouvert avec un autre dossier de données.** Vous l'avez démarré avec un autre **--profile**. Fermez d'abord celui qui est ouvert.
- **Shellglow est déjà ouvert dans une autre session de ce compte.** Il est ouvert sur un autre bureau, par exemple via le Bureau à distance. Fermez-le là-bas.
- **Shellglow est déjà ouvert en tant qu'administrateur.** Les programmes sans ces droits ne peuvent rien lui envoyer. Utilisez sa fenêtre, ou fermez-le et démarrez-le normalement.
- **Shellglow est déjà ouvert mais ne répond pas.** Il est peut-être encore en train de se fermer. Attendez un instant ; si cela persiste, arrêtez Shellglow dans le gestionnaire des tâches du système.

Si un message indique que **Shellglow a été mis à jour, mais cette fenêtre est encore la version précédente**, fermez Shellglow et rouvrez-le.

@index: une seule fenêtre; deuxième fenêtre; déjà ouvert; déjà en cours d'exécution; démarrer deux fois; instance unique

## Lancer Shellglow en ligne de commande {#trouble-command-line}

Shellglow accepte des options quand vous le lancez depuis un terminal, un raccourci ou un script. S'il est déjà ouvert, c'est la fenêtre ouverte qui fait ce qui est demandé. **shellglow --help** affiche cette liste dans le terminal.

Se connecter ou ouvrir un fichier :

- **shellglow ssh user@host -p 2222** : se connecte. Aussi **sftp**, **ftp**, **telnet**, **rlogin**, **mosh**, **vnc**, **rdp** et **serial**.
- **shellglow ssh://user@host:2222** : la même chose, sous forme de lien.
- **shellglow** et un script enregistré : exécute le script.
- **shellglow** et un fichier **.shellglow** : importe l'hôte partagé.

Ce qu'il faut faire, une seule chose à la fois :

- **--open** et le nom d'un hôte : ouvre un hôte enregistré.
- **--connect** et une adresse : se connecte sans enregistrer d'hôte.
- **--exec** et une commande : l'exécute dans un onglet local.
- **--new-tab** et une commande : ouvre un onglet qui l'exécute.
- **--open-folder** et un dossier : y ouvre un onglet local.
- **--run-macro** et un nom : lit une macro.
- **--edit** et un fichier : le modifie.
- **--view** et une image : l'affiche.
- **--compare-files** et deux fichiers : les compare.
- **--compare-folders** et deux dossiers : les compare.
- **--import** et un fichier : importe des hôtes.
- **--export** et un fichier : exporte les hôtes.
- **--help** et **--version** : affichent cette liste ou la version.

Options utilisables avec toutes les autres :

- **--profile** et un dossier : conserve tout dans ce dossier. Voir [Où Shellglow conserve vos données](#trouble-data).
- **--hidden** : démarre sans afficher la fenêtre.
- **--dpi** et un nombre de 96 à 240 : la densité d'écran à utiliser.
- **--screenshot** et un fichier .png : enregistre une image de la fenêtre, avec des hôtes inventés, puis quitte.
- **--startup-probe** : affiche la durée du démarrage, puis quitte.

Mettez entre guillemets droits les noms, commandes et dossiers qui contiennent des espaces : **shellglow --open "Web server"**.

@index: ligne de commande; options; paramètres; raccourci; --open; --connect; --exec; --hidden; --import; --export; --run-macro; --profile

## Où Shellglow conserve vos données {#trouble-data}

Shellglow conserve tout sur cet ordinateur, dans son dossier de données (aussi appelé profil) :

- Windows : **%APPDATA%\Shellglow**
- Linux : **~/.config/Shellglow** (ou le dossier Shellglow dans **$XDG_CONFIG_HOME** quand cette variable est définie)
- macOS : **~/Library/Application Support/Shellglow**

Une copie portable utilise un dossier nommé **Shellglow-Data** à côté du programme, quand ce dossier existe. La variable d'environnement **SHELLGLOW_PROFILE**, ou l'option de ligne de commande **--profile**, indique à Shellglow un autre dossier.

À l'intérieur :

- **shellglow.db** (un profil antérieur au changement de nom du programme conserve **shellyard.db**) : vos hôtes, groupes, extraits, paramètres, historique et clés des serveurs connus.
- **logs** : les journaux de session, et les journaux de terminal sauf si vous avez choisi un autre **Dossier des journaux de terminal**.
- **crashes** : les rapports de plantage.
- **audit.jsonl** : le registre de ce qu'ont fait les programmes d'IA (voir [Le registre de l'IA](#ai-record)). Il n'est jamais raccourci ni supprimé de lui-même ; pour en commencer un nouveau, fermez Shellglow et supprimez le fichier.
- **transfers** : la file des transferts, et les transferts terminés aussi longtemps que les paramètres le prévoient. **transfer-audit.jsonl**, à côté, n'existe que si vous ou votre organisation avez activé le registre des transferts.
- **editing** : les copies des fichiers de serveurs pendant que vous les modifiez.
- **assets** : les images et la liste d'hôtes de votre organisation, si elle en a.

Les mots de passe et les clés n'y sont jamais stockés en clair. Ils se trouvent dans le fichier chiffré du coffre, **vault.sgv**, qui est toujours dans le dossier de votre propre compte : **%APPDATA%\Shellglow** sous Windows, **~/.local/share/shellglow** sous Linux (ou le dossier shellglow dans **$XDG_DATA_HOME** ; un dossier situé hors de votre dossier personnel est ignoré). Une copie portable n'emporte pas le coffre.

Sous macOS, le fichier du coffre est lui aussi dans **~/Library/Application Support/Shellglow**.

Les stratégies définies par votre organisation sont conservées ailleurs (voir [Stratégies](#policies)).

@index: dossier de données; profil; APPDATA; portable; sauvegarde; SHELLGLOW_PROFILE; fichier du coffre; où sont mes paramètres
