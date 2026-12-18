# Outils {#tools}

La page **Outils** regroupe de petits contrôles réseau et des aides pour les fichiers. Ouvrez-la depuis la barre de gauche. Les outils sont listés à gauche ; cliquez sur l'un d'eux pour l'utiliser.

La plupart des outils fonctionnent de la même façon :

1. Remplissez le ou les champs du haut. Le texte gris de chaque champ indique ce qu'il attend.
2. Appuyez sur **Démarrer** (ou sur Entrée dans un champ).
3. Lisez la réponse dans la grande zone en dessous, là où il est écrit **Les résultats s'affichent ici.**

Pendant qu'un outil travaille, le bouton indique **Arrêter** : appuyez dessus pour abandonner. Démarrer un autre outil arrête aussi le précédent. Vous pouvez sélectionner et copier les résultats comme n'importe quel texte.

Quelques outils fonctionnent différemment : [Calculatrice de sous-réseaux](#tools-subnet) a son propre bouton **Calculer**, et [Comparer des fichiers](#tools-compare-files) et [Comparer des dossiers](#tools-compare-folders) ont un bouton **Comparer** et peuvent atteindre des fichiers sur vos serveurs.

Votre organisation peut désactiver le scanner de ports, le scanner réseau et Wake-on-LAN. Dans ce cas, l'outil est refusé avec un message. Voir [Les règles de votre organisation](#policies).

Ne scannez que des ordinateurs et des réseaux qui vous appartiennent ou que vous avez l'autorisation de vérifier.

@index: outils; outils réseau; outils de fichiers; page Outils; Arrêter; Démarrer

## Scan de ports {#tools-ports}

**Scan de ports** trouve quels ports d'un ordinateur acceptent des connexions, c'est-à-dire quels services il propose.

- Dans le premier champ, saisissez l'**Hôte** : un nom ou une adresse.
- Dans le second, saisissez les ports à essayer. Laissez-le vide pour les essayer tous (1-65535), ou donnez une liste comme 22,80,443 ou une plage comme 8000-8100. Vous pouvez combiner les deux : 22,80,8000-8100.

La réponse commence par l'adresse et la durée, puis le nombre de ports ouverts (open), fermés (closed) ou silencieux (silent : rien n'a répondu, généralement parce qu'un pare-feu ignore la tentative). Ensuite, chaque port ouvert est listé avec le nom habituel de son service, quand il est connu, et la rapidité de sa réponse.

Un scan complet de tous les ports peut prendre un moment ; appuyez sur **Arrêter** si vous en avez assez vu.

@index: scan de ports; ports ouverts; scanner de ports; services; scanner un hôte

## Scan du réseau {#tools-network}

**Scan du réseau** cherche les ordinateurs et équipements allumés sur un réseau.

Saisissez les adresses à parcourir, par exemple :

- un réseau entier : 192.168.1.0/24 ;
- une plage : 10.0.0.1-10.0.0.50, ou la forme courte 10.0.0.1-50 ;
- une seule adresse, ou plusieurs de ces formes séparées par des virgules.

Jusqu'à 65 536 adresses peuvent être couvertes à la fois. Pour trouver qui est là, Shellglow envoie un ping à chaque adresse avec le ping de votre système et, en même temps, essaie quelques ports courants (comme 22, 80, 443, 445 et 3389). Un ordinateur qui répond de l'une ou l'autre façon est actif (up), même s'il refuse la connexion : un refus prouve aussi qu'il est là.

À côté des adresses, choisissez le **Type de scan** :

- **Scan ping** : trouve seulement quels ordinateurs sont actifs. Aucun port n'est essayé.
- **Scan rapide** : essaie aussi, rapidement, les 100 ports TCP les plus courants sur chaque ordinateur trouvé.
- **Scan normal** (celui choisi au départ) : essaie 1 000 ports TCP courants sur chaque ordinateur trouvé, à un rythme normal.
- **Scan intensif** : essaie rapidement tous les ports TCP (1-65535), interroge 13 services UDP courants (comme DNS, NTP, SNMP, NetBIOS, SSDP et mDNS), lit ce que chaque port ouvert dit de lui-même, et devine le système de chaque ordinateur. Un petit avertissement sous les adresses vous rappelle que cela peut prendre longtemps.

La réponse indique combien d'adresses ont répondu, puis liste chacune avec son adresse matérielle (MAC) et le fabricant de sa carte réseau quand ils sont connus. Sauf pour un scan ping, les ports ouverts de chaque ordinateur suivent, avec le nom habituel du service, et le nombre de ports fermés (closed) ou silencieux (silent). Pendant un scan, la zone des résultats indique où il en est ; appuyez sur **Arrêter** à tout moment.

À propos d'UDP : Shellglow envoie à chaque service UDP une question à laquelle il répond normalement. Un port n'est dit ouvert (open) que si une réponse revient. Quand l'ordinateur indique que rien n'écoute à cet endroit, le port est fermé et n'est pas listé. Quand rien ne revient du tout, le port est listé comme **open|filtered (no answer)** : il est peut-être ouvert, ou un pare-feu a peut-être ignoré la question. Les autres ports UDP ne sont pas essayés, car sans réponse on ne peut pas les distinguer.

La supposition sur le système vient de la réponse au ping (Linux et macOS répondent généralement avec une durée de vie de 64, Windows avec 128, beaucoup de routeurs et d'imprimantes avec 255) ou, à défaut, de ports que seul Windows ouvre. C'est un indice, pas une preuve.

@index: scan du réseau; trouver des équipements; plage IP; scan de sous-réseau; adresse MAC; qui est sur le réseau; scan ping; scan rapide; scan normal; scan intensif; scan UDP; type de scan

## Test d'accessibilité {#tools-reach}

**Test d'accessibilité** vérifie si un ordinateur peut être atteint sur un port donné, et à quelle vitesse il répond.

- Dans le premier champ, saisissez l'**Hôte**.
- Dans le second, saisissez le port. Laissez-le vide pour utiliser 443 (pages web sécurisées) ; utilisez 22 pour tester SSH.

Shellglow essaie de se connecter quatre fois, à une seconde d'intervalle. Une connexion que l'ordinateur refuse compte quand même comme une réponse : cela signifie que l'ordinateur est là. La réponse indique combien de tentatives ont reçu une réponse, et les temps le plus rapide, moyen et le plus lent en millisecondes.

Ce test utilise des connexions ordinaires plutôt que les messages ping que certains réseaux bloquent : il fonctionne donc même là où le ping ne passe pas.

@index: test d'accessibilité; ping; latence; le serveur est-il en ligne; temps de réponse

## Résolution de noms {#tools-lookup}

**Résolution de noms** interroge le système de noms (DNS) sur un nom ou une adresse.

Saisissez un **Nom ou adresse** et appuyez sur **Démarrer**.

- Pour un nom, comme example.org, vous voyez les adresses vers lesquelles il pointe, suivies des autres enregistrements qu'il possède : alias (CNAME), serveurs de messagerie (MX), serveurs de noms (NS), enregistrements texte (TXT) et les détails de la zone (SOA). Chacun est accompagné de sa durée de vie, en secondes.
- Pour une adresse, vous voyez le nom auquel elle appartient (PTR), s'il y en a un.

Les questions sont envoyées au premier serveur DNS que cet ordinateur est réglé pour utiliser.

@index: résolution de noms; DNS; nslookup; dig; enregistrement MX; résolution inverse; recherche DNS

## Temps de réponse web {#tools-web}

**Temps de réponse web** mesure le temps que met un serveur web à répondre, étape par étape.

Saisissez une adresse comme http://example.org (ou simplement example.org) et appuyez sur **Démarrer**. Shellglow interroge quatre fois, et chaque ligne indique :

- le code d'état de la réponse (200 signifie que tout va bien) ;
- lookup : le temps pour trouver l'adresse du serveur ;
- connect : le temps pour se connecter ;
- first byte : le temps avant que le serveur commence à répondre ;
- total : la durée totale.

Pour les adresses qui commencent par https://, seules la recherche du serveur et la connexion sont chronométrées.

@index: temps de réponse web; HTTP; temps de réponse; vitesse d'un site web; premier octet

## Whois {#tools-whois}

**Whois** vous dit à qui un nom de domaine ou une adresse est enregistré, et depuis quand, tel que les registres le consignent.

Saisissez un **Domaine**, comme example.org, ou une adresse, et appuyez sur **Démarrer**. La réponse montre le texte renvoyé par chaque serveur whois, sous une ligne commençant par # qui nomme le serveur. Certaines recherches passent par plusieurs serveurs : vous pouvez donc voir plusieurs parties.

Ce qu'un registre affiche varie beaucoup : beaucoup masquent les données personnelles du titulaire.

@index: whois; titulaire du domaine; propriétaire du domaine; bureau d'enregistrement; enregistrement de domaine

## Réveiller un ordinateur {#tools-wake}

**Réveiller un ordinateur** envoie un message Wake-on-LAN pour allumer un ordinateur en veille ou éteint, s'il est configuré pour le permettre.

- Dans le premier champ, saisissez l'adresse matérielle (MAC) de l'ordinateur, comme AA:BB:CC:DD:EE:FF.
- Dans le second, vous pouvez saisir l'adresse de diffusion du réseau, comme 192.168.1.255. Laissez-le vide pour utiliser 255.255.255.255.

Appuyez sur **Démarrer**. La réponse confirme où le message est parti. Shellglow ne peut pas savoir si l'ordinateur s'est réellement réveillé : essayez un [Test d'accessibilité](#tools-reach) une minute plus tard.

L'ordinateur doit avoir Wake-on-LAN activé dans ses propres réglages, et doit généralement se trouver sur le même réseau que vous.

@index: wake on LAN; WOL; réveiller un ordinateur; paquet magique; adresse MAC; allumer à distance

## Calculatrice de sous-réseaux {#tools-subnet}

**Calculatrice de sous-réseaux** calcule les détails d'un réseau à partir de son adresse.

- Dans **Adresse IP ou CIDR**, saisissez une adresse avec sa taille, comme 10.0.0.0/22, ou simplement une adresse.
- Si vous avez saisi une taille après la barre oblique, **Masque de sous-réseau** se remplit tout seul et est grisé. Sinon, saisissez le masque, comme 255.255.252.0.

Appuyez sur **Calculer**. La réponse indique le réseau sous forme CIDR, son masque de sous-réseau, l'adresse du réseau, la première et la dernière adresse utilisables par les équipements, l'adresse de diffusion, et le nombre d'adresses utilisables. Les très petits réseaux (une seule adresse ou une paire) n'affichent que ce qui s'applique à eux.

Les adresses IPv6 fonctionnent aussi.

@index: calculatrice de sous-réseaux; CIDR; masque de sous-réseau; netmask; adresse de diffusion; plage IP

## Ports ouverts ici {#tools-listening}

**Ports ouverts ici** liste les connexions réseau de cet ordinateur, y compris les ports sur lesquels il écoute.

Il n'y a rien à remplir : appuyez sur **Démarrer**. Chaque ligne indique le protocole (TCP ou UDP), l'adresse et le port locaux, l'adresse de l'autre extrémité pour une connexion active, l'état de la connexion, et le numéro du programme auquel elle appartient.

Pour savoir à quel programme correspond un numéro, cherchez-le avec [Programmes en cours](#tools-programs).

@index: ports ouverts ici; netstat; ports en écoute; connexions; ports locaux

## Programmes en cours {#tools-programs}

**Programmes en cours** liste les programmes qui s'exécutent sur cet ordinateur.

Saisissez une partie d'un nom dans **Filtrer** pour ne voir que les programmes correspondants, ou laissez le champ vide pour les voir tous, puis appuyez sur **Démarrer**. Chaque ligne indique le numéro du programme (son identifiant de processus), son nom, la mémoire qu'il utilise, et l'utilisateur sous lequel il s'exécute.

Cet outil ne montre que les programmes de cet ordinateur. Pour voir ceux d'un serveur, utilisez son terminal.

@index: programmes en cours; processus; liste des tâches; identifiant de processus; PID; utilisation de la mémoire

## Cet ordinateur {#tools-computer}

**Cet ordinateur** affiche un résumé de l'ordinateur sur lequel Shellglow fonctionne. Appuyez sur **Démarrer** ; il n'y a rien à remplir.

Vous voyez son nom, le système d'exploitation et sa version, le type de machine, le processeur, la mémoire (avec la quantité libre), et depuis combien de temps il fonctionne depuis son dernier démarrage, suivis d'autres détails fournis par le système.

C'est pratique quand quelqu'un qui vous aide demande quel ordinateur vous avez.

@index: cet ordinateur; informations système; matériel; processeur; mémoire; durée de fonctionnement

## Comparer des fichiers {#tools-compare-files}

**shellglow --compare-files "a 1" "b 2"** · **shellglow --compare-folders a b**

Les deux chemins sont locaux. Les chemins relatifs partent du dossier où vous lancez la commande. **--compare-files** affiche les deux fichiers côte à côte dans un onglet (voir [Comparaison de fichiers](#files-compare)) ; **--compare-folders** ouvre [Comparer des dossiers](#tools-compare-folders).

**Comparer des fichiers** montre les différences entre deux fichiers texte, qui peuvent se trouver sur cet ordinateur ou sur vos serveurs.

Pour chaque côté :

1. Choisissez où se trouve le fichier dans la liste au-dessus de son champ : **Cet ordinateur**, ou l'un de vos hôtes SSH, SFTP, FTP, S3, WebDAV, Azure Blob Storage ou Google Cloud Storage enregistrés.
2. Saisissez le chemin du fichier, ou appuyez sur **Parcourir** (le bouton en forme de dossier) pour le choisir.

Appuyez sur **Comparer**. Si les fichiers sont identiques, la réponse est un simple =. Sinon, vous voyez les lignes modifiées sous la forme unifiée habituelle : les lignes commençant par - ne sont que dans le premier fichier, celles commençant par + que dans le second, avec quelques lignes inchangées autour de chaque modification pour le contexte.

Les fichiers jusqu'à 16 Mo peuvent être comparés. Quand les fichiers diffèrent trop, une note indique que certaines modifications sont affichées comme des blocs plus grands qu'ils ne le sont réellement.

**Côte à côte** ouvre les deux mêmes fichiers dans un onglet, l'un à côté de l'autre, avec les lignes qui diffèrent marquées et des touches pour aller d'une modification à l'autre. Voir [Comparaison de fichiers](#files-compare).

@index: comparer des fichiers; diff; différences; comparaison de texte; fichier sur un serveur; côte à côte

## Comparer des dossiers {#tools-compare-folders}

**Comparer des dossiers** montre quels fichiers diffèrent entre deux dossiers, sur cet ordinateur ou sur vos serveurs.

Choisissez un emplacement et un dossier pour chaque côté, comme dans [Comparer des fichiers](#tools-compare-files), et appuyez sur **Comparer**. Chaque fichier qui n'est pas identique des deux côtés est listé avec une marque :

- ≠ le fichier est dans les deux dossiers mais diffère ;
- ← il n'est que dans le premier dossier ;
- → il n'est que dans le second dossier ;
- ? Shellglow n'a pas pu le déterminer.

Les fichiers identiques ne sont pas listés. Si tout correspond, la réponse est un simple =.

Pour voir ce qui a changé à l'intérieur d'un fichier, comparez-le avec [Comparer des fichiers](#tools-compare-files).

@index: comparer des dossiers; différences entre dossiers; vérifier une synchronisation; fichiers manquants

## Fichiers en double {#tools-duplicates}

**Fichiers en double** trouve les fichiers au contenu exactement identique dans un dossier et ses sous-dossiers, même quand leurs noms diffèrent.

Saisissez le **Dossier** (sur cet ordinateur), ou appuyez sur **Parcourir** (le bouton en forme de dossier) pour le choisir, et appuyez sur **Démarrer**. Chaque groupe de fichiers identiques est affiché avec sa taille, suivi des fichiers qu'il contient, un par ligne.

Les fichiers vides et tout ce qui se trouve dans les dossiers .git sont ignorés. Shellglow ne fait que lister les doublons : il ne supprime jamais rien. Décidez vous-même quelles copies garder.

@index: fichiers en double; doublons; trouver les doublons; fichiers identiques; libérer de l'espace disque

## Rechercher dans les fichiers {#tools-find}

**Rechercher dans les fichiers** cherche dans le texte de chaque fichier d'un dossier et de ses sous-dossiers.

- Dans le premier champ, saisissez le **Dossier** sur cet ordinateur, ou appuyez sur **Parcourir** (le bouton en forme de dossier) pour le choisir.
- Dans le second, saisissez le **Texte** à rechercher.

Appuyez sur **Démarrer**. Chaque correspondance est affichée avec le chemin du fichier et le numéro de ligne, suivis de la ligne elle-même. Les majuscules et minuscules ne comptent pas, et le texte est recherché tel qu'il est saisi (ce n'est pas un motif).

@index: rechercher dans les fichiers; rechercher du texte; grep; rechercher dans un dossier

## Convertir du texte {#tools-convert}

**Convertir du texte** montre un texte sous plusieurs formes à la fois. Saisissez le **Texte** et appuyez sur **Démarrer** pour voir :

- **base64** : le texte encodé en Base64. Si ce que vous avez saisi était déjà en Base64, la ligne en dessous le montre décodé ;
- **hex** : chaque octet sous forme de deux chiffres hexadécimaux ;
- **url** : le texte rendu sûr pour une adresse web ;
- **md5**, **sha1** et **sha256** : des sommes de contrôle du texte ;
- **uuid** : un nouvel identifiant unique aléatoire, différent à chaque fois.

@index: convertir du texte; base64; hexadécimal; encodage URL; somme de contrôle; SHA-256; MD5; UUID
