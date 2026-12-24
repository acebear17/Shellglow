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

## Exécuter un extrait à la connexion d'un hôte {#snippets-start}

Choisissez l'extrait dans les paramètres de l'hôte, sous **Terminal**, **Exécuter à la connexion**. Shellglow le tape dès que le serveur est prêt, à chaque connexion, y compris quand l'hôte se reconnecte après une coupure.

Il est rempli comme quand vous l'exécutez vous-même. Mais personne n'est là pour répondre : une variable avec une réponse suggérée, comme {{folder:/tmp}}, reçoit cette réponse, et un extrait dont une variable n'en a pas ne s'exécute pas. Les paramètres de l'hôte le disent quand vous le choisissez, et un message indique ce qu'il demande à la connexion.

Shellglow vous prévient aussi si l'extrait a été supprimé entre-temps, ou si votre organisation a désactivé les extraits. L'hôte se connecte quand même.

@index: exécuter à la connexion; extrait de démarrage; commande de démarrage; script de connexion

## Exécuter un extrait sur plusieurs hôtes {#snippets-hosts}

Vous pouvez exécuter un même extrait sur de nombreux serveurs à la fois, vérifier l'exécution avant qu'elle commence et suivre ce que fait chaque serveur.

#### Choisir les hôtes

Le panneau **Exécuter sur**, à droite de la page **Extraits**, liste vos hôtes SSH enregistrés : les favoris d'abord, puis par nom, les nombres comptant comme des nombres (web-2 avant web-10). Cochez les hôtes voulus.

- **Rechercher des hôtes** réduit la liste par nom, adresse, groupe ou étiquette. Cela ne change que l'affichage : les hôtes cochés le restent, et la ligne sous la recherche indique combien sont choisis.
- **Tout sélectionner** coche tous les hôtes. Pendant une recherche, il devient **Sélectionner les résultats** ou **Désélectionner les résultats** et ne change que les hôtes affichés.
- **Effacer la sélection** décoche tous les hôtes, affichés ou non.

Au clavier : Tab atteint la liste, les flèches, Origine, Fin, Page précédente et Page suivante s'y déplacent, Espace ou Entrée coche un hôte, et Ctrl+A coche tous ceux qui sont affichés.

#### Vérifier l'exécution

Appuyez sur **Exécuter sur les hôtes choisis** à côté de l'extrait et répondez aux variables qu'il demande, le cas échéant. Shellglow montre alors ce qui va se passer : le nom de l'extrait, combien d'hôtes et lesquels, leurs groupes, le script et vos réponses (la réponse à une variable dont le nom évoque un mot de passe ou un jeton est masquée). Il indique aussi quels hôtes choisis sont écartés et pourquoi, lesquels n'ont pas répondu à la dernière vérification, et vous prévient quand le script contient des commandes qui peuvent supprimer ou écraser des données. Rien ne s'exécute tant que vous n'appuyez pas sur **Exécuter sur … hôtes**. Ce que vous cherchez ou cochez ensuite ne change pas une exécution déjà vérifiée. Appuyez sur **Annuler** ou Échap pour sortir sans rien exécuter.

#### Suivre l'exécution

Le panneau de droite indique combien d'hôtes sont terminés, réussis, en échec ou arrêtés, en cours ou en attente, et depuis combien de temps. Dix hôtes s'exécutent à la fois ; les autres attendent leur tour. Chaque hôte dit son état en toutes lettres, comme **Connexion en cours**, **Réussi**, **Échec, code de sortie 3**, **Délai dépassé** ou **Résultat inconnu**, et en choisir un montre ce qu'il a affiché. **Seulement les échecs** masque les autres. Une seule exécution a lieu à la fois.

Le script s'exécute seul, sans fenêtre de terminal : il ne peut donc pas répondre à des questions comme une demande de mot de passe de sudo. Un hôte dont le script dure plus de deux minutes est signalé comme délai dépassé. Un hôte supprimé, ou dont l'adresse ou la connexion a changé après votre vérification, est écarté.

#### Arrêter

