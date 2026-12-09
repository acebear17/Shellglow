# Extraits et macros {#snippets}

Un extrait est un script que vous utilisez souvent, enregistré une fois pour toutes afin de ne plus jamais avoir à le taper. Une macro est un enregistrement de ce que vous avez tapé dans un terminal, que Shellglow peut retaper pour vous. Les deux se trouvent sur la page **Extraits**, que vous ouvrez depuis la barre de gauche.

La liste affiche vos extraits, triés par paquet puis par nom, avec la première ligne de chaque script en dessous. Les macros apparaissent en dessous, sous **Macros**. Tapez dans **Rechercher** en haut pour restreindre la liste : la recherche porte sur les noms, les paquets et le texte des scripts.

Chaque extrait a trois boutons à sa droite :

- **Exécuter dans ce terminal** le tape dans le terminal que vous utilisez.
- **Exécuter sur les hôtes choisis** l'exécute sur les hôtes cochés sous **Exécuter sur**.
- **Supprimer** le supprime. Un message propose de l'annuler pendant quelques instants.

Votre organisation peut désactiver les extraits ou les macros. Dans ce cas, leur exécution est refusée avec un message qui l'indique. Voir [Règles de votre organisation](#policies).

@index: extraits; scripts; commandes enregistrées; macros; page Extraits; rechercher des extraits

## Écrire un extrait {#snippets-write}

Appuyez sur **Nouvel extrait** en haut de la page **Extraits**. Une fenêtre s'ouvre avec trois champs :

- **Nom** : le nom de l'extrait dans la liste. Si vous le laissez vide, Shellglow utilise le début de la première ligne du script.
- **Paquet** : un groupe facultatif, comme Serveurs web ou Sauvegardes. Les extraits d'un même paquet sont regroupés, et la liste les affiche sous la forme paquet / nom.
- **Script** : les commandes elles-mêmes, une par ligne, exactement comme vous les taperiez.

Appuyez sur **Enregistrer** (ou sur Entrée dans le champ du nom) pour le conserver. Un extrait dont le script est vide n'est pas enregistré.

Pour modifier un extrait plus tard, cliquez sur son nom dans la liste. La même fenêtre s'ouvre, intitulée cette fois **Modifier l'extrait**.

Un script peut contenir des variables que vous remplissez à chaque exécution, comme le nom d'un service ou d'un dossier, et quelques-unes que Shellglow remplit de lui-même, comme l'adresse du serveur. Voir [Variables](#snippets-blanks).

@index: nouvel extrait; modifier un extrait; paquet; script; nom de l'extrait

## Variables {#snippets-blanks}

Une variable est un mot entre doubles accolades, comme {{service}}. À chaque exécution de l'extrait, Shellglow la demande dans une petite fenêtre, une variable à la fois, et met votre réponse à sa place.

Par exemple, le script

sudo systemctl restart {{service}}

demande **service** ; tapez nginx et la commande exécutée est sudo systemctl restart nginx.

Les variables permettent encore quelques autres choses :

