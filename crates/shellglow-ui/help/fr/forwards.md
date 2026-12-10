# Redirection de ports {#forwards}

La redirection de ports fait passer du trafic réseau par une connexion SSH. Elle vous permet d'**atteindre un service situé de l'autre côté comme s'il était ici** : une base de données que seul le serveur voit, une page web sur un réseau interne, ou l'inverse.

Sur la page **Redirection**, chaque redirection est conservée sous forme de règle, prête à démarrer d'un clic. Choisissez **Nouvelle règle** pour en créer une. La règle demande :

- le type de redirection : **Locale**, **Distante** ou **Dynamique** (expliqués dans les pages suivantes) ;
- un **Nom**, pour la reconnaître ;
- **Via** : l'hôte SSH par lequel passe le trafic ;
- les adresses et les ports, qui dépendent du type ;
- **Démarrer avec Shellglow**, pour qu'elle démarre d'elle-même (voir [Démarrage automatique](#forwards-auto)).

Choisissez **Enregistrer**. La règle apparaît dans la liste, décrite par une courte ligne comme **localhost:8080 → web → db.internal:5432**.

Cliquez sur **Démarrer** pour ouvrir le tunnel. Shellglow se connecte à l'hôte s'il n'est pas encore connecté, en demandant un mot de passe s'il en a besoin. Pendant qu'une redirection fonctionne, elle a un point vert et indique **À l'écoute sur le port** suivi du port. Cliquez sur **Arrêter** pour la fermer. Une redirection s'arrête aussi quand sa connexion à l'hôte prend fin.

Chaque règle a aussi les boutons **Dupliquer** et **Supprimer**. Cliquez sur une règle pour la modifier.

Vous pouvez aussi créer des redirections en vous connectant : la connexion rapide comprend **-L**, **-R** et **-D**, comme dans **ssh -L 8080:db.internal:5432 anna@web**.

@index: redirection de ports; transfert de ports; tunnel; tunnel SSH; règle de redirection; Nouvelle règle; Démarrer; Arrêter

## Redirection locale {#forwards-local}

Choisissez **Locale : ouvrir ici un service distant** quand un service peut être atteint depuis le serveur mais pas depuis votre ordinateur.

Par exemple, une base de données sur **db.internal**, port 5432, n'est accessible que depuis le serveur **web** :

1. Choisissez **Nouvelle règle**, puis **Locale : ouvrir ici un service distant**.
2. Sous **Via**, choisissez **web**.
3. Sous **Adresse sur cet ordinateur**, laissez l'adresse vide et tapez un **Port** libre, comme 5432 ou 15432.
4. Sous **Destination**, tapez **db.internal** et son **Port**, 5432.
5. Choisissez **Enregistrer**, puis **Démarrer**.

Dirigez maintenant votre programme vers **localhost** et le port choisi à l'étape 3. Shellglow fait passer le trafic par **web** jusqu'à la base de données.

Quand **Adresse sur cet ordinateur** est vide, seul cet ordinateur peut utiliser la redirection. Taper une autre adresse de cet ordinateur permettrait aussi aux autres ordinateurs de votre réseau de l'utiliser, et votre organisation peut ne pas l'autoriser (voir [Ce que votre organisation peut limiter](#forwards-policy)).

@index: redirection locale; -L; atteindre une base de données; localhost; Destination; Adresse sur cet ordinateur

## Redirection distante {#forwards-remote}

Choisissez **Distante : ouvrir un service d'ici de l'autre côté** pour faire l'inverse : permettre au serveur d'atteindre un service de votre côté.

Par exemple, pour permettre au serveur **web** d'atteindre un site web de test qui tourne sur votre ordinateur sur le port 3000 :

1. Choisissez **Nouvelle règle**, puis **Distante : ouvrir un service d'ici de l'autre côté**.
2. Sous **Via**, choisissez **web**.
3. Sous **Adresse sur le serveur**, laissez l'adresse vide et tapez le **Port** sur lequel le serveur doit écouter, comme 8080. Un port à 0 laisse le serveur en choisir un.
4. Sous **Destination**, tapez **localhost** et **3000**.
5. Choisissez **Enregistrer**, puis **Démarrer**.

Les programmes du serveur peuvent maintenant ouvrir **localhost:8080** et atteindre votre site web.

Si **Adresse sur le serveur** est laissée vide, le port n'est ouvert qu'au serveur lui-même. La possibilité pour d'autres ordinateurs de l'atteindre dépend aussi de la configuration du serveur SSH.

@index: redirection distante; tunnel inverse; -R; Adresse sur le serveur; exposer un service local

## Redirection dynamique {#forwards-dynamic}

Choisissez **Dynamique : un proxy SOCKS** pour créer sur votre ordinateur un proxy qui fait passer chaque connexion par le serveur. C'est utile pour parcourir un réseau interne comme si vous étiez assis devant le serveur.

1. Choisissez **Nouvelle règle**, puis **Dynamique : un proxy SOCKS**.
2. Sous **Via**, choisissez l'hôte.
3. Sous **Adresse sur cet ordinateur**, laissez l'adresse vide et tapez un **Port**, comme 1080.
4. Choisissez **Enregistrer**, puis **Démarrer**.

Il n'y a pas de **Destination** ici : chaque programme décide où il va. Configurez votre navigateur ou un autre programme pour utiliser un proxy SOCKS5 sur **localhost**, port 1080. Les noms sont résolus de l'autre côté, donc les noms internes fonctionnent aussi.

Un programme qui se connecte au proxy puis ne dit rien est relâché au bout de quelques secondes.

@index: redirection dynamique; proxy SOCKS; SOCKS5; -D; naviguer via le serveur

## Démarrage automatique {#forwards-auto}

Activez **Démarrer avec Shellglow** dans une règle, et cette redirection démarre d'elle-même chaque fois que Shellglow démarre. Si elle ne peut pas démarrer, par exemple parce que l'hôte est injoignable, Shellglow vous le signale par un message qui nomme la règle.

Les redirections continuent de fonctionner quand la fenêtre est fermée si Shellglow reste dans la zone de notification (voir [La zone de notification et la fermeture](#start-tray)).

Une redirection a besoin de sa connexion à l'hôte. Si l'hôte demande un mot de passe à chaque fois, Shellglow vous le demande quand la redirection démarre. Pour démarrer sans qu'on vous le demande, conservez le mot de passe dans [le coffre](#vault), ou utilisez une clé (voir [S'identifier](#hosts-sign-in)).

Votre organisation peut empêcher les redirections de démarrer d'elles-mêmes. Vous les démarrez alors avec **Démarrer** comme d'habitude.

@index: démarrage automatique; Démarrer avec Shellglow; démarrer automatiquement; redirections au démarrage

## Ce que votre organisation peut limiter {#forwards-policy}

Si votre organisation gère Shellglow, elle peut limiter la redirection de ports (voir [Stratégies de l'entreprise](#policies)) :

- Elle peut désactiver la redirection de ports. Démarrer une redirection indique alors que votre organisation a désactivé la redirection de ports.
- Elle peut n'autoriser les redirections que sur l'adresse propre de cet ordinateur. Une règle qui écoute sur une autre adresse est refusée, avec un message indiquant que votre organisation n'autorise les redirections que sur l'adresse propre de cet ordinateur. Laissez l'adresse vide, ou utilisez 127.0.0.1, et cela fonctionne.
- Elle peut empêcher les redirections de démarrer d'elles-mêmes avec Shellglow.

Les programmes d'IA peuvent aussi démarrer et arrêter des redirections, mais seulement si vous les autorisez à agir (voir [Accès IA](#ai)).

@index: stratégie; organisation; redirection désactivée; boucle locale uniquement; loopback; paramètres gérés
