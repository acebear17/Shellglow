# Scripts {#scripts}

Un script est un petit programme, écrit en Lua, que Shellglow exécute pour vous. Il peut consulter vos hôtes, se connecter à ceux que vous choisissez, y exécuter des commandes, lire et copier des fichiers, et présenter ce qu'il a trouvé dans un tableau. Lua est fourni avec Shellglow : il n'y a rien à installer. Les scripts se trouvent sur la page **Scripts**, que vous ouvrez depuis la barre de gauche.

Trois choses se ressemblent dans Shellglow, et chacune sert à autre chose :

- Un [extrait](#snippets) est une commande, ou quelques-unes, enregistrée pour que Shellglow la tape ou l'exécute pour vous.
- Une [macro](#snippets-macros) est un enregistrement de ce que vous avez tapé dans un terminal, retapé tel quel.
- Un script décide lui-même de la suite. Il peut comparer des réponses, parcourir de nombreux hôtes, vous demander des valeurs et construire un rapport.

La liste affiche d'abord **Vos scripts**, puis **Prise en main** et **Exemples**, fournis avec Shellglow. Sous chaque nom figure ce que le script dit de lui-même. Tapez dans **Rechercher** pour restreindre la liste. Cliquez sur un script pour l'ouvrir dans un onglet. Ouvrir un script ne fait que l'afficher : rien ne s'exécute tant que vous n'appuyez pas sur **Exécuter**.

Chaque script a des boutons à sa droite :

- **Exécuter** ouvre le script dans son onglet et l'y exécute.
- **Renommer** lui donne un autre nom. Son fichier est renommé lui aussi.
- **Dupliquer** en fait une copie qui est à vous. Pour un script fourni avec Shellglow, le bouton s'appelle **Enregistrer comme mon propre script**.
- **Exporter** en enregistre une copie dans un fichier.
- **Supprimer** le supprime, après avoir demandé.

En haut de la page, **Nouveau script** commence un script, **Importer** en ajoute un depuis un fichier, **Guide** ouvre cette page, et **Tout arrêter** apparaît pendant qu'un script s'exécute.

La [palette de commandes](#start-palette) propose la même chose : **Nouveau script**, **Importer un script**, **Guide des scripts**, **Ouvrir le dossier des scripts**, et chaque script de la liste par son nom.

@index: scripts; Lua; page Scripts; automatisation; bibliothèque de scripts; scripts de prise en main; exemples; différence entre extraits, macros et scripts

## Écrire un script {#scripts-write}

Appuyez sur **Nouveau script**, donnez-lui un nom et choisissez de quoi partir : **Un script vide**, ou **Exécuter une commande sur les hôtes choisis**. Appuyez sur **Créer**. Le script s'ouvre dans un onglet, dans le même éditeur que n'importe quel autre fichier : voir [Modifier des fichiers](#files-edit). Ctrl+S l'enregistre.

Pendant que vous tapez, Shellglow lit le script sans l'exécuter. Une erreur est soulignée et listée sous **Problèmes**, sous le texte. Quand vous tapez shellglow. l'éditeur suggère la suite et dit à quoi sert chaque fonction.

Les premières lignes d'un script sont des commentaires qui disent ce qu'il est. Les plus utilisés :

- -- @name : le nom du script dans la liste.
- -- @description : la ligne affichée sous son nom.
- -- @permission : une chose que le script doit être autorisé à faire, comme sessions.execute pour exécuter des commandes. Une ligne par permission.
- -- @parameter : une valeur que Shellglow demande avant l'exécution du script : du texte, un nombre, oui ou non, ou un choix dans une liste.

Les scripts sous **Prise en main** montrent chacun de ces éléments en quelques lignes, et aucun d'eux ne se connecte à quoi que ce soit. Ils ne peuvent pas être modifiés : appuyez sur **Enregistrer comme mon propre script** pour obtenir une copie que vous pouvez modifier. Ctrl+Maj+S fait de même pour n'importe quel script, avec ce que contient l'éditeur.

Chacun de vos scripts est un simple fichier .lua dans le dossier des scripts de Shellglow. **Ouvrir le dossier des scripts**, dans la palette de commandes, montre où il se trouve. Un fichier .lua que vous y placez vous-même apparaît dans la liste comme **Trouvé dans le dossier des scripts**, et est traité comme un script importé. Quand un fichier Lua venu d'ailleurs est ouvert dans un onglet, **Ajouter à mes scripts**, dans la palette de commandes, l'importe.

N'écrivez pas de mot de passe dans un script. Les informations d'identification d'un hôte restent avec l'hôte : un script se connecte avec elles et ne les voit jamais.

@index: nouveau script; écrire un script; éditeur Lua; en-tête de script; nom; description; permission; paramètre; Problèmes; dossier des scripts; fichier lua; Enregistrer comme mon propre script; Ajouter à mes scripts

## Exécuter un script {#scripts-run}

Avec l'onglet du script au premier plan, appuyez sur **Exécuter le script** dans la barre au-dessus du texte, ou sur F5. Ce qui s'exécute est ce que contient l'éditeur à ce moment-là, enregistré ou non. Si le script contient une erreur, la ligne est indiquée et rien ne s'exécute.

Avant qu'il démarre, Shellglow demande ce dont le script a besoin :

- **Ses valeurs**, quand le script a des paramètres. Une valeur qui ne convient pas, comme un nombre hors plage, y est refusée, avec la raison à côté. L'exécution suivante part de ce que vous avez indiqué la dernière fois.
- **Ses hôtes**, quand le script travaille sur des hôtes. Cochez-les comme sur la page Extraits. Le script n'atteint que les hôtes cochés pour cette exécution.

Ensuite, si le script a besoin d'une autorisation, Shellglow pose la question. Voir [Ce qu'un script peut faire](#scripts-allow).

Ce que le script écrit apparaît sous **Sortie**, sous le texte, avec les avertissements et les erreurs signalés. La ligne au-dessus indique où en est l'exécution : **En cours d'exécution**, son avancement quand le script l'indique, et à la fin **Terminé**, **Échec** ou **Arrêté**, avec la durée. Ce que le script renvoie est affiché comme **Résultat**. Un tableau affiche ses 200 premières lignes ; **Enregistrer le tableau en CSV**, dans la palette de commandes, l'enregistre en entier.

Quand une exécution échoue, la sortie dit de quel genre d'échec il s'agit : une erreur dans le script, une valeur qui n'est pas correcte, une chose qu'il n'était pas autorisé à faire, une chose désactivée ici, une limite atteinte, ou le fait qu'il a été arrêté. Là où le script lui-même s'est trompé, sa ligne est signalée.

#### Arrêter

Appuyez sur **Arrêter le script**, ou sur Maj+F5. Le script s'arrête là où il en est. Arrêter n'annule pas ce qu'un serveur a déjà fait. Fermer l'onglet d'un script en cours d'exécution demande d'abord, puis l'arrête, et fermer Shellglow fait de même. **Tout arrêter**, sur la page Scripts, arrête tous les scripts.

Un même script ne s'exécute qu'une fois à la fois. Plusieurs scripts peuvent s'exécuter ensemble, huit au plus ; les autres attendent leur tour. Un script s'arrête de lui-même quand il dure plus longtemps, utilise plus de mémoire ou écrit plus que ne le permettent les paramètres : voir [Paramètres des scripts](#settings-scripting).

Quand Shellglow est verrouillé, ce qu'un script demande est fermé sans réponse, et aucun script ne démarre tant que vous ne l'avez pas déverrouillé.

@index: exécuter un script; lancer un script; Exécuter le script; F5; arrêter un script; Maj+F5; Tout arrêter; sortie d'un script; Sortie; résultat; échec d'un script; paramètres; choisir les hôtes d'un script; enregistrer le tableau; CSV

## Ce qu'un script peut faire {#scripts-allow}

Un script qui ne fait que des calculs n'a besoin d'aucune permission. Un script qui se connecte à des hôtes, exécute des commandes, ou lit et écrit des fichiers le dit dans ses premières lignes, et Shellglow vous pose la question avant que quoi que ce soit ne s'exécute. La question s'intitule **Autoriser … à s'exécuter ?** et liste chaque chose que le script demande à faire, les hôtes, et les dossiers de cet ordinateur. Ce qui mérite un second regard, comme l'exécution de commandes, est mis en évidence.

- **Autoriser une fois** permet à cette exécution de faire ce qui est listé.
- **Toujours autoriser cette version** fait de même et ne repose pas la question tant que le script reste exactement tel qu'il est. Changez une seule lettre et la question est posée de nouveau.
- **Ne pas autoriser** n'exécute rien.

Shellglow limite le script à ce que vous avez autorisé. Quand un script en cours d'exécution cherche à atteindre un hôte ou un dossier qui n'en faisait pas partie, Shellglow s'arrête là et demande : **Autoriser pour cette exécution**, **Autoriser ceci une fois** ou **Ne pas autoriser**.

Un script peut aussi vous demander quelque chose pendant son exécution : une valeur, un choix, un fichier. Cette question est affichée par Shellglow et son titre nomme le script. N'y tapez pas de mot de passe : le script lit ce que vous répondez.

Quoi que vous autorisiez, un script ne voit jamais les mots de passe, les clés ni rien d'autre du coffre. Il ne peut pas lancer de programmes sur cet ordinateur, ne peut pas atteindre les dossiers propres à Shellglow, et n'atteint le réseau que par vos hôtes.

Un script que vous avez importé, ou un script trouvé dans le dossier des scripts, fait l'objet de la même question, et ne s'exécute que dans un processus à lui, que le système tient à l'écart du reste de cet ordinateur. Là où Shellglow dispose de ce processus, vos propres scripts s'y exécutent aussi. Sur un système où Shellglow ne dispose pas d'un tel processus, un script importé ne s'exécute pas, et le dit.

@index: permissions des scripts; autorisations des scripts; autoriser un script; Autoriser une fois; Toujours autoriser cette version; Ne pas autoriser; ce que les scripts peuvent faire; questions d'un script; sécurité des scripts; script importé; mots de passe et scripts

## Importer et exporter {#scripts-share}

Appuyez sur **Importer** et choisissez un fichier .lua. Shellglow le copie dans vos scripts, le marque **Importé** et l'ouvre pour que vous le lisiez. Rien ne s'en exécute. Si vous avez déjà un script de ce nom, Shellglow pose la question ; **Garder les deux** donne un autre nom au nouveau.

**Exporter** enregistre une copie d'un script là où vous le choisissez. La copie est le texte du script et rien d'autre : ni réponses, ni approbations, ni sortie.

Un script est du texte, de 1 Mio au plus. Un fichier qui n'est pas du texte est refusé.

@index: importer un script; exporter un script; partager un script; Garder les deux; Importé

## Paramètres et votre organisation {#scripts-rules}

**Paramètres**, **Scripts** définit combien de temps un script peut s'exécuter, ce qu'il peut utiliser, et ce qui est conservé des exécutions terminées. Voir [Paramètres des scripts](#settings-scripting).

Votre organisation peut désactiver les scripts, ou certaines de leurs parties : en écrire de nouveaux, les modifier, importer, exporter, exécuter des commandes sur des serveurs, accéder à des fichiers. Elle peut aussi exiger que les scripts soient signés. Ce qui est désactivé le dit là où vous l'utiliseriez. Voir [Règles de votre organisation](#policies).

@index: paramètres des scripts; scripts désactivés; scripts signés; limites des scripts
