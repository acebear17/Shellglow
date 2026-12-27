# Mises à jour {#updates}

Shellglow peut trouver, vérifier et installer de nouvelles versions de lui-même, à partir des publications du projet sur GitHub. Rien ne s'ouvre dans votre navigateur.

- Une fois par jour, environ vingt secondes après l'ouverture de Shellglow, il cherche une nouvelle version. Le démarrage ne l'attend jamais.
- Quand il y en a une, un bouton **Mettre à jour vers** avec le numéro de la nouvelle version apparaît dans la barre de titre.
- Les versions de test et les versions plus anciennes que la vôtre ne sont jamais proposées.

La seule chose envoyée est le nom et la version de Shellglow. Pour désactiver la vérification quotidienne, ouvrez **Paramètres**, **Mises à jour** et désactivez **Rechercher des mises à jour** ; Shellglow ne demande alors plus jamais rien à GitHub.

#### Vérifié avant d'être utilisé

Chaque publication est accompagnée d'une liste des sommes de contrôle de ses fichiers, signée par le projet. Shellglow ne garde un fichier téléchargé que s'il correspond à cette liste, et refuse une publication dont la signature n'est pas valide. Un téléchargement endommagé ou substitué n'est jamais installé. Une version de Shellglow qui ne peut pas vérifier la signature propose seulement le téléchargement, pour que vous l'installiez vous-même.

@index: mises à jour; nouvelle version; Rechercher des mises à jour; GitHub; publication; Mettre à jour vers

## Vérifier et installer {#updates-install}

Pour vérifier maintenant, ouvrez **Paramètres**, puis **À propos**, et appuyez sur **Rechercher des mises à jour**. **Vous avez la version la plus récente.** signifie qu'il n'y a rien de plus récent.

Quand une mise à jour est proposée, appuyez sur **Mettre à jour vers** (dans la barre de titre ou sur la page **À propos**). Une fenêtre affiche la version que vous avez, les nouveautés et le fichier qu'elle récupérerait. Choisissez :

- **Installer (ferme Shellglow)** : la télécharge, la vérifie et l'installe. Shellglow se ferme et se rouvre dans la nouvelle version.
- **Télécharger** : enregistre le fichier dans votre dossier Téléchargements, pour que vous l'installiez vous-même. **Afficher dans le dossier** l'ouvre.
- **Ignorer cette version** : cette version n'est plus proposée ; une version ultérieure le sera.
- **Me le rappeler plus tard** : redemande dans un jour.

Pendant l'opération, la fenêtre affiche **Téléchargement et vérification…** avec une barre de progression ; **Annuler** l'arrête.

#### Avec des sessions ouvertes

Si des sessions sont encore connectées, Shellglow ne les ferme pas sans demander. Il propose **Fermer les sessions et installer**, ou **Pas maintenant** pour continuer à travailler et installer plus tard. Si Shellglow est verrouillé, la mise à jour attend que vous le déverrouilliez.

#### Comment elle est installée

- Sous Windows, le programme d'installation Windows remplace Shellglow, puis le rouvre. Si Windows a besoin d'un redémarrage pour terminer, Shellglow le dit. Si la mise à jour a besoin d'une version de Visual C++ de Microsoft plus récente que celle de l'ordinateur, elle ne s'installe pas et vous gardez votre version. Shellglow le dit, et **Télécharger chez Microsoft** ouvre le téléchargement dans votre navigateur. Son installation demande un administrateur.
- Sous Debian, Ubuntu, Fedora, RHEL et openSUSE, le gestionnaire de paquets du système l'installe, après avoir demandé le mot de passe de votre système.
- Sous macOS, Shellglow ne peut pas se remplacer lui-même. **Télécharger** enregistre la nouvelle image disque une fois vérifiée ; quittez Shellglow, ouvrez l'image disque et faites glisser Shellglow sur **Applications**. macOS peut vous demander de l'autoriser à nouveau, et demande une fois votre mot de passe de session pour le coffre.
- Dans le Flatpak, Shellglow ne peut pas non plus se remplacer lui-même. **Télécharger** enregistre le nouveau paquet une fois vérifié ; installez-le avec **flatpak install --user** suivi du fichier, puis quittez Shellglow, aussi depuis la zone de notification s'il y reste, et rouvrez-le.
- Une copie qui n'a pas été installée par un programme d'installation (décompressée à la main, par exemple) ne peut pas se remplacer elle-même : téléchargez le fichier et mettez-la à jour de la façon dont vous l'avez installée.

Si l'installation échoue, vous gardez la version que vous aviez.

#### Installer pendant que Shellglow est ouvert

Si vous lancez vous-même un programme d'installation Windows (MSI) alors que Shellglow est ouvert, il demande s'il doit fermer Shellglow puis le rouvrir. Si des sessions, des transferts ou des serveurs sont encore en cours, Shellglow vous demande avant de se fermer. Si vous le laissez ouvert, Windows peut avoir besoin d'un redémarrage pour terminer.

@index: installer une mise à jour; Télécharger; Ignorer cette version; Me le rappeler plus tard; Fermer les sessions et installer; Pas maintenant

## Mises à jour gérées par votre organisation {#updates-managed}

Quand votre organisation gère Shellglow, c'est elle qui décide quand le mettre à jour, donc Shellglow ne se met pas à jour lui-même. La page **À propos** indique alors **Les mises à jour sont gérées par votre organisation**, et rien n'est vérifié ni téléchargé.

Cela arrive quand :

- une stratégie gérée de votre organisation désactive **Rechercher des mises à jour** (voir [Stratégies de l'organisation](#policies)), ou
- Shellglow a été installé pour tous les utilisateurs d'un ordinateur Windows.

Les autres stratégies, portant sur autre chose, laissent les mises à jour telles quelles. Adressez-vous à votre service d'assistance quand vous avez besoin d'une version plus récente.

@index: mises à jour gérées; Les mises à jour sont gérées par votre organisation; organisation; installation par ordinateur; installation pour tous les utilisateurs