- **Une réponse suggérée.** Écrivez {{folder:/tmp}} et la fenêtre s'ouvre avec /tmp déjà rempli. Vous pouvez le garder ou taper autre chose.
- **La même variable deux fois.** Si {{file}} apparaît à plusieurs endroits, la question n'est posée qu'une fois et chaque endroit reçoit la même réponse.
- **Du texte qui ressemble seulement à une variable.** Les accolades qui ne contiennent pas un simple nom, comme {{.Names}} utilisé par certains programmes, sont laissées exactement telles quelles. Pour garder un vrai {{ dans le script, écrivez une barre oblique inverse devant.

Ce que vous tapez est inséré exactement tel quel : une réponse peut donc être plusieurs options ou un chemin avec un caractère générique ; dans le script, mettez entre guillemets une variable dont la réponse doit rester un seul mot. Un programme d'IA ne remplit jamais ces variables.

Si vous fermez la fenêtre sans répondre, l'extrait ne s'exécute pas.

@index: champs à remplir; variables; espaces réservés; accolades; valeur par défaut

### Variables remplies par Shellglow {#snippets-built-in}

Ces cinq-là ne sont jamais demandées. Shellglow les remplit d'après le serveur sur lequel l'extrait s'exécute :

- {{host}} : le nom de l'hôte, tel qu'il est enregistré dans Shellglow.
- {{address}} : l'adresse du serveur, telle que Shellglow l'a utilisée pour s'y connecter.
- {{user}} : le nom d'utilisateur identifié.
- {{hostname}} : le nom d'hôte propre du serveur, qui peut différer du nom enregistré.
- {{uptime}} : depuis combien de temps le serveur fonctionne, par exemple up 3 days, 4 hours.

Par exemple, echo {{user}} on {{host}}, up for {{uptime}} s'exécute sur chaque serveur avec ses propres valeurs.

Shellglow ne colle pas les valeurs dans votre script. Il commence la ligne par celles que le script utilise, comme SG_HOST=web-1; et met la variable là où vous avez écrit {{host}} (et de même SG_ADDRESS, SG_USER, SG_HOSTNAME et SG_UPTIME), écrite de façon adaptée aux guillemets qui l'entourent : "$SG_HOST" hors guillemets, ${SG_HOST} entre guillemets doubles ou dans un here-document, et '"$SG_HOST"' entre guillemets simples, ce qui les ferme, lit la variable et les rouvre. Ainsi, la valeur est transmise telle quelle et n'est jamais exécutée comme une commande dans votre script. Shellglow connaît déjà les trois premières. Seul le serveur connaît les deux dernières : Shellglow les demande au shell du serveur, avec une petite commande comme $(hostname), quand l'extrait s'exécute. Quand Shellglow ne connaît pas l'utilisateur, il le demande au shell du serveur de la même façon. Quand il ne connaît pas l'adresse, le shell du serveur donne l'adresse par laquelle il atteint les autres réseaux (ip route, sous Linux), sinon sa première adresse (hostname -I, également sous Linux uniquement), ou son nom d'hôte s'il n'en a aucune.

Shellglow n'insère un nom, une adresse ou un utilisateur enregistré que s'il est composé de lettres sans accents, de chiffres et des signes . _ : @ - (sans commencer par -), et de % seulement dans une adresse IPv6 comme fe80::1%eth0. Tout le reste est refusé, quel que soit l'emplacement de la variable dans le script, car un programme auquel le script la transmet (eval, ssh, sh -c, awk, sudo bash <<EOF et bien d'autres) pourrait la relire comme du code. Le message l'indique : renommez l'hôte, ou tapez plutôt la valeur dans l'extrait. Par exemple, avec un hôte enregistré sous le nom web 1, echo {{host}} est refusé, et avec web-1 il s'exécute. Ce que le serveur lit lui-même ({{hostname}}, {{uptime}}, et une adresse ou un utilisateur que Shellglow ne connaît pas) est autorisé partout. Un here-document dont le mot de fin est entre guillemets (<<'EOF') ne remplit rien : une variable placée là est donc refusée aussi, de même qu'une variable placée après un case à l'intérieur de $(…) ou d'un sous-shell, ou après des guillemets ou une commande à l'intérieur de $((…)), là où Shellglow ne peut pas distinguer les guillemets.

Ces variables nécessitent un shell POSIX sur le serveur : sh, bash ou zsh, comme sur presque tous les serveurs Linux ou Unix. fish, csh et PowerShell ne les comprennent pas, et sur un serveur dont Shellglow sait qu'il fonctionne sous Windows, l'extrait est refusé avec un message. Shellglow apprend le système d'un serveur à la première connexion, et reconnaît Windows à la façon dont répondent son invite de commandes ou PowerShell. Ce sont de simples variables du shell, non exportées : un shell lancé par votre script (sudo sh -c, bash script.sh) ne les voit pas ; le texte que vous lui passez sur la ligne de commande, comme sudo sh -c 'echo {{host}}', reçoit bien la valeur.

Quand un programme d'IA exécute un extrait, ces cinq variables sont remplies de la même façon, à une différence près : la ligne est écrite avant que la question vous soit posée et avant toute connexion, donc {{address}} est l'adresse enregistrée et {{user}} est lu sur le serveur, en tant que l'utilisateur sous lequel Shellglow s'identifie. Comme la ligne définit alors des variables, Shellglow vous demande avant de l'exécuter, sauf si vous l'avez autorisé autrement. Un extrait qui demande d'autres variables ne peut être exécuté que par vous : un programme d'IA qui essaie en est informé, et rien ne s'exécute.

Dans l'éditeur d'extrait, sous **Script**, chacune des cinq est listée avec ce qu'elle contient : appuyez sur l'une d'elles pour l'ajouter à la fin du script.

@index: variables intégrées; host; address; user; hostname; uptime; nom du serveur; adresse du serveur; nom d'hôte

## Exécuter un extrait dans un terminal {#snippets-here}

Pour utiliser un extrait dans le terminal que vous avez devant vous :

1. Cliquez dans l'onglet de terminal que vous voulez utiliser, pour qu'il soit l'onglet actif.
2. Ouvrez la page **Extraits**.
3. Appuyez sur **Exécuter dans ce terminal** à côté de l'extrait.
4. Répondez aux variables qu'il demande, le cas échéant.

Shellglow revient au terminal et y tape le script, suivi d'Entrée, exactement comme si vous l'aviez tapé vous-même. Un script de plusieurs lignes est tapé ligne par ligne.

Si aucun terminal n'est ouvert, vous voyez **Choisissez d'abord quelque chose**. Ouvrez d'abord une session : voir [Terminal](#terminal).

Comme le script est tapé dans la session, il s'exécute dans l'état où se trouve le terminal à ce moment-là. Assurez-vous que le terminal est à une invite et pas au milieu d'un autre programme.

@index: exécuter dans ce terminal; insérer un extrait; taper un extrait; terminal actif

## Exécuter un extrait sur plusieurs hôtes {#snippets-hosts}

Vous pouvez exécuter un même extrait sur de nombreux serveurs à la fois et voir ce que chacun a répondu.

1. Sur la page **Extraits**, regardez le panneau **Exécuter sur** à droite. Il liste vos hôtes SSH enregistrés.
2. Activez chaque hôte voulu.
3. Appuyez sur **Exécuter sur les hôtes choisis** à côté de l'extrait, et répondez aux variables qu'il demande, le cas échéant.

Shellglow se connecte à chaque hôte en arrière-plan et y exécute le script. Sous la liste des hôtes, chacun affiche son nom avec une marque :

- … pendant qu'il est encore en cours ;
- ✓ quand le script s'est terminé avec succès ;
- ✕ quand il s'est terminé par une erreur ou que la connexion a échoué.

Ce que chaque hôte a affiché apparaît sous son nom. Le script s'exécute seul, sans fenêtre de terminal : il ne peut donc pas répondre à des questions comme une demande de mot de passe de sudo. Une exécution qui dure plus de deux minutes est arrêtée.

Si aucun hôte n'est activé, vous voyez **Choisissez d'abord quelque chose**. Les hôtes qui ont besoin d'un mot de passe le demandent comme lors d'une connexion. Voir [Hôtes](#hosts).

@index: exécuter sur les hôtes choisis; plusieurs serveurs; plusieurs hôtes; Exécuter sur; résultats par hôte

## Enregistrer et lire des macros {#snippets-macros}

Une macro retient ce que vous avez tapé dans un terminal pour que Shellglow puisse le retaper plus tard.

#### Enregistrer

1. Dans un terminal, appuyez sur le bouton **Enregistrer une macro** dans la barre au-dessus du terminal. Il reste en surbrillance pendant l'enregistrement.
2. Tapez vos commandes comme d'habitude.
3. Appuyez de nouveau sur **Enregistrer une macro** pour arrêter. Un message indique **Macro enregistrée sous** suivi de son nom.

Le nom est la première commande que vous avez tapée (raccourcie si elle est longue). Chaque ligne jusqu'à Entrée devient une étape, et les pauses de plus d'une seconde sont conservées comme des attentes (30 secondes au plus chacune). Les lettres effacées avec Retour arrière sont omises.

Les mots de passe ne sont jamais enregistrés : tout ce qui est tapé pendant que le terminal masque votre saisie, ou qui n'est pas apparu à l'écran, est écarté.

#### Lire

Les macros sont listées sur la page **Extraits**, sous **Macros**. Ouvrez le terminal que vous voulez utiliser, puis cliquez sur la macro ou appuyez sur **Lire**. Shellglow passe au terminal et y tape les étapes. Fermer l'onglet l'arrête.

Appuyez sur **Supprimer** pour supprimer une macro ; un message propose d'annuler.

@index: macros; enregistrer une macro; lire une macro; rejouer une macro; enregistrement des frappes; rejouer la saisie
