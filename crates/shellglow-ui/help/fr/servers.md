# Serveurs locaux {#servers}

Shellglow peut faire de cet ordinateur un petit serveur pendant un moment : pour transmettre un fichier à un commutateur réseau, partager un dossier avec un collègue, répondre aux questions d'heure ou de nom d'un équipement, ou mesurer le réseau. Ouvrez la page **Serveurs locaux** depuis la barre de gauche.

Les serveurs sont listés à gauche. Cliquez sur l'un d'eux pour voir ce qu'il fait et le configurer à droite. Un point à côté du nom d'un serveur indique son état : vert pendant qu'il fonctionne, gris quand il est activé mais arrêté.

Chaque serveur est désactivé tant que vous ne l'activez pas, et même alors il ne fonctionne qu'une fois que vous appuyez sur **Démarrer**. Au départ, seuls les programmes de cet ordinateur peuvent atteindre vos serveurs ; les autres ordinateurs ont besoin de [Autoriser les autres ordinateurs à se connecter](#servers-share). Tous les serveurs s'arrêtent quand Shellglow se ferme.

Ce qui est disponible :

- [HTTP](#servers-http), [FTP](#servers-ftp), [TFTP](#servers-tftp) et [SSH](#servers-ssh) partagent un dossier ;
- [Telnet](#servers-telnet) ouvre un terminal sur cet ordinateur ;
- [Planificateur](#servers-scheduler) exécute des commandes à des heures fixées ;
- [DNS](#servers-dns), [DHCP](#servers-dhcp) et [NTP](#servers-ntp) répondent aux équipements de votre réseau ;
- [Test de débit](#servers-speed) mesure le réseau jusqu'à un autre Shellglow ;
- [Syslog](#servers-syslog) recueille les messages de journal des équipements.

@index: serveurs locaux; serveurs intégrés; partager des fichiers; page des serveurs; héberger un serveur

## Démarrer et arrêter un serveur {#servers-start}

1. Cliquez sur le serveur dans la liste de gauche.
2. Activez **Activer ce serveur**. Si votre organisation en décide, l'interrupteur est grisé et indique **Géré par votre organisation**.
3. Renseignez ce dont il a besoin : la plupart des serveurs demandent un **Dossier** (appuyez sur **Choisir** pour en sélectionner un), et certains un mot de passe ou une liste.
4. Si vous le souhaitez, saisissez un **Port** ; le nombre en gris dans le champ est celui utilisé quand il reste vide.
5. Appuyez sur **Démarrer**.

Pendant qu'il fonctionne, vous voyez **En cours sur** avec son adresse et son port, et une liste **Clients** (**Équipements** pour DHCP) de ceux qui l'ont utilisé : **connecté**, **parti**, **répondu**, **sans réponse** ou **reçu**, avec l'heure. La zone du bas montre ce qui se passe, le plus récent en premier.

Appuyez sur **Arrêter** pour l'arrêter. Désactiver **Activer ce serveur** l'arrête aussi.

Pour les serveurs avec mot de passe, le nom d'utilisateur est toujours shellglow. Le champ du mot de passe se vide une fois le serveur démarré : saisissez-le à nouveau la fois suivante. Après dix mots de passe erronés, une adresse doit attendre cinq minutes avant de réessayer.

Sous Linux et macOS, les ports inférieurs à 1024 sont réservés à l'administrateur : les serveurs qui en utilisent habituellement un démarrent donc sur ce numéro plus 8000 (FTP sur 8021, par exemple), sauf DHCP.

@index: démarrer un serveur; arrêter un serveur; Activer ce serveur; port; clients; En cours sur

## Autoriser les autres ordinateurs à se connecter {#servers-share}

En haut de la page **Serveurs locaux** se trouve l'interrupteur **Autoriser les autres ordinateurs à se connecter**. Quand il est désactivé, seuls les programmes de cet ordinateur peuvent atteindre vos serveurs, ce qui est le choix sûr pour faire des essais.

Activez-le quand un autre ordinateur ou un équipement de votre réseau doit atteindre un serveur. Ensuite :

- démarrez (ou arrêtez et redémarrez) les serveurs dont les autres ont besoin. Un serveur démarré avant que vous activiez cet interrupteur continue d'écouter sur cet ordinateur seulement, et indique **Seul cet ordinateur peut l'atteindre : il a démarré avant que les autres ordinateurs puissent se connecter. Arrêtez-le et redémarrez-le.** ;
- chaque serveur en fonctionnement indique si les autres ordinateurs peuvent l'atteindre, par exemple **Les autres ordinateurs peuvent l'atteindre (TCP 8080). Son port n'est ouvert dans le pare-feu que pendant son fonctionnement.** ;
- sur la plupart des ordinateurs, le pare-feu doit laisser entrer chaque serveur. Voir [Le pare-feu](#servers-firewall).

Le désactiver à nouveau arrête tous les serveurs qui écoutaient pour les autres ordinateurs, et ferme leurs ports dans le pare-feu.

Certains serveurs envoient tout sans chiffrement, mots de passe compris (HTTP, FTP et Telnet), et HTTP, FTP et TFTP peuvent être utilisés sans mot de passe. Ne les partagez que sur des réseaux de confiance, et seulement le temps nécessaire.

@index: autoriser les autres ordinateurs à se connecter; partager sur le réseau; accès réseau local; LAN; accessible; sans chiffrement

## Le pare-feu {#servers-firewall}

Un pare-feu tient les autres ordinateurs à l'écart, sauf si une règle les laisse entrer. Shellglow ne laisse entrer que ce dont un serveur en fonctionnement a besoin, et seulement pendant qu'il fonctionne.

#### Sous Windows

Quand vous appuyez sur **Démarrer** pour un serveur que d'autres ordinateurs peuvent atteindre, Shellglow indique **Ouverture de … dans le pare-feu : votre ordinateur demande l'accord d'un administrateur.** et Windows affiche sa question habituelle demandant l'autorisation. Répondez oui : une règle est créée pour le port de ce serveur uniquement, pour Shellglow uniquement, sur les réseaux privés et professionnels (domaine). Les réseaux publics restent fermés. Les règles se trouvent dans le Pare-feu Windows Defender, sous le groupe Shellglow servers.

La règle est supprimée, avec une autre question, quand le serveur s'arrête, quand vous désactivez **Autoriser les autres ordinateurs à se connecter** (une seule question pour tous), et quand Shellglow se ferme.

- Si vous répondez Non au démarrage, le serveur ne démarre pas.
- Si vous répondez Non à l'arrêt, le port reste ouvert, un message l'indique, et Shellglow réessaie à son prochain démarrage.
- Si Shellglow s'est arrêté de manière inattendue, il ferme ce qu'il a laissé ouvert à son prochain démarrage. Avec ufw, une règle que Shellglow attendait encore n'est supprimée que si ufw la liste avec la note de Shellglow (shellglow-server) : une règle que vous aviez déjà n'est donc jamais retirée ; tant que ufw est désactivé, il ne peut pas la lister, et Shellglow la garde en mémoire pour un démarrage ultérieur. Avec nftables, après un redémarrage de l'ordinateur, Shellglow ne demande l'accord de l'administrateur que si les règles enregistrées (/etc/nftables.conf, ou /etc/sysconfig/nftables.conf sur Fedora et RHEL) nomment encore sa chaîne, ou ne peuvent pas être lues.

FTP a aussi besoin des ports 50100 à 50199 pour envoyer les fichiers ; ils sont ouverts avec lui.

#### Messages que vous pouvez voir

- **Ce réseau est défini comme Public, ce qui fait bloquer les autres ordinateurs par Windows.** Si vous faites confiance au réseau, rendez-le Privé dans Paramètres Windows, Réseau.
- **Une ancienne règle permet aux autres ordinateurs d'atteindre tous les ports sur lesquels Shellglow écoute, même quand aucun serveur ne fonctionne.** Appuyez sur **La supprimer** pour effacer cette règle (Windows demande d'abord).

#### Sous Linux

Shellglow fonctionne avec firewalld, ufw ou nftables, et demande chaque fois le mot de passe de l'administrateur. Avec ufw, il lit la liste des règles d'ufw et fait ses modifications dans cette même demande unique : si vous avez déjà votre propre règle pour ce port, Shellglow la laisse exactement telle quelle et n'ajoute rien (si votre règle refuse ou rejette, le serveur indique **Bloqué par une règle de pare-feu que vous avez déjà**), et si ufw est désactivé, rien n'est ajouté. Si aucun pare-feu n'est actif, rien n'est demandé. Si le pare-feu est d'un type que Shellglow ne peut pas modifier sans risque, la page indique les ports que vous devez ouvrir vous-même.

@index: pare-feu; Pare-feu Windows Defender; administrateur; règle de pare-feu; réseau public; ufw; firewalld; nftables

## HTTP {#servers-http}

**HTTP** partage un dossier sous forme de page web. Quiconque l'atteint peut ouvrir l'adresse dans un navigateur, voir la liste des fichiers et les télécharger.

- **Dossier** : le dossier à partager.
- **Mot de passe (nom d'utilisateur : shellglow)** : facultatif. Sans mot de passe, toute personne qui peut atteindre le serveur peut lire les fichiers.
- **Port** : 8080 s'il reste vide.
- **Laisser les autres modifier les fichiers** : permet aux autres d'envoyer des fichiers dans le dossier (avec un programme capable de les envoyer, comme curl). Désactivé au départ.

Sur cet ordinateur, ouvrez http://127.0.0.1:8080 dans votre navigateur pour le voir. Depuis un autre ordinateur, utilisez l'adresse affichée après **En cours sur** (avec l'adresse réseau de cet ordinateur à la place de 0.0.0.0).

@index: serveur HTTP; serveur web; partager un dossier; navigateur; télécharger des fichiers

## FTP {#servers-ftp}

**FTP** partage un dossier avec les programmes FTP, comme FileZilla ou les gestionnaires de fichiers intégrés à de nombreux systèmes. FTP n'est pas chiffré : toute personne sur le réseau pourrait lire ce qui passe, mots de passe compris.

- **Dossier** : le dossier à partager.
- **Mot de passe (nom d'utilisateur : shellglow)** : facultatif. Sans mot de passe, toute personne qui peut l'atteindre peut s'identifier.
- **Port** : 21 s'il reste vide.
- **Laisser les autres modifier les fichiers** : permet aux autres d'envoyer, renommer et supprimer dans le dossier. Désactivé au départ.

Quand d'autres ordinateurs peuvent se connecter, les fichiers passent par les ports 50100 à 50199, que le pare-feu laisse entrer avec le serveur. Voir [Le pare-feu](#servers-firewall).

@index: serveur FTP; partager un dossier; FileZilla; ports passifs; sans chiffrement

## TFTP {#servers-tftp}

**TFTP** envoie des fichiers aux équipements réseau, comme les commutateurs, routeurs et téléphones qui chargent ainsi leur logiciel ou leurs réglages. Il n'a pas de mot de passe : quiconque l'atteint peut lire les fichiers du dossier.

- **Dossier** : le dossier qui contient les fichiers.
- **Port** : 69 s'il reste vide.
- **Laisser les autres modifier les fichiers** : permet aussi aux équipements d'envoyer des fichiers dans le dossier (par exemple, une sauvegarde des réglages d'un commutateur). Désactivé au départ.

Pour servir un équipement de votre réseau, activez d'abord [Autoriser les autres ordinateurs à se connecter](#servers-share), et arrêtez le serveur une fois que l'équipement a ce dont il a besoin.

@index: serveur TFTP; micrologiciel; firmware; configuration de commutateur; équipements réseau; PXE

## SSH {#servers-ssh}

**SSH** partage un dossier par SFTP, la façon sûre de transférer des fichiers. Tout programme SFTP peut l'utiliser, y compris un autre Shellglow.

- **Dossier** : le dossier à partager. Les autres ne voient que ce dossier.
- **Mot de passe (nom d'utilisateur : shellglow)** : obligatoire ; le serveur ne démarre pas sans lui.
- **Port** : 22 s'il reste vide.
- **Laisser les autres modifier les fichiers** : permet aux autres d'envoyer, renommer et supprimer. Désactivé au départ.

Tant que le serveur fonctionne, sa carte affiche l'**empreinte de la clé d'hôte**, avec un bouton pour la copier. Donnez-la à ceux qui se connectent : leur programme affiche la même empreinte la première fois, ce qui leur montre qu'ils ont bien atteint cet ordinateur.

Tout est chiffré : c'est donc le meilleur choix pour partager des fichiers avec quelqu'un sur un réseau auquel vous ne faites pas entièrement confiance.

@index: serveur SSH; serveur SFTP; partage de fichiers sécurisé; chiffré

## Telnet {#servers-telnet}

**Telnet** ouvre un terminal sur cet ordinateur pour quiconque s'identifie, en commençant dans le dossier choisi. Il n'est pas chiffré : toute personne sur le réseau pourrait lire ce qui est tapé et affiché, mots de passe compris.

- **Dossier** : là où le terminal commence.
- **Mot de passe (nom d'utilisateur : shellglow)** : obligatoire ; le serveur ne démarre pas sans lui.
- **Port** : 23 s'il reste vide.

Quiconque s'identifie peut exécuter des commandes en votre nom. Ne l'utilisez que peu de temps, sur un réseau de confiance, pour du vieux matériel qui ne connaît rien de mieux.

@index: serveur Telnet; terminal distant; ligne de commande; sans chiffrement

## Planificateur {#servers-scheduler}

**Planificateur** exécute des commandes à des heures fixées, comme des sauvegardes, tant qu'il est démarré.

- **Dossier** : le dossier dans lequel les commandes s'exécutent.
- La liste en dessous : **Une tâche par ligne : minute, heure, jour, mois, jour de la semaine, puis la commande**.

Par exemple, 30 2 1-31 1-12 0-6 suivi d'une commande l'exécute chaque jour à 02:30. Vous pouvez aussi commencer une ligne par un mot au lieu des cinq nombres : @hourly, @daily, @weekly, @monthly ou @yearly, ou @reboot pour l'exécuter une fois au démarrage du planificateur. Les jours de la semaine se comptent à partir de 0 (dimanche).

Ce que fait chaque commande s'affiche dans la zone du bas. Les tâches sont uniquement saisies ici, jamais lues depuis un fichier. Le planificateur n'écoute pas sur le réseau : le pare-feu n'est donc pas concerné.

@index: planificateur; cron; tâches planifiées; sauvegardes; exécuter à heure fixe

## DNS {#servers-dns}

**DNS** répond aux questions sur les noms que vous listez, et aucun autre. Il est utile pour donner des noms simples aux équipements d'un petit réseau.

- Dans la liste, écrivez **Un nom par ligne : une adresse, puis ses noms**, par exemple : 192.168.1.10 nas files.
- **Port** : 53 s'il reste vide.

Le texte après # sur une ligne est ignoré : vous pouvez donc ajouter des notes. Pour qu'un équipement l'utilise, indiquez l'adresse de cet ordinateur comme son serveur DNS.

@index: serveur DNS; serveur de noms; noms locaux; fichier hosts

## DHCP {#servers-dhcp}

**DHCP** attribue des adresses aux équipements de votre réseau quand ils le rejoignent. Ne l'utilisez que là où aucun routeur ni autre serveur ne le fait déjà : deux serveurs donneraient aux équipements des adresses en conflit.

Il ne fonctionne qu'avec [Autoriser les autres ordinateurs à se connecter](#servers-share) activé. Shellglow remplit des valeurs raisonnables à partir de l'adresse de cet ordinateur :

- **Première adresse** et **Dernière adresse** : la plage attribuée.
- **Masque de réseau** : généralement 255.255.255.0.
- **Bail (minutes)** : combien de temps un équipement garde son adresse ; 720 au départ.
- **Adresse de cet ordinateur** : l'adresse depuis laquelle le serveur répond.
- **Routeur** et **Serveurs DNS** : facultatifs ; donnés aux équipements pour qu'ils puissent atteindre d'autres réseaux et résoudre des noms. Séparez plusieurs serveurs DNS par des virgules.

Pendant qu'il fonctionne, **Équipements** liste chaque équipement par son adresse matérielle (MAC), avec son adresse et la durée pendant laquelle il la garde, ou **proposé** tant qu'il n'a pas encore décidé. Pour donner toujours la même adresse à un équipement, voir [Réservations DHCP](#servers-dhcp-reservations).

@index: serveur DHCP; adresses IP; bail; routeur; plage d'adresses

### Réservations DHCP {#servers-dhcp-reservations}

Une réservation fait qu'un équipement reçoit toujours la même adresse, ce qui est utile pour les imprimantes, les caméras et autres.

- Dans la liste **Équipements**, appuyez sur **Réserver** à côté d'un équipement pour garder l'adresse qu'il a maintenant.
- Ou appuyez sur **Réservations DHCP** pour ouvrir la liste : saisissez une **Adresse matérielle (MAC)** et une **Adresse**, puis appuyez sur **Ajouter**.

Un message confirme, par exemple aa:bb:cc:dd:ee:ff **reçoit toujours** 192.168.1.50. Un serveur en fonctionnement en tient compte immédiatement. Appuyez sur **Supprimer** à côté d'une réservation pour l'effacer, et sur **Terminé** pour fermer la liste.

@index: réservations DHCP; réserver une adresse; IP statique; adresse fixe; adresse MAC

## Test de débit {#servers-speed}

**Test de débit** mesure la vitesse du réseau entre deux ordinateurs qui ont tous deux Shellglow.

1. Sur le premier ordinateur, démarrez **Test de débit** (avec [Autoriser les autres ordinateurs à se connecter](#servers-share) activé). Son port est 5201 s'il reste vide.
2. Sur le second ordinateur, ouvrez **Test de débit** dans la page **Serveurs locaux**, saisissez l'adresse du premier dans **Mesurer vers un autre Shellglow**, et appuyez sur **Mesurer**.

Après quelques secondes le résultat apparaît, par exemple 940.0 Mbit/s to 192.168.1.20, dans un message et dans la zone du bas. Arrêtez le serveur sur le premier ordinateur quand vous avez terminé.

@index: test de débit; vitesse du réseau; bande passante; iperf; Mbit/s

## NTP {#servers-ntp}

**NTP** donne aux équipements du réseau l'heure de cet ordinateur, pour que leurs horloges concordent. C'est pratique pour les équipements d'un réseau sans accès à Internet.

Il y a peu à régler : le **Port** est 123 s'il reste vide. Indiquez l'adresse de cet ordinateur dans le réglage du serveur de temps des équipements.

La **Strate** indique à quelle distance cette horloge se trouve d'une horloge de référence : 1 est juste à côté d'une telle horloge (un GPS ou une horloge atomique), et chaque étape plus loin ajoute un, jusqu'à 15. Un équipement qui peut atteindre plusieurs serveurs de temps préfère celui dont la strate est la plus basse. Laissée vide, elle vaut 10 : cet ordinateur se présente comme une source de temps modeste, et les équipements qui peuvent aussi atteindre un vrai serveur de temps préfèrent celui-ci. Ne choisissez un nombre plus bas que si l'horloge de cet ordinateur est elle-même tenue à l'heure par un bon serveur de temps et que vous voulez que les équipements la préfèrent ; un nombre en dehors de 1 à 15 n'est pas accepté.

@index: serveur NTP; serveur de temps; horloge; synchronisation de l'heure; strate

## Syslog {#servers-syslog}

**Syslog** recueille les messages de journal que les équipements envoient, comme les routeurs, les commutateurs et les boîtiers de stockage.

- **Dossier** : là où les messages sont conservés, dans le fichier syslog.log.
- **Port** : 514 s'il reste vide.

Les messages s'affichent dans la zone du bas à mesure qu'ils arrivent, et sont ajoutés à syslog.log, qui est limité à 64 Mo au plus. Réglez chaque équipement pour qu'il envoie ses journaux à l'adresse de cet ordinateur.

@index: serveur syslog; journaux des équipements; collecteur de journaux; syslog.log
