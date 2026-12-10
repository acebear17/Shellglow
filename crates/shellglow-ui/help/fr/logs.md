# Journaux de session {#logs}

Un journal de session est un fichier qui contient ce qui est apparu à l'écran dans un terminal : les réponses des commandes, les invites, les messages. Il est utile quand vous devez revoir ce qu'un serveur a dit, ou montrer à quelqu'un ce qui s'est passé.

Ce que vous tapez n'est jamais enregistré en tant que tel, donc les mots de passe que vous tapez à une invite ne se retrouvent pas dans le journal. Seul ce que le serveur renvoie à l'écran est conservé.

La page **Journaux**, intitulée **Journaux de session** en haut, liste chaque journal avec le nom de sa session et la date à laquelle elle a commencé, du plus récent au plus ancien. Cliquez sur un journal pour le lire dans le panneau de droite.

À partir de là, vous pouvez :

- enregistrer une session : voir [Enregistrer une session](#logs-record) ;
- rechercher dans tous les journaux à la fois : voir [Lire et rechercher](#logs-find) ;
- empêcher qu'un journal soit supprimé : voir [Conserver un journal définitivement](#logs-keep) ;
- supprimer des journaux, et choisir combien de temps ils sont conservés : voir [Supprimer des journaux](#logs-remove) et [Durée de conservation des journaux](#logs-retention).

@index: journaux de session; journaux; logs; sortie du terminal; enregistrement; page Journaux

## Enregistrer une session {#logs-record}

Il y a trois façons d'enregistrer la sortie d'un terminal.

- **Maintenant, pour un onglet.** Appuyez sur **Enregistrer la sortie** dans la barre au-dessus du terminal. Un message indique **Enregistrement de cette session**, et une petite marque rouge apparaît en haut à droite du terminal. Appuyez de nouveau sur le bouton pour arrêter : **Enregistrement arrêté**.
- **Toujours, pour un hôte.** Activez **Enregistrer la sortie** dans les paramètres de l'hôte. Chaque session avec cet hôte est enregistrée dès le début. Voir [Ajouter un hôte](#hosts-add).
- **Toujours, pour tous les terminaux.** Activez **Journaliser la sortie du terminal** dans [Paramètres](#settings).

Chaque enregistrement est un nouveau fichier, nommé d'après la date, l'heure et la session. Les journaux vont dans le dossier de données de Shellglow, sauf si vous en choisissez un autre dans **Dossier des journaux de terminal**. Avec **Horodatage dans les journaux de terminal** activé (il l'est au départ), chaque ligne commence par l'heure à laquelle elle est apparue.

Si l'espace des journaux est plein et que plus rien ne peut être supprimé, l'enregistrement s'arrête de lui-même. Voir [Durée de conservation des journaux](#logs-retention).

@index: enregistrer la sortie; démarrer l'enregistrement; journaliser la sortie du terminal; dossier des journaux; horodatage; marque rouge

## Lire et rechercher {#logs-find}

Cliquez sur un journal de la liste pour le lire à droite. Les couleurs et autres codes d'écran sont retirés, vous voyez donc du texte brut. Pour un journal très long, c'est la dernière partie qui est affichée, car c'est généralement ce que vous cherchez.

Pour rechercher, tapez dans **Rechercher dans tous les journaux** en haut de la page. À partir de deux lettres, Shellglow parcourt tous les journaux et affiche à droite chaque ligne correspondante sous la forme :

nom de la session, numéro de ligne : la ligne elle-même

La liste de gauche se réduit aux journaux qui contiennent votre texte. Les majuscules et minuscules n'ont pas d'importance. Jusqu'à 200 lignes correspondantes sont affichées ; tapez plus de mots pour affiner. Videz la zone de recherche pour revoir tous les journaux.

Vous pouvez aussi lire les fichiers de journal dans n'importe quel éditeur de texte : ce sont des fichiers texte ordinaires dans le dossier des journaux.

@index: rechercher dans les journaux; chercher dans les journaux; Rechercher dans tous les journaux; lire un journal; texte du journal

## Conserver un journal définitivement {#logs-keep}

Les journaux sont effacés au bout d'un certain temps (voir [Durée de conservation des journaux](#logs-retention)). Pour en garder un qui est important, appuyez sur **Conserver définitivement**, l'étoile à côté. L'étoile s'allume, et l'icône du journal dans la liste devient aussi une étoile.

Un journal marqué ainsi n'est jamais supprimé en raison de son âge, ni pour faire de la place quand l'espace des journaux est plein. Vous pouvez toujours le supprimer vous-même.

Appuyez de nouveau sur l'étoile pour retirer la marque. Il suit alors de nouveau les règles habituelles.

@index: conserver définitivement; marquer un journal; favori; étoile; protéger un journal

## Supprimer des journaux {#logs-remove}

Pour supprimer un journal, appuyez sur **Supprimer** à côté de lui. Shellglow demande **Supprimer … définitivement ?** avec le nom du journal, et vous rappelle que cette action est irréversible. Appuyez sur **Supprimer** pour confirmer : le fichier est supprimé du disque et le journal quitte la liste.

Votre organisation peut exiger que les journaux soient conservés pendant un nombre minimal de jours. Un journal plus récent que cela ne peut pas être supprimé, ni par vous ni par personne, et Shellglow le dit si vous essayez. Voir [Règles de votre organisation](#policies).

@index: supprimer un journal; effacer un journal; impossible de supprimer un journal; nombre minimal de jours

## Durée de conservation des journaux {#logs-retention}

Shellglow fait le ménage dans les journaux à chaque démarrage, selon ces paramètres de [Paramètres](#settings) :

- **Supprimer les journaux après (jours)** : les journaux plus anciens que cela sont supprimés. C'est 90 jours au départ ; 0 les garde pour toujours.
- **Conserver les journaux au moins (jours)** : les journaux plus récents que cela ne sont jamais supprimés, ni à la main, ni pour leur âge, ni pour faire de la place. C'est 0 au départ, ce qui signifie qu'ils peuvent être supprimés à tout moment.
- **Espace pour tous les journaux (Mo)** : l'espace que tous les journaux ensemble peuvent occuper. C'est 2048 Mo au départ ; 0 signifie sans limite.
- **Quand l'espace est plein** : **Supprimer les journaux les plus anciens** (le premier choix) fait de la place en retirant les plus anciens ; **Arrêter l'enregistrement** arrête plutôt l'enregistrement.

Certains journaux sont toujours épargnés :

- les journaux marqués **Conserver définitivement** ;
- le journal le plus récent de chaque hôte, qui n'est jamais supprimé pour son âge.

Si aucune place ne peut être libérée, l'enregistrement s'arrête jusqu'à ce que vous supprimiez des journaux ou que vous leur donniez plus d'espace.

@index: conservation; rétention; supprimer les journaux après; conserver les journaux au moins; espace des journaux; nettoyage des journaux; 90 jours
