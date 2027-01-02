# Fichiers {#files}

La page **Fichiers** est un navigateur de fichiers à deux côtés, pour copier des fichiers entre votre ordinateur et un serveur, ou entre deux serveurs.

Chaque côté peut afficher cet ordinateur ou n'importe lequel de vos hôtes qui proposent des fichiers : les hôtes SSH, SFTP, FTP, S3, WebDAV, Azure Blob Storage et Google Cloud Storage. Pour ouvrir directement les fichiers d'un hôte, choisissez **Fichiers sur cet hôte** dans le menu de l'hôte, dans la page **Hôtes** ; l'hôte s'ouvre du côté droit.

Vous pouvez aussi voir les fichiers d'un serveur à côté de son terminal (voir [Les fichiers à côté d'un terminal](#terminal-files)).

Votre organisation peut désactiver le navigateur de fichiers.

@index: fichiers; navigateur de fichiers; SFTP; FTP; S3; WebDAV; Azure; Google Cloud Storage; gestionnaire de fichiers

## Les deux côtés {#files-sides}

En haut de chaque côté se trouve une liste d'emplacements : **Cet ordinateur** et vos hôtes. Choisissez-en un pour afficher ses fichiers. Si l'hôte demande un mot de passe ou une clé de serveur, Shellglow vous le demande, comme pour un terminal.

Sous la liste :

- **Dossier parent** remonte au dossier du dessus, et **Actualiser** relit le dossier.
- **Afficher les fichiers cachés** affiche ou masque les fichiers cachés (voir [Fichiers cachés, filtres et tri](#files-hidden)).
- La zone **Dossier** indique où vous êtes. Saisissez un autre dossier et appuyez sur **Entrée** pour y aller.
- La zone **Filtrer** n'affiche que les noms contenant ce que vous tapez.

Double-cliquez sur un dossier pour l'ouvrir, et double-cliquez sur un fichier pour le modifier (voir [Modifier des fichiers](#files-edit)). Les liens mènent à ce vers quoi ils pointent.

Cliquez sur un fichier pour le choisir. Maintenez **Ctrl** et cliquez pour en choisir plusieurs, ou **Maj** pour en choisir une suite. Le bas du côté indique combien d'éléments il y a, ou combien sont choisis.

Au clavier, appuyez sur **Tab** jusqu'à ce qu'une liste ait le clavier. Les flèches, **Origine**, **Fin**, **Page précédente** et **Page suivante** s'y déplacent et choisissent le fichier où vous êtes. Maintenez **Maj** pour choisir une suite, ou **Ctrl** pour vous déplacer sans choisir et appuyez sur **Espace** pour en ajouter un. **Entrée** ouvre, **Suppr** supprime (Shellglow demande d'abord) et la touche **Menu** ou **Maj+F10** ouvre le menu. Les titres des colonnes sont aussi accessibles avec **Tab**.

Si un dossier ne peut pas être lu, le côté indique **Impossible d'ouvrir ce dossier**, avec la raison et **Réessayer**.

@index: deux côtés; emplacements; Cet ordinateur; Dossier parent; Actualiser; Dossier; choisir des fichiers

## Copie et transferts {#files-transfers}

Pour copier des fichiers d'un côté à l'autre :

1. Ouvrez, d'un côté, le dossier dans lequel vous voulez copier.
2. De l'autre côté, choisissez les fichiers ou dossiers à copier.
3. Cliquez sur **Copier →** (du côté gauche) ou **← Copier** (du côté droit). Vous pouvez aussi faire un clic droit et choisir **Copier**.

Vous pouvez aussi faire glisser des fichiers depuis votre ordinateur (depuis l'Explorateur Windows, par exemple) et les déposer sur un côté : ils sont copiés dans le dossier que ce côté affiche, qu'il s'agisse d'un serveur ou de cet ordinateur. Sous Windows, le côté sous le pointeur s'éclaire avant que vous lâchiez. Là où le système ne dit pas où se trouve le pointeur, Shellglow demande, une fois les fichiers déposés, de quel côté les copier. Si ce côté ouvre encore son dossier, ou affiche un autre dossier au moment où vous choisissez, rien n'est copié et Shellglow le dit.

#### La liste des transferts

Les transferts apparaissent dans une liste sous les deux côtés. Chacun dit ce qu'il copie, de quel emplacement vers lequel, ce qu'il fait (**Attend son tour**, **Copie en cours**, **Vérification de la copie**, **En pause**, **Interrompu**, **Terminé**, **Ignoré**, **Échec** ou **Arrêté avant la fin**), combien est copié, à quelle vitesse et combien de temps il reste. Plusieurs fichiers sont copiés en même temps (quatre, sauf indication contraire dans vos paramètres), et les dates de modification sont conservées.

- **Mettre en pause** et **Reprendre** arrêtent et reprennent un transfert.
- **Démarrer ensuite** (la flèche d'un transfert qui attend son tour) le place avant les autres qui attendent.
- **Réessayer** relance un transfert qui a échoué ou a été arrêté. Les fichiers déjà copiés sont conservés.
- **Arrêter** (la croix d'un transfert encore en cours) l'arrête et supprime le fichier qu'il copiait à moitié. Il reste dans la liste.
- **Retirer de la liste** (la croix d'un transfert terminé) retire ce seul transfert, et aucun autre. S'il a échoué, le fichier à moitié copié qu'il a laissé est supprimé avec lui.

Au-dessus de la liste, **Tout mettre en pause**, **Tout reprendre**, **Tout réessayer** et **Tout arrêter** agissent sur tous les transferts à la fois ; Shellglow demande avant de tout arrêter. **Effacer les terminés** retire tous les transferts qui se sont bien terminés ou ont été ignorés. Les transferts en échec et arrêtés restent, pour que vous puissiez encore les réessayer.

Retirer un transfert de la liste ne supprime jamais les fichiers qu'il a copiés.

Un transfert qui se termine par **Ignoré** n'a rien copié, parce que le fichier était déjà là et que vous avez choisi de l'ignorer. Quand les copies sont vérifiées (voir [les paramètres de transfert de fichiers](#settings-file-transfer)), un transfert terminé dit que la copie a été vérifiée, ou **Taille vérifiée**, et une copie qui ne correspond pas compte comme un échec. Si un transfert échoue pendant que vous êtes sur une autre page, Shellglow vous le dit, avec **Afficher** pour venir ici.

#### Quand un fichier est déjà là

Quand un fichier du même nom se trouve déjà là où va la copie, Shellglow demande avant de le remplacer. La question nomme le dossier et le fichier, et donne la taille et la date des deux : celui qui est copié et celui qui est déjà là.

- **Remplacer** met le nouveau fichier à la place de l'ancien.
- **Garder les deux** garde l'ancien fichier et donne au nouveau un nom libre, comme `nom (1)`.
- **Ignorer** laisse ce fichier de côté.
- **Arrêter** arrête tout le transfert. Rien de ce qui est déjà là n'est modifié.

Quand un dossier est copié, **Tout remplacer**, **Garder les deux pour tous** et **Tout ignorer** répondent aussi pour ses autres fichiers. Un dossier déjà présent n'est jamais remplacé par un fichier : choisissez **Garder les deux** ou **Ignorer**. Pour qu'on vous le demande à chaque fois, laissez **Confirmer avant d'écraser** activé dans les [Paramètres](#settings-file-transfer).

#### Après un redémarrage

Les transferts inachevés restent dans la liste quand vous fermez Shellglow. À l'ouverture suivante, Shellglow dit combien sont revenus, et ils attendent dans la liste : cliquez sur **Reprendre** pour continuer. Avant de compléter un fichier à moitié copié, Shellglow ouvre de nouveau les deux emplacements, vérifie qu'il s'agit du même serveur et du même compte, et que le fichier et ce qui a déjà été copié n'ont pas changé. Si le fichier a changé, il demande : **Recommencer** copie de nouveau le fichier depuis le début, **Garder les deux** le copie sous un nom libre, **Ignorer** le laisse de côté.

Si un serveur n'est plus le même serveur ou le même compte, le transfert le dit et ne reprend pas tout seul : **Reprendre quand même…** demande d'abord. Arrêter un transfert revenu ouvre ses emplacements pour supprimer le fichier inachevé qu'il a laissé ; si ce n'est pas possible, Shellglow demande avant de l'arrêter en laissant le fichier.

Les transferts avec un hôte non enregistré (ouvert avec la connexion rapide) ne peuvent pas reprendre après un redémarrage. Si vous fermez Shellglow alors qu'il y en a, il le dit d'abord.

Si les modifications de la liste ne peuvent pas être enregistrées, par exemple parce que le disque est plein, un avertissement reste affiché jusqu'à ce qu'elles le soient. Les transferts continuent pendant ce temps. Si vous fermez Shellglow avant, la liste ne sera peut-être pas à jour au prochain démarrage.

#### Historique des transferts

Cliquez sur **Historique** au-dessus de la liste, ou sur **Historique des transferts** quand la liste est vide, pour voir les transferts terminés que Shellglow conserve : ce qui a été copié, d'où vers où, comment cela s'est terminé, la taille et la date. Tapez dans **Filtrer** pour en trouver un. **Effacer l'historique** les oublie tous, après confirmation. Cela ne supprime aucun fichier copié et n'arrête rien de ce qui est en cours, en attente ou interrompu. Le nombre de jours de conservation des transferts terminés se règle dans les [Paramètres](#settings-file-transfer).

Faire glisser des fichiers hors de Shellglow vers votre bureau n'est pas encore possible : utilisez plutôt **Copier** vers cet ordinateur.

@index: copier des fichiers; transfert; envoyer; télécharger; glisser-déposer; Remplacer; Ignorer; Garder les deux; liste des transferts; tout mettre en pause; tout arrêter; historique des transferts; effacer l'historique; transfert interrompu; reprendre; vérification

## Modifier des fichiers {#files-edit}

Pour modifier un fichier, double-cliquez dessus, ou choisissez-le et cliquez sur **Modifier** (le bouton en forme de crayon). Il s'ouvre dans un onglet à côté de vos terminaux, qu'il soit sur cet ordinateur ou sur un serveur.

L'onglet porte le nom du fichier, avec son hôte quand le fichier est sur un serveur, pour que deux fichiers du même nom sur des serveurs différents ne se confondent pas. Le même nom figure à droite de la barre d'outils du document. Un fichier déjà ouvert est affiché là où il est, et n'est pas ouvert deux fois. Un point devant le nom signale des modifications non enregistrées.

Un document est du texte brut. Vous pouvez taper, sélectionner, copier et coller, annuler et rétablir, rechercher (**Ctrl+F**), remplacer (**Ctrl+H**) et aller à une ligne (**Ctrl+G**). Sa barre d'outils propose les mêmes actions, et la ligne du bas indique où se trouve le curseur, l'encodage du fichier et ses fins de ligne. Shellglow conserve l'encodage et les fins de ligne du fichier : un enregistrement ne change donc que ce que vous avez changé.

Faites un clic droit sur un fichier pour les autres façons de l'ouvrir :

- **Modifier** : dans un onglet, pour le modifier.
- **Voir comme texte** : dans un onglet, en lecture seule.
- **Voir comme octets** : ce que contient le fichier, octet par octet, pour les fichiers qui ne sont pas du texte. Rien ne peut y être modifié.
- **Ouvrir dans un autre programme** : dans un programme de votre ordinateur (voir ci-dessous).

Un fichier qui ne ressemble pas à du texte le dit et propose **Afficher ses octets**. Ouvrir un fichier ne l'exécute jamais.

Pour commencer un document vide, ou pour ouvrir un fichier de cet ordinateur sans passer par la page **Fichiers**, ouvrez la palette de commandes et choisissez **Nouveau document** ou **Ouvrir un fichier à modifier**. En ligne de commande, **shellglow --edit** suivi d'un fichier l'ouvre de la même façon.

Si vous préférez qu'un double-clic ouvre les fichiers dans vos propres programmes, désactivez **Ouvrir les fichiers dans Shellglow** dans [Paramètres › Documents](#settings-documents). **shellglow --edit** ouvre alors lui aussi le fichier dans son programme.

#### Enregistrer

**Ctrl+S** enregistre le document là où se trouve son fichier : le fichier d'un serveur retourne sur son serveur. **Ctrl+Maj+S** l'enregistre sous un autre nom sur cet ordinateur, et l'onglet appartient alors à ce fichier. Un nouveau document demande où l'enregistrer la première fois. Un fichier ouvert pour être modifié dans un autre onglet ne peut pas être écrasé depuis celui-ci.

Si un enregistrement échoue, une ligne au-dessus du texte dit pourquoi et vos modifications restent dans l'onglet. Choisissez **Réessayer**, ou **Enregistrer sous** pour les garder sur cet ordinateur.

#### Quand le fichier a été modifié ailleurs

Avant d'enregistrer, Shellglow vérifie que le fichier est toujours celui qu'il a lu. S'il trouve une modification, il n'enregistre pas : une ligne au-dessus du texte le dit et propose :

- **Écraser** : enregistre votre texte par-dessus le fichier tel qu'il est maintenant.
- **Relire** : reprend le fichier tel qu'il est maintenant. Vos modifications ici sont perdues.
- **Comparer** : affiche le fichier tel qu'il est enregistré à côté de votre texte, dans un autre onglet, pour que vous puissiez regarder avant de choisir (voir [Comparaison de fichiers](#files-compare)).
- **Enregistrer sous** : garde votre texte dans un autre fichier sur cet ordinateur.

La croix ferme la ligne et laisse tout tel quel. Si le fichier n'existe plus, la ligne propose **Enregistrer** et **Enregistrer sous**.

Cette vérification peut manquer une modification. Et une modification faite ensuite par quelqu'un d'autre, pendant l'enregistrement de votre texte, peut être écrasée sans avertissement. Cela vaut pour tous les serveurs, y compris WebDAV, Azure Blob Storage et Google Cloud Storage.

#### Fermer avec des modifications non enregistrées

Fermer un onglet, une fenêtre ou Shellglow demande d'abord **Enregistrer les modifications de** suivi du document : **Enregistrer**, **Ne pas enregistrer** ou **Annuler**. Avec plusieurs documents, la question est posée une seule fois, pour tous : **Tout enregistrer**, **Ne pas enregistrer** ou **Annuler**. Si un enregistrement échoue, rien ne se ferme.

Le texte non enregistré n'existe que dans son onglet, jamais dans un fichier à lui : il ne peut donc pas être récupéré si Shellglow s'arrête de façon inattendue. Un espace de travail enregistré retient quels fichiers étaient ouverts, pas ce qui y a été tapé. Un fichier sur un hôte non enregistré (ouvert avec la connexion rapide) n'est pas retenu.

Tant que Shellglow est verrouillé, les documents sont masqués, et rien n'est ouvert, enregistré ni fermé. Quitter à ce moment-là fait perdre ce qui n'est pas enregistré : voir [L'écran de verrouillage](#vault-lock).

#### Ce que décide votre organisation

Ouvrir le fichier d'un serveur le lit, et l'enregistrer le renvoie. Là où votre organisation a désactivé les téléchargements, les envois ou la modification des fichiers sur les serveurs, le fichier n'est pas ouvert ou n'est pas enregistré, et un message le dit. Là où un registre des transferts est tenu, chaque lecture et chaque enregistrement du fichier d'un serveur y figure.

#### Ouvrir dans un autre programme

**Ouvrir dans un autre programme** récupère une copie du fichier d'un serveur et l'ouvre dans un programme de votre ordinateur. Chaque fois que vous l'y enregistrez, Shellglow renvoie vos modifications au serveur via la liste des transferts et indique **Vos modifications ont été envoyées à** suivi du fichier.

Les modifications en cours apparaissent dans le panneau **Modifications ouvertes** sur la page **Fichiers** et dans le volet de fichiers du terminal, avec l'hôte, le dossier et l'état de chaque fichier. Vous pouvez y rouvrir le fichier dans votre éditeur, renvoyer des modifications en attente ou en échec, enregistrer une copie sur cet ordinateur ou fermer la session de modification.

Si Shellglow constate que quelqu'un a modifié ou supprimé le fichier sur le serveur pendant que vous le modifiiez, il laisse le fichier du serveur tel quel. Choisissez **Résoudre…** pour décider de **Remplacer le fichier du serveur** (ou **Recréer sur le serveur**), **Conserver la version du serveur et recharger**, **Enregistrer comme nouveau fichier sur le serveur**, **Enregistrer une copie sur cet ordinateur** ou **Décider plus tard**. Ici aussi, la vérification peut manquer une modification, et une modification faite ensuite peut être écrasée sans avertissement.

La copie est supprimée lorsque vous fermez la session de modification. Si Shellglow est fermé alors que des modifications n'ont pas encore atteint le serveur, il demande confirmation avant de quitter ; les copies non envoyées restent dans le dossier **editing** du [dossier de données de Shellglow](#trouble-data) et réapparaissent dans **Modifications ouvertes** au démarrage suivant pour vous permettre de les rouvrir, les envoyer, enregistrer une copie ou les supprimer.

Quel programme l'ouvre :

- Les fichiers ordinaires s'ouvrent dans le programme que votre système utilise pour eux.
- Les scripts et autres fichiers qui s'exécuteraient à l'ouverture (comme .bat, .ps1, .sh ou les pages web) s'ouvrent plutôt dans un simple éditeur de texte : le Bloc-notes sous Windows.
- Les programmes ne sont jamais ouverts : Shellglow indique que le fichier est un programme, et qu'il n'est donc pas ouvert ici.

Les fichiers de cet ordinateur s'ouvrent directement, de la même façon.

@index: modifier un fichier; éditeur de texte; document; édition à distance; renvoyer au serveur; ouvrir un fichier; voir comme texte; voir comme octets; hexadécimal; hex; modifications non enregistrées; fichier modifié sur le serveur; écraser; relire; Bloc-notes; ouvrir dans un autre programme

## Comparaison de fichiers {#files-compare}

Shellglow affiche deux fichiers texte côte à côte dans un onglet, en marquant les lignes qui diffèrent. Les fichiers peuvent se trouver sur cet ordinateur, sur un serveur, ou l'un ici et l'autre sur un serveur. Comparer ne modifie aucun des deux fichiers.

- Deux fichiers du même dossier : choisissez-les tous les deux, faites un clic droit et choisissez **Comparer côte à côte**.
- Deux fichiers à des endroits différents : faites un clic droit sur le premier et choisissez **Choisir pour la comparaison**. Faites ensuite un clic droit sur l'autre, d'un côté ou de l'autre ou sur un autre hôte, et choisissez **Comparer avec** : le menu nomme le fichier choisi en premier.
- Sur la page **Outils**, [Comparer des fichiers](#tools-compare-files) a un bouton **Côte à côte** pour les deux fichiers de ses champs.
- En ligne de commande, **shellglow --compare-files** suivi de deux fichiers de cet ordinateur.
- Dans un document, **Comparer avec la version enregistrée**, dans la barre d'outils, affiche vos modifications à côté du fichier tel qu'il est enregistré.

Le premier fichier est à gauche et le second à droite, chacun sous son nom. La ligne au-dessus indique où se trouvent les deux.

- **F8** ou **Alt+Flèche bas** va à la modification suivante, **Maj+F8** ou **Alt+Flèche haut** à la précédente. Les boutons fléchés au-dessus des fichiers font de même, à côté de **Modification 2 sur 5** et du nombre de lignes ajoutées, supprimées et modifiées.
- **Ignorer les espaces**, **Ignorer la casse** et **Ignorer les fins de ligne** laissent ces différences de côté.
- **En une seule liste** affiche les deux fichiers dans une seule colonne ; **Côte à côte** les remet l'un à côté de l'autre.
- **Copier cette modification** et **Copier toute la comparaison** copient ce que vous voyez sous forme de texte.
- **Inverser les côtés** met le fichier de gauche à droite.
- **Relire les deux fichiers** compare les fichiers tels qu'ils sont maintenant.

Quand il n'y a rien à montrer, l'onglet indique **Aucune différence**. Un fichier qui n'est pas du texte, ou qui est trop volumineux, n'est pas comparé, et l'onglet dit lequel.

Comparer le fichier d'un serveur le lit : là où votre organisation a désactivé les téléchargements, il n'est pas comparé.

@index: comparer des fichiers; comparaison; côte à côte; diff; différences; modification suivante; modification précédente; inverser les côtés; comparer avec la version enregistrée; F8

## Permissions, renommage et suppression {#files-permissions}

Faites un clic droit sur un fichier ou un dossier pour ouvrir un menu : **Ouvrir**, **Modifier**, **Copier**, **Renommer**, **Permissions**, **Nouveau dossier** et **Supprimer**. Un fichier a aussi **Voir comme texte**, **Voir comme octets**, **Ouvrir dans un autre programme** et **Choisir pour la comparaison** (voir [Modifier des fichiers](#files-edit) et [Comparaison de fichiers](#files-compare)).

#### Permissions

La colonne **Permissions** indique qui peut lire, écrire et exécuter chaque fichier, comme sous Linux (par exemple **rw-r--r--**). Elle n'apparaît que sur les emplacements qui ont des permissions : les serveurs SFTP et FTP, et cet ordinateur sous Linux et macOS. S3, WebDAV, Azure et Google Cloud Storage n'en ont pas, les dossiers Windows non plus : la colonne et l'action **Permissions** n'y sont donc pas proposées.

Pour les changer, choisissez un ou plusieurs fichiers, faites un clic droit, choisissez **Permissions** et saisissez la nouvelle valeur sous forme de trois ou quatre chiffres de 0 à 7. La case commence avec les permissions actuelles des fichiers, quand ils ont tous les mêmes :

- **644** : le propriétaire peut lire et écrire ; tous les autres peuvent seulement lire.
- **755** : comme 644, et tout le monde peut aussi l'exécuter (ou ouvrir le dossier).
- **600** : seul le propriétaire peut le lire et l'écrire.

Seuls les fichiers choisis changent, pas le contenu d'un dossier, et rien d'autre ne change : ni le propriétaire, ni les dates. **Annuler** ne change rien. Votre organisation peut interdire de changer les permissions sur les serveurs.

#### Renommer et créer des dossiers

**Renommer** demande le nouveau nom. **Nouveau dossier** (aussi un bouton en bas de chaque côté) demande le nom du dossier à créer.

#### Supprimer

Choisissez les fichiers et cliquez sur **Supprimer** (le bouton en forme de corbeille), ou choisissez **Supprimer** dans le menu. Shellglow demande s'il faut les supprimer définitivement, car **Cette action est irréversible.** Les fichiers que le filtre ou le bouton en forme d'œil masque dans la liste ne sont pas choisis, ils ne sont donc pas supprimés. Quand un dossier est supprimé, tout ce qu'il contient l'est aussi, y compris les fichiers qui ne sont pas affichés.

@index: permissions; droits; chmod; 644; 755; renommer; nouveau dossier; supprimer des fichiers

## Fichiers cachés, filtres et tri {#files-hidden}

#### Fichiers cachés

Sous Linux et les systèmes semblables, les fichiers dont le nom commence par un point (comme **.bashrc**) sont cachés. Cliquez sur **Afficher les fichiers cachés** (le bouton en forme d'œil) pour les afficher ; ils apparaissent un peu estompés. Cliquez à nouveau pour les masquer. Chaque côté retient son propre choix. L'affichage des fichiers cachés au départ se règle dans les [Paramètres](#settings).

#### Filtrer

Saisissez une partie d'un nom dans la zone **Filtrer** pour n'afficher que les fichiers dont le nom la contient. Videz la zone pour tout revoir. Quand le filtre ou le bouton en forme d'œil masque un fichier choisi, ce fichier n'est plus choisi, même quand il s'affiche à nouveau.

#### Trier

Cliquez sur un en-tête de colonne, **Nom**, **Modifié** ou **Taille**, pour trier selon celui-ci. Cliquez à nouveau sur le même en-tête pour inverser l'ordre. Une flèche à côté de l'en-tête indique comment la liste est triée.

Dans une fenêtre étroite, les colonnes **Modifié** et **Permissions** sont omises pour laisser de la place aux noms.

@index: fichiers cachés; fichiers point; dotfiles; filtrer; trier; colonnes; afficher les fichiers cachés
