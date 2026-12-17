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

Vous pouvez aussi faire glisser des fichiers depuis votre ordinateur (depuis l'Explorateur Windows, par exemple) et les déposer sur la fenêtre : ils sont copiés du côté qui affiche un serveur. Si aucun côté n'en affiche, Shellglow vous dit d'ouvrir d'abord un serveur d'un côté.

#### La liste des transferts

Les transferts apparaissent dans une liste sous les deux côtés, chacun avec une barre de progression. Plusieurs fichiers sont copiés en même temps (quatre, sauf indication contraire dans vos paramètres), et les dates de modification sont conservées.

- **Pause** et **Reprendre** arrêtent et reprennent un transfert.
- **Réessayer** relance un transfert qui a échoué.
- **Arrêter** (la croix d'un transfert encore en cours) l'arrête. Il reste dans la liste.
- **Retirer de la liste** (la croix d'un transfert terminé) retire ce seul transfert, et aucun autre. S'il a échoué, le fichier à moitié copié qu'il a laissé est supprimé avec lui.
- **Effacer les terminés**, en haut de la liste, retire tous les transferts qui se sont bien terminés. Les transferts en échec et arrêtés restent, pour que vous puissiez encore les réessayer.

Retirer un transfert de la liste ne supprime jamais les fichiers qu'il a copiés.

Les transferts inachevés restent dans la liste quand vous fermez Shellglow. À l'ouverture suivante, ils sont en pause : cliquez sur **Reprendre** pour continuer. Avant de compléter un fichier à moitié copié, Shellglow vérifie que le fichier et le serveur sont toujours les mêmes. Sinon, il demande : **Recommencer** copie de nouveau le fichier depuis le début, **Ignorer** le laisse de côté.

Si les modifications de la liste ne peuvent pas être enregistrées, par exemple parce que le disque est plein, un avertissement reste affiché jusqu'à ce qu'elles le soient. Les transferts continuent pendant ce temps. Si vous fermez Shellglow avant, la liste ne sera peut-être pas à jour au prochain démarrage.

Quand un fichier du même nom existe déjà, Shellglow demande : **Remplacer**, **Garder les deux** (le nouveau devient `nom (1)`) ou **Ignorer**. Quand plusieurs fichiers sont copiés, **Tout remplacer** et **Tout ignorer** répondent aussi pour les autres.

Il demande aussi quand un dossier porte le nom d'un fichier déjà présent, ou l'inverse. Un dossier déjà présent n'est jamais remplacé par un fichier : choisissez **Garder les deux** ou **Ignorer**.

Faire glisser des fichiers hors de Shellglow vers votre bureau n'est pas encore possible : utilisez plutôt **Copier** vers cet ordinateur.

@index: copier des fichiers; transfert; envoyer; télécharger; glisser-déposer; Remplacer; Ignorer; liste des transferts

## Modifier des fichiers {#files-edit}

Pour modifier un fichier sur un serveur, double-cliquez dessus, ou choisissez-le et cliquez sur **Modifier** (le bouton en forme de crayon).

Shellglow récupère une copie et l'ouvre dans un programme de votre ordinateur. Chaque fois que vous l'y enregistrez, Shellglow renvoie vos modifications au serveur via la liste des transferts et indique **Vos modifications ont été envoyées à** suivi du fichier.

Les modifications en cours apparaissent dans le panneau **Modifications ouvertes** sur la page **Fichiers** et dans le volet de fichiers du terminal, avec l'hôte, le dossier et l'état de chaque fichier. Vous pouvez y rouvrir le fichier dans votre éditeur, renvoyer des modifications en attente ou en échec, enregistrer une copie sur cet ordinateur ou fermer la session de modification.

Si quelqu'un a modifié ou supprimé le fichier sur le serveur pendant que vous le modifiiez, votre enregistrement n'est pas envoyé, afin qu'aucune des deux versions ne soit perdue. Choisissez **Résoudre…** pour décider de **Remplacer le fichier du serveur** (ou **Recréer sur le serveur**), **Conserver la version du serveur et recharger**, **Enregistrer comme nouveau fichier sur le serveur**, **Enregistrer une copie sur cet ordinateur** ou **Décider plus tard**.

La copie est supprimée lorsque vous fermez la session de modification. Si Shellglow est fermé alors que des modifications n'ont pas encore atteint le serveur, il demande confirmation avant de quitter ; les copies non envoyées restent dans le dossier **editing** du [dossier de données de Shellglow](#trouble-data) et réapparaissent dans **Modifications ouvertes** au démarrage suivant pour vous permettre de les rouvrir, les envoyer, enregistrer une copie ou les supprimer.

#### Quel programme l'ouvre

- Les fichiers ordinaires s'ouvrent dans le programme que votre système utilise pour eux.
- Les scripts et autres fichiers qui s'exécuteraient à l'ouverture (comme .bat, .ps1, .sh ou les pages web) s'ouvrent plutôt dans un simple éditeur de texte : le Bloc-notes sous Windows.
- Les programmes ne sont jamais ouverts : Shellglow indique que le fichier est un programme, et qu'il n'est donc pas ouvert ici.

Les fichiers de cet ordinateur s'ouvrent directement, de la même façon.

@index: modifier un fichier; édition à distance; Bloc-notes; éditeur de texte; renvoyer au serveur; ouvrir un fichier

## Permissions, renommage et suppression {#files-permissions}

Faites un clic droit sur un fichier ou un dossier pour ouvrir un menu : **Ouvrir**, **Modifier**, **Copier**, **Renommer**, **Permissions**, **Nouveau dossier** et **Supprimer**.

#### Permissions

La colonne **Permissions** indique qui peut lire, écrire et exécuter chaque fichier, comme sous Linux (par exemple **rw-r--r--**). Pour les changer, choisissez le fichier, faites un clic droit, choisissez **Permissions** et saisissez la nouvelle valeur sous forme de trois chiffres :

- **644** : le propriétaire peut lire et écrire ; tous les autres peuvent seulement lire.
- **755** : comme 644, et tout le monde peut aussi l'exécuter (ou ouvrir le dossier).
- **600** : seul le propriétaire peut le lire et l'écrire.

#### Renommer et créer des dossiers

**Renommer** demande le nouveau nom. **Nouveau dossier** (aussi un bouton en bas de chaque côté) demande le nom du dossier à créer.

#### Supprimer

Choisissez les fichiers et cliquez sur **Supprimer** (le bouton en forme de corbeille), ou choisissez **Supprimer** dans le menu. Shellglow demande s'il faut les supprimer définitivement, car **Cette action est irréversible.**

@index: permissions; droits; chmod; 644; 755; renommer; nouveau dossier; supprimer des fichiers

## Fichiers cachés, filtres et tri {#files-hidden}

#### Fichiers cachés

Sous Linux et les systèmes semblables, les fichiers dont le nom commence par un point (comme **.bashrc**) sont cachés. Cliquez sur **Afficher les fichiers cachés** (le bouton en forme d'œil) pour les afficher ; ils apparaissent un peu estompés. Cliquez à nouveau pour les masquer. Chaque côté retient son propre choix. L'affichage des fichiers cachés au départ se règle dans les [Paramètres](#settings).

#### Filtrer

Saisissez une partie d'un nom dans la zone **Filtrer** pour n'afficher que les fichiers dont le nom la contient. Videz la zone pour tout revoir.

#### Trier

Cliquez sur un en-tête de colonne, **Nom**, **Modifié** ou **Taille**, pour trier selon celui-ci. Cliquez à nouveau sur le même en-tête pour inverser l'ordre. Une flèche à côté de l'en-tête indique comment la liste est triée.

Dans une fenêtre étroite, les colonnes **Modifié** et **Permissions** sont omises pour laisser de la place aux noms.

@index: fichiers cachés; fichiers point; dotfiles; filtrer; trier; colonnes; afficher les fichiers cachés