**Arrêter** met fin à toute l'exécution : les hôtes en attente ne commencent pas, et Shellglow demande à chaque hôte en cours de terminer son script. **Arrêter cet hôte** fait de même pour le seul hôte choisi. Arrêter n'annule pas ce qu'un serveur a déjà fait. Quand un serveur ne confirme pas la fin du script, il est affiché comme **Arrêté ici, peut-être encore en cours là-bas** : vérifiez-le avant de relancer le script. Les terminaux ouverts sur ces hôtes ne sont pas touchés.

#### Quand elle est terminée

**Réessayer les échecs** et **Réessayer cet hôte** ouvrent la même vérification pour les seuls hôtes en échec, et préviennent là où le script avait déjà commencé. **Copier les résultats** met dans le presse-papiers l'état et la sortie de chaque hôte, sans le script ni vos réponses. **Fermer les résultats** revient aux hôtes ; **Afficher l'exécution** rappelle les résultats.

Les hôtes qui ont besoin d'un mot de passe le demandent comme lors d'une connexion. Voir [Hôtes](#hosts).

@index: exécuter sur les hôtes choisis; plusieurs serveurs; plusieurs hôtes; Exécuter sur; résultats par hôte; arrêter une exécution; réessayer les échecs; tout sélectionner

## Enregistrer et lire des macros {#snippets-macros}

Une macro retient ce que vous avez tapé dans un terminal pour que Shellglow puisse le retaper plus tard.

#### Enregistrer

1. Dans un terminal, appuyez sur le bouton **Enregistrer une macro** dans la barre au-dessus du terminal. Il reste en surbrillance pendant l'enregistrement.
2. Tapez vos commandes comme d'habitude.
3. Appuyez de nouveau sur **Enregistrer une macro** pour arrêter. Un message indique **Macro enregistrée sous** suivi de son nom.

Le nom est la première commande que vous avez tapée (raccourcie si elle est longue). Chaque ligne jusqu'à Entrée devient une étape, et les pauses de plus d'une seconde sont conservées comme des attentes (30 secondes au plus chacune). Après une touche qui peut terminer un programme, comme **Ctrl+C**, une pause plus courte est conservée aussi. Les lettres effacées avec Retour arrière sont omises.

Les mots de passe ne sont jamais enregistrés : tout ce qui est tapé pendant que le terminal masque votre saisie, ou qui n'est pas apparu à l'écran, est écarté.

#### Lire

Les macros sont listées sur la page **Extraits**, sous **Macros**. Ouvrez le terminal que vous voulez utiliser, puis appuyez sur **Lire** à côté de la macro. Shellglow passe au terminal et y tape les étapes. Fermer l'onglet l'arrête.

#### Modifier

Cliquez sur une macro pour la renommer ou changer ses étapes. Rien n'est lu pendant la modification.

- **Taper** tape du texte. Les touches s'écrivent `<Enter>`, `<Tab>`, `<Esc>`, `<Up>` ou `<Ctrl+C>` ; terminez une commande par `<Enter>`. Pour taper un tel mot lui-même, écrivez son `<` sous la forme `<lt>`.
- **Attendre** fait une pause d'un nombre de secondes.
- **Attendre un texte** attend que le texte apparaisse dans le terminal. S'il n'apparaît pas à temps, la macro s'arrête là.
- **Lire une macro** lit une autre macro, puis continue.

`${HOST}`, `${USER}` et `${DATE}` représentent l'adresse de l'hôte, son utilisateur et la date du jour. Écrivez `$${HOST}` pour taper `${HOST}` lui-même.

Les flèches changent l'ordre des étapes. N'écrivez pas de mot de passe dans une macro : il serait enregistré et tapé tel quel. Si vous lancez une macro avec `--run-macro`, utilisez son nouveau nom après l'avoir renommée.

Votre organisation peut désactiver les macros. Vous pouvez toujours les renommer, les modifier et les supprimer, mais pas les enregistrer ni les lire.

Appuyez sur **Supprimer** pour supprimer une macro ; un message propose d'annuler.

@index: macros; enregistrer une macro; lire une macro; modifier une macro; renommer une macro; rejouer une macro; enregistrement des frappes; rejouer la saisie
