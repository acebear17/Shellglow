# Paramètres {#settings}

Les paramètres sont l'endroit où vous décidez de l'apparence et du comportement de Shellglow. Ouvrez-les avec **Paramètres**, en bas de la barre à gauche, ou appuyez sur **Ctrl+,** (Ctrl et virgule).

La page a deux colonnes. À gauche se trouve la liste des pages de paramètres, en groupes ; à droite, les paramètres de la page choisie, un par ligne, sous une ligne qui indique à quoi sert la page. Chaque ligne affiche le nom du paramètre, une courte explication et sa commande : un interrupteur, une liste de choix, une zone de nombre avec de petites flèches, ou un champ de texte.

Les groupes et leurs pages, dans l'ordre :

- **Général** : **Interface**, **Terminal**, **Raccourcis clavier**, **Surlignage** et **Documents**.
- **Connexions** : **Hôtes**, **SSH**, **Bureaux à distance**, **Transfert de fichiers** et **Redirection de ports**.
- **Outils** : **Outils réseau**, **Serveurs locaux** et **Scripts**.
- **Données** : **Historique** et **Journaux de session**.
- **Sécurité** : **Coffre**, **Gestionnaires de mots de passe**, **Accès IA** et **Assistant IA**.
- **Application** : **Mises à jour** et **À propos**.

Les noms des groupes ne sont que des titres : **Tab** passe de page en page et les saute. Chaque page a sa propre page dans cette aide. Les extraits et les clés SSH n'ont pas de page de paramètres à eux : les extraits suivent les paramètres **Terminal**, et les clés sont conservées dans le coffre (voir [Clés](#keys)).

Certaines lignes n'apparaissent que lorsqu'elles ont un sens : **Quand la fenêtre est fermée** n'existe qu'avec une zone de notification, et **Quand l'espace est plein** ne s'affiche que tant que **Espace pour tous les journaux (Mo)** n'est pas à 0.

#### Comment les modifications s'appliquent

Il n'y a pas de bouton Enregistrer. Une modification est enregistrée dès que vous la faites.

- Les interrupteurs et les listes prennent effet immédiatement.
- Dans une zone de nombre, appuyez sur les flèches (ou sur les touches **Flèche haut** et **Flèche bas**) pour monter ou descendre d'un pas, ou tapez un nombre et appuyez sur **Entrée**. Les grands nombres changent par pas plus grands. Un nombre hors de la plage autorisée n'est pas accepté.
- Un champ de texte est enregistré quand vous appuyez sur **Entrée** ou passez à une autre commande. Lorsqu'un champ contient une liste, séparez les éléments par des virgules.
- Les modifications du terminal et des couleurs atteignent tout de suite les terminaux déjà ouverts. Les paramètres SSH sont utilisés à partir de la connexion suivante.

Si une valeur ne peut pas être utilisée, un court message en donne la raison et l'ancienne valeur reste.

#### Paramètres gérés par votre organisation

Votre organisation peut fixer des paramètres pour tout le monde au moyen de stratégies. Une ligne qu'elle a fixée affiche **Géré par votre organisation** avec un cadenas à la place de son explication, et sa commande est grisée et ne peut pas être modifiée. Une couleur d'accentuation qu'elle a fixée est la seule affichée. **À propos**, puis **Stratégies**, liste chaque valeur définie par une stratégie et sa provenance. Voir [Stratégies](#policies).

Les paramètres d'**Accès IA** fonctionnent autrement : une stratégie ne peut que les rendre plus stricts, vous pouvez donc toujours les modifier dans les limites qu'elle laisse.

#### Paramètres et hôtes

Beaucoup de paramètres SSH et de terminal sont le point de départ de chaque hôte. Un hôte peut faire un autre choix dans son propre éditeur (voir [Ajouter et modifier un hôte](#hosts-add)), par exemple pour autoriser d'anciens algorithmes pour un vieil équipement. Quand votre organisation gère un paramètre, sa valeur s'applique à tous les hôtes.

@index: paramètres; préférences; options; réglages; Ctrl+,; géré par votre organisation; paramètre verrouillé par une stratégie; enregistrer les paramètres

## Interface {#settings-interface}

L'apparence de la fenêtre.

- **Langue d'affichage** : la langue de la fenêtre. **Automatique** (par défaut) suit le système ; vous pouvez aussi choisir **Anglais (Royaume-Uni)**, **Portugais européen**, **Allemand**, **Français** ou **Espagnol**. Le changement se voit immédiatement.
- **Thème de couleurs** : les couleurs de la fenêtre. **Automatique** (par défaut) suit le mode clair ou sombre du système ; vous pouvez aussi choisir **Sombre**, **Clair** ou **Contraste élevé**.
- **Couleur d'accentuation** : la couleur des boutons, des sélections et des autres éléments mis en valeur. Choisissez l'une des couleurs, ou saisissez-en une au format **#RRGGBB**. La première, **Celle du thème**, est utilisée par défaut, de même qu'un champ vide. Une couleur difficile à lire est éclaircie ou assombrie. Elle ne peut pas être modifiée quand votre organisation en a choisi une.
- **Réduire les animations** : désactive les animations de l'interface. Désactivé par défaut. Si votre système demande moins de mouvement, Shellglow le fait de toute façon, et le paramètre l'indique : sous Windows quand **Effets d'animation** est désactivé, sous Linux quand votre bureau demande moins de mouvement ou a ses animations désactivées (GNOME, KDE Plasma et d'autres qui le disent aux programmes). Un changement dans votre système est remarqué quand vous revenez à Shellglow.
- **Réduire la transparence** : remplace les surfaces translucides par des surfaces opaques. Désactivé par défaut. Sous Windows, cela s'applique aussi tant que **Effets de transparence** est désactivé. Les bureaux Linux n'ont pas de réglage de ce genre que Shellglow puisse suivre.
- **Quand la fenêtre est fermée** (avec une zone de notification) : ce que fait le bouton de fermeture. La première fois que vous la fermez, Shellglow pose la question et retient votre réponse. **Demander** pose la question à chaque fois ; **Continuer dans la zone de notification** garde Shellglow dans la zone de notification, de sorte que les connexions, les redirections et les serveurs restent actifs ; **Quitter** ferme Shellglow. Sous macOS, la zone de notification est la barre des menus, et le choix s'y appelle **Continuer dans la barre des menus**.
- **Taille du texte** : la taille du texte de l'interface. **Petite** (100 %), **Moyenne** (110 %, par défaut), **Grande** (125 %) ou **Très grande** (150 %). Si votre organisation définit une autre taille, elle est affichée en pourcentage.

La taille du texte des terminaux se règle plutôt sur la page [Terminal](#settings-terminal).

@index: langue; thème; couleur d'accentuation; mode sombre; contraste élevé; animations; zone de notification; taille du texte

## Terminal {#settings-terminal}

L'apparence des terminaux et le comportement du copier-coller. Voir aussi [Terminaux](#terminal).

- **Police du terminal** : la police des terminaux. **JetBrains Mono** (par défaut), **Cascadia Mono**, **Fira Code**, **Hack** et **Source Code Pro** sont toujours fournies avec Shellglow ; la liste propose aussi des polices à chasse fixe connues installées sur cet ordinateur.
- **Taille de police du terminal** : en points, de 6 à 72. La valeur par défaut est 13. **Texte plus grand** et **Texte plus petit** (**Ctrl+=** et **Ctrl+-** sauf si vous les avez modifiés) la changent aussi.
- **Lignes d'historique de défilement** : le nombre de lignes que chaque terminal garde après qu'elles sont sorties par le haut. La valeur par défaut est 100000.
- **Mémoire de l'historique de défilement** : la mémoire que l'historique de tous les terminaux réunis peut occuper, en Mo, de 128 à 65536. La valeur par défaut est 1024. À l'approche de cette limite, Shellglow garde les lignes anciennes sous une forme compacte ; vous pouvez toujours les parcourir, y chercher et les copier. Les plus anciennes ne sont supprimées que si cela ne suffit pas, et le terminal l'indique quand vous remontez jusqu'à la plus ancienne ligne.
- **Forme du curseur** : **Bloc** (par défaut), **Barre** ou **Souligné**.
- **Curseur clignotant** : fait clignoter le curseur. Désactivé par défaut.
- **Jeu de couleurs du terminal** : **Automatique** (par défaut) suit le thème de l'interface ; la liste contient aussi des jeux intégrés comme Yard Night, Yard Day, Nord, Dracula et Solarized.
- **Copier à la sélection** : copie le texte dès que vous le sélectionnez. Désactivé par défaut.
- **Coller avec le clic droit** : un clic droit colle au lieu d'ouvrir le menu. Désactivé par défaut.
- **Avertir avant de coller plusieurs lignes** : demande confirmation avant de coller un texte de plus d'une ligne. Activé par défaut.
- **Avertir en cas de collage dangereux** : demande confirmation avant de coller un texte qui ressemble à une commande destructrice ou qui cache des caractères de contrôle. Activé par défaut.
- **Délai entre les lignes collées (ms)** : une pause après chaque ligne collée, pour les équipements série lents. La valeur par défaut est 0.
- **Collage encadré (bracketed paste)** : marque le texte collé pour que les programmes qui le comprennent ne l'exécutent pas comme s'il avait été tapé. Activé par défaut.
- **Délimiteurs de mots** : les caractères qui terminent un mot quand vous double-cliquez pour sélectionner. Par défaut : l'espace, la tabulation, les parenthèses et crochets, les guillemets, la virgule, le point-virgule et la barre verticale.
- **Afficher le texte en gras en couleurs vives** : désactivé par défaut.
- **Accès au presse-papiers par les programmes distants** : si les programmes d'un terminal peuvent mettre du texte dans votre presse-papiers. **Désactivé** ou **Copie seulement** (par défaut). Ils ne peuvent jamais le lire : **Copier et coller** agit comme **Copie seulement**. Les bureaux à distance ont leur propre réglage du presse-papiers.
- **Liens cliquables** : rend cliquables les liens de la sortie. Activé par défaut.
- **Marquer les onglets avec une nouvelle sortie** : place une marque sur les onglets en arrière-plan qui ont une nouvelle sortie. Activé par défaut.
- **Confirmer avant de fermer une session en cours** : demande confirmation avant de fermer un onglet ou un volet dont le terminal est encore connecté. Activé par défaut.

@index: police; taille de police; historique de défilement; curseur; jeu de couleurs; copier-coller; collage dangereux; presse-papiers

## Raccourcis clavier {#settings-keyboard-shortcuts}

Chaque action qu'une touche peut lancer, groupée par domaine (**Application**, **Hôtes**, **Onglets**, **Volets**, **Terminal**, **Fichiers**, **Assistant IA**, **Bureaux à distance**, **Documents** et **Fenêtre d'aide**), avec ses touches actuelles. La liste des touches se trouve dans [Raccourcis clavier](#shortcuts).

- **Rechercher une action ou des touches** : tapez une partie du nom d'une action, de ce qu'elle fait ou de ses touches, comme **Ctrl+Maj**.
- **Modifier** : une petite fenêtre demande les nouvelles touches. Appuyez dessus : elles s'affichent pendant que vous appuyez, et la ligne en dessous dit ce qu'elles signifient. **Enregistrer** les utilise. Si une autre action les a déjà, elle est nommée et le bouton indique **Remplacer**, ce qui laisse cette action sans touches ; **Annuler** garde tout comme avant. **Échap** annule aussi, et **Réessayer** attend d'autres touches. Rien ne change tant que vous n'enregistrez pas, et le clavier revient ensuite sur la ligne de l'action.
- **Supprimer** : l'action n'a plus de touches ; elle peut toujours être lancée depuis la [palette de commandes](#start-palette) ou son bouton.
- **Réinitialiser** : redonne à l'action ses touches par défaut. Si une autre action les a entre-temps, Shellglow demande confirmation avant de laisser celle-ci sans touches.
- **Tout réinitialiser** : après confirmation, chaque action retrouve ses touches par défaut.

Une ligne que vous avez modifiée indique **Modifié** et quelles sont ses touches par défaut. Seules vos modifications sont enregistrées, dans vos propres paramètres, de sorte que les nouvelles valeurs par défaut d'une version ultérieure atteignent quand même les actions que vous n'avez pas touchées. Les modifications que Shellglow ne peut pas utiliser (une action qui n'existe plus, des touches qu'il ne sait pas lire) sont ignorées et notées dans le journal.

Certaines touches ne peuvent pas être utilisées. Une touche qui tape un caractère, comme une lettre ou **Espace**, doit être accompagnée de **Ctrl** ou **Alt**. Les touches que le système ou le bureau prend en premier sont refusées, avec la raison : tout ce qui comporte la touche **Windows** ou **Super**, **Ctrl+Alt+Suppr**, **Impr. écran**, **Alt+Tab**, **Alt+F4**, **Alt+Espace** et **Alt+Échap** ; sous Windows, aussi **Ctrl+Échap** ; sous Linux, aussi **Ctrl+Alt+F1** à **F12**, **Ctrl+Alt+Retour arrière**, **Ctrl+Alt+L**, **Ctrl+Alt+T**, **Ctrl+Alt** avec une flèche, **Alt+F1**, **Alt+F2**, **Alt+F7**, **Alt+F8** et **Alt+F10**. Dans une liste enregistrée, une ligne qui donne à une action une touche qui tape un caractère à elle seule est ignorée et notée dans le journal. Sur un Mac, la liste de Linux s'applique, avec ⌘ à la place de Ctrl, et les touches avec Contrôle (⌃) ne peuvent pas encore être utilisées.

Sur les claviers où **AltGr** fonctionne comme **Ctrl+Alt**, une touche **Ctrl+Alt** qu'AltGr transforme en un autre caractère (comme **@**, **€** ou **{**) est vue comme ce caractère, donc un raccourci ne peut pas l'utiliser par sa lettre.

Les programmes d'un terminal utilisent eux-mêmes beaucoup de touches (**Ctrl+A**, **Ctrl+R** ou **Alt+B** d'un shell, **F2** à **F12** d'un éditeur, les flèches). Quand vous en attribuez une à une action, la fenêtre vous avertit que le terminal ne la recevra plus. Ces touches restent au terminal tant qu'il a le clavier, sauf si vous les avez vous-même attribuées à une action : **Ctrl+K** ouvre la palette de commandes de partout ailleurs, mais dans un terminal elle va au shell tant que vous ne l'avez pas enregistrée pour la palette.

Les touches de l'**Assistant IA** (accepter une suggestion ou un mot, fermer une remarque) n'agissent que lorsqu'une suggestion ou une remarque est affichée. Quand votre organisation définit des touches, leurs lignes indiquent **Géré par votre organisation** et ne peuvent pas être modifiées ; quand elle gère toute la liste, la page le dit.

@index: raccourcis clavier; modifier un raccourci; réattribuer des touches; réinitialiser les raccourcis; supprimer un raccourci; touches réservées; conflit de touches

## Surlignage {#settings-highlighting}

Les mots que les terminaux colorent. Seul l'affichage change : ce que vous copiez, cherchez ou enregistrez reste exactement tel que le programme l'a écrit, et les programmes en plein écran gardent leurs couleurs. Voir aussi [Terminaux](#terminal).

- **Surligner les mots-clés** : active ou désactive le surlignage. Activé par défaut. Désactivé, un hôte ou une session qui a son propre profil l'utilise toujours : choisissez-y **Aucun** pour ne rien colorer.
- **Profil des terminaux** : les règles que les terminaux utilisent. Par défaut, **Standard**.

Un profil est une liste de règles. Shellglow en fournit pour les shells, les journaux, SQL et de nombreux systèmes et outils, comme Cisco IOS, MikroTik RouterOS, Proxmox, Docker, Kubernetes et Terraform.

#### Quel profil utilise un terminal

1. Celui choisi pour cette session : faites un clic droit dans le terminal (Ctrl+clic droit tant que **Coller avec le clic droit** est activé) et choisissez **Surlignage…**. Il dure jusqu'à la fermeture de la session.
2. Celui choisi pour son hôte, dans l'éditeur de l'hôte, sous **Terminal**.
3. Celui de **Profil des terminaux**, tant que **Surligner les mots-clés** est activé.

Si votre organisation définit le profil, tous les terminaux utilisent celui-là.

#### Adapter un profil

- **Profil à voir ou à modifier** montre les règles d'un profil. Vos modifications sont gardées au fur et à mesure, et les terminaux ouverts les suivent.
- **Nouveau** commence un profil vide ; **Dupliquer** part de celui qui est affiché.
- Vous pouvez aussi modifier les profils fournis avec Shellglow. **Rétablir les valeurs par défaut** ramène leurs propres règles.
- **Supprimer** retire un de vos profils. Les terminaux qui l'utilisaient passent au choix suivant de la liste ci-dessus.

#### Règles

Quand deux règles correspondent au même texte, celle du haut le colore : utilisez les flèches pour déplacer une règle. L'interrupteur désactive une règle sans la perdre. Cliquez sur le crayon pour la modifier :

- **Rechercher** : ce qu'il faut trouver. Une **Expression régulière** le décrit ; **Texte exact** trouve les caractères tels que vous les saisissez. Si le motif ne peut pas être utilisé, la raison s'affiche dessous, et les autres règles continuent de fonctionner.
- **Groupe à colorer** : ne colore que cette partie d'une expression régulière. Dans **user=(\w+)**, le groupe 1 est le nom seul. Vide, tout est coloré.
- **Mots entiers seulement** et **Respecter la casse** restreignent ce qui est trouvé.
- **Couleur du texte** et **Arrière-plan** : une des seize couleurs du jeu de couleurs du terminal, un nombre jusqu'à 255, ou une couleur exacte comme #ff8800.
- **Garder les couleurs des programmes** : le texte qu'un programme a coloré lui-même reste tel quel.

L'**Aperçu** montre les règles à l'œuvre, dessinées comme dans un terminal. Collez votre propre texte dans la zone au-dessus pour les essayer.

#### Partager des profils

**Exporter** enregistre le profil affiché dans un fichier. **Importer** en lit un et montre son contenu avant tout changement : là où vous avez déjà un profil de ce nom, choisissez **Remplacer**, **Garder les deux** ou **Ignorer**. Ces fichiers ne contiennent que des règles, jamais rien qui s'exécute.

@index: surlignage; surligner les mots-clés; profils; règles; expression régulière; couleurs dans la sortie; importer des profils; exporter des profils

## Documents {#settings-documents}

Les fichiers ouverts dans un onglet : où ils s'ouvrent, renvoi à la ligne, numéros de ligne et indentation. Voir [Modifier des fichiers](#files-edit).

- **Ouvrir les fichiers dans Shellglow** : un fichier sur lequel vous double-cliquez sur la page **Fichiers** s'ouvre dans un onglet de Shellglow. Activé par défaut. Désactivé, il s'ouvre dans le programme que votre système utilise pour lui. **Modifier** et **Ouvrir dans un autre programme** restent dans le menu du fichier dans les deux cas.
- **Renvoyer les longues lignes** : renvoie à la ligne les lignes plus larges que le volet à l'ouverture d'un document. Désactivé par défaut. Chaque document peut être réglé depuis sa barre d'outils, ou avec **Alt+Z**.
- **Afficher les numéros de ligne** : numérote les lignes d'un document. Activé par défaut. Les documents ouverts suivent aussitôt.
- **Largeur de tabulation** : nombre de colonnes qu'occupe une tabulation dans un document, de 1 à 16. Par défaut, 4.
- **Indenter avec des espaces** : la touche **Tab** ajoute des espaces dans un nouveau document. Activé par défaut. Désactivé, elle ajoute une tabulation. Un fichier qui a déjà sa propre indentation la conserve.

Hormis les numéros de ligne, un changement s'applique aux documents que vous ouvrez ensuite.

Les touches qu'utilisent les documents se trouvent dans [Raccourcis clavier](#settings-keyboard-shortcuts), sous **Documents**.

@index: documents; éditeur de texte; renvoi à la ligne; retour à la ligne automatique; numéros de ligne; largeur de tabulation; indentation; espaces ou tabulations; ouvrir les fichiers dans Shellglow

## Hôtes {#settings-hosts}

- **Indiquer les hôtes hors ligne** : de temps en temps, Shellglow ouvre une connexion vers le port de chaque hôte enregistré pour voir s'il répond, sans s'identifier, et grise les hôtes qui continuent de ne pas répondre. Activé par défaut. Voir [Hôtes hors ligne](#hosts-offline).
- **Importer des hôtes** : choisissez **Importer** pour faire venir des hôtes d'un autre programme ou d'un fichier. Voir [Importer et exporter](#hosts-import).
- **Exporter les hôtes** : choisissez **Exporter** pour enregistrer vos hôtes et groupes dans un fichier, sans l'endroit où leurs mots de passe sont conservés.

@index: hôtes hors ligne; joignabilité; vérification des hôtes; importer des hôtes; exporter des hôtes

## SSH {#settings-ssh}

La façon dont les connexions SSH sont établies. La plupart de ces paramètres sont le point de départ de chaque hôte, et un hôte peut faire un autre choix dans son éditeur. Ils sont utilisés à partir de la connexion suivante.

- **Intervalle de maintien de connexion (secondes)** : la fréquence à laquelle un petit message vérifie que le serveur est toujours là. La valeur par défaut est 60 ; 0 le désactive.
- **Se reconnecter automatiquement** : se reconnecte quand une connexion tombe. Activé par défaut.
- **Attente maximale entre les reconnexions (secondes)** : les attentes s'allongent après chaque essai échoué, jusqu'à cette valeur. La valeur par défaut est 60.
- **Échange de clés post-quantique** : préfère un échange de clés qui résiste aux futurs ordinateurs quantiques. Activé par défaut.
- **Autoriser les anciens algorithmes** : propose des algorithmes anciens et plus faibles. Désactivé par défaut. Pour un seul vieil équipement, activez plutôt **Autoriser les anciens algorithmes** dans l'éditeur de cet hôte.
- **Clés d'hôte inconnues** : que faire d'un serveur jamais vu auparavant. **Demander à chaque fois** (par défaut), **Faire confiance aux nouveaux serveurs** ou **Serveurs connus uniquement**. Une clé modifiée n'est jamais acceptée sans demander (voir [La clé du serveur a changé](#trouble-host-key)).
- **Agent SSH** : **Agent du système** (par défaut) utilise l'agent SSH de votre système pour les clés ; **Désactivé** ne l'utilise pas.
- **Transférer l'agent SSH** : permet à l'hôte distant d'utiliser les clés de votre agent local. Désactivé par défaut.
- **Transfert X11** : affiche les programmes graphiques distants sur un serveur X installé sur cet ordinateur. Désactivé par défaut.
- **Transfert X11 non fiable** : le serveur X limite les programmes transférés, qui ne peuvent alors pas lire les autres fenêtres, les frappes ni le presse-papiers de vos autres programmes (fiables) sur cet ordinateur, mais les programmes transférés non fiables peuvent toujours se voir entre eux ; certains programmes ne fonctionnent plus. Il faut le programme xauth et un serveur X avec l'extension SECURITY (sous Windows, xauth est cherché dans les dossiers par défaut de VcXsrv et de Xming sous Program Files et dans le PATH ; pour une autre installation, ajoutez au PATH le dossier contenant xauth). Si la mise en place est impossible sur cet ordinateur, rien n'est transféré et un message dit pourquoi. Le refus d'un serveur est signalé lui aussi. Sans effet si le **Transfert X11** n'est pas aussi activé (pour un hôte, **Transférer X11**). Désactivé par défaut ; un hôte peut l'activer pour lui avec **Transfert X11 non fiable** dans son éditeur.
- **Compression** : compresse le trafic, ce qui aide sur les liaisons lentes. Désactivé par défaut.
- **Surveillance à distance** : affiche l'utilisation du processeur, de la mémoire, du disque et du réseau de l'hôte connecté. Activé par défaut.
- **Intervalle de surveillance (secondes)** : laissés tels quels, les chiffres se rafraîchissent un peu plus d'une fois par seconde ; dès que vous indiquez un nombre, ils se rafraîchissent toutes les tant de secondes.

@index: SSH; maintien de connexion; keep-alive; reconnexion; post-quantique; anciens algorithmes; clés d'hôte; agent SSH; X11; compression

## Bureaux à distance {#settings-remote-desktops}

La façon dont les hôtes RDP et VNC sont ouverts et affichés. La plupart de ces paramètres sont le point de départ de chaque hôte, et un hôte peut faire un autre choix dans son éditeur. Ils sont utilisés à partir de la connexion suivante. Voir aussi [Bureaux à distance](#hosts-desktops).

- **Ouvrir RDP et VNC dans** : **Dans un onglet Shellglow** (par défaut) utilise le client de Shellglow ; **Le programme du système** lance Connexion Bureau à distance, FreeRDP ou une visionneuse VNC installée sur cet ordinateur.
- **Exiger le chiffrement** : refuse un bureau à distance qui n'est ni chiffré ni atteint par SSH. RDP est toujours chiffré ; il s'agit donc de VNC. Désactivé par défaut : un écran VNC non chiffré n'est affiché qu'après confirmation d'un avertissement, mais Shellglow s'est déjà connecté à ce moment-là, si bien que, quand le serveur demande un mot de passe, quelqu'un sur le réseau pourrait le retrouver.
- **Exiger l'authentification avant la session (NLA)** : refuse les serveurs RDP qui n'authentifient que sur leur propre écran, une fois la session commencée. Désactivé par défaut.
- **Uniquement les certificats auxquels cet ordinateur fait confiance** : refuse un serveur RDP dont le certificat n'est pas approuvé par le système, au lieu de demander s'il faut l'accepter. Désactivé par défaut. Un certificat modifié n'est jamais accepté sans demander.
- **Presse-papiers avec les bureaux à distance** : dans quel sens le texte copié peut aller. **Désactivé** (par défaut), **Vers l'ordinateur distant**, **Depuis l'ordinateur distant** ou **Dans les deux sens**. Seul du texte est partagé, jamais de fichiers ni d'images.
- **Afficher l'écran distant** : ce qui se passe quand l'écran distant n'a pas la taille de son volet. **Ajuster au volet** (par défaut), **Taille réelle** ou **Étirer pour remplir**.
- **Taille de l'écran distant** : `window` (par défaut) donne à l'écran distant la taille de son volet et la suit ; ou une taille fixe, comme `1920x1080`.
- **Reconnecter automatiquement les bureaux à distance** : se reconnecte quand la connexion tombe, en attendant plus longtemps après chaque essai. Activé par défaut.
- **Délai de connexion aux bureaux à distance** : combien de secondes chaque étape de la connexion peut durer. La valeur par défaut est 20.
- **Demander avant de fermer un bureau connecté** : demande avant de fermer un onglet ou un volet contenant un bureau à distance connecté. Activé par défaut.
- **Garder la touche Windows sur cet ordinateur** : la touche Windows (ou Super) agit sur cet ordinateur au lieu d'être envoyée au bureau à distance. Désactivé par défaut. Sous macOS, ⌘ est envoyé comme touche Windows et Control comme Ctrl.
- **Couleurs RDP** : **32 bits** (par défaut), **24 bits** ou **16 bits**. Moins de couleurs sollicitent moins le réseau.
- **Qualité RDP** : **Meilleure**, **Équilibrée** (par défaut) ou **Faible débit**, qui demande au serveur de laisser de côté le fond d'écran, les animations et le lissage des polices.
- **Couleurs VNC** : **Millions de couleurs** (par défaut), **Milliers de couleurs** ou **256 couleurs**.
- **Encodage VNC** : l'encodage d'image demandé en premier. **Automatique** (par défaut) préfère la meilleure compression ; **Raw** est celui qui demande le moins de travail sur un réseau local rapide.

@index: bureaux à distance; RDP; VNC; NLA; certificat; presse-papiers; taille de l'écran distant; mise à l'échelle; touche Windows

## Transfert de fichiers {#settings-file-transfer}

Le comportement du navigateur de fichiers et des transferts. Voir aussi [Fichiers](#files).

- **Transferts simultanés** : combien de fichiers sont envoyés en même temps, de 1 à 32. La valeur par défaut est 4.
- **Conserver les dates des fichiers** : conserve les dates de modification des fichiers transférés. Activé par défaut.
- **Confirmer avant d'écraser** : demande confirmation avant de remplacer un fichier qui existe déjà. Activé par défaut.
- **Afficher les fichiers cachés** : affiche les fichiers cachés dans le navigateur de fichiers. Désactivé par défaut.
- **Suivre le dossier du terminal** : amène le navigateur de fichiers dans le dossier où se trouve le terminal. Activé par défaut.
- **Conserver les transferts entre les redémarrages** : conserve les transferts inachevés pour qu'ils puissent reprendre au prochain démarrage de Shellglow. Activé par défaut. Les mots de passe ne sont jamais conservés.
- **Jours de conservation de l'historique des transferts** : combien de temps les transferts terminés restent dans l'[historique des transferts](#files-transfers), de 0 à 3650. La valeur par défaut est 30 ; 0 n'en garde aucun.
- **Transferts simultanés par serveur** : combien de fichiers sont envoyés en même temps avec un même serveur. 0, la valeur par défaut, signifie que seul **Transferts simultanés** les limite.
- **Limite de vitesse pour tous les transferts**, **des envois**, **des téléchargements** et **par serveur**, en Kio par seconde : le maximum que ces transferts peuvent utiliser ensemble. 0, la valeur par défaut, signifie aucune limite.
- **Vérifier les fichiers copiés** : comment chaque fichier copié est vérifié. **Seulement sur demande** ne vérifie rien de lui-même. **Quand le serveur le permet** relit chaque copie et la compare quand l'emplacement le peut. **Toujours** le fait pour chaque fichier, et un fichier qui ne peut pas être vérifié compte comme un échec.
- **Nouvelles tentatives automatiques** : combien de fois un transfert qui a échoué à cause de la connexion est réessayé tout seul, en attendant plus longtemps à chaque fois, de 0 à 20. La valeur par défaut est 3.

Les changements s'appliquent tout de suite à ce qui attend et à ce qui est en cours : les limites dès le morceau suivant, la vérification dès le fichier suivant et les nouvelles tentatives dès l'échec suivant. Un transfert qui copie déjà un fichier termine ce fichier comme il l'a commencé. Une valeur fixée par votre organisation est affichée verrouillée.

@index: transfert de fichiers; transferts simultanés; écraser; fichiers cachés; SFTP; conserver les transferts; historique des transferts; limite de vitesse; bande passante; vérification; nouvelles tentatives

## Redirection de ports {#settings-port-forwarding}

Voir aussi [Redirection de ports](#forwards).

- **Autoriser les redirections accessibles depuis le réseau** : permet à un port redirigé d'écouter sur une adresse que d'autres ordinateurs peuvent atteindre. Désactivé par défaut, de sorte que les redirections n'écoutent que sur l'adresse propre de cet ordinateur.
- **Démarrer automatiquement les redirections enregistrées** : démarre les redirections enregistrées marquées pour démarrer avec Shellglow. Activé par défaut.

@index: redirection de ports; tunnels; adresse d'écoute; démarrer les redirections automatiquement

## Outils réseau {#settings-network-tools}

Les outils réseau qui peuvent être utilisés. Voir aussi [Outils réseau](#tools).

- **Autoriser le scanner de ports** : permet de rechercher les ports ouverts d'un hôte. Activé par défaut.
- **Autoriser le scanner de réseau** : permet de rechercher les hôtes d'un réseau. Activé par défaut.
- **Autoriser Wake-on-LAN** : permet d'envoyer des paquets Wake-on-LAN. Activé par défaut.

@index: outils réseau; scanner de ports; scan de ports; scanner de réseau; scan du réseau; Wake-on-LAN

## Serveurs locaux {#settings-local-servers}

De petits serveurs qui font de cet ordinateur un serveur. Rien ne fonctionne tant que vous ne le démarrez pas sur la page **Serveurs locaux**. Voir aussi [Serveurs locaux](#servers).

- **Activer les serveurs locaux** : autorise les serveurs locaux tout court. Désactivé par défaut.
- **Autoriser les autres ordinateurs à se connecter** : désactivé (par défaut), seuls les programmes de cet ordinateur peuvent atteindre vos serveurs. Le désactiver arrête les serveurs qui écoutaient pour d'autres ordinateurs.

Ensuite, un interrupteur par serveur, tous désactivés par défaut. Un serveur ne peut être démarré que si **Activer les serveurs locaux** et son propre interrupteur sont tous deux activés ; en activer un depuis la page **Serveurs locaux** active les deux.

- **Activer le serveur HTTP** : partage un dossier sous forme de page web.
- **Activer le serveur TFTP** : envoie des fichiers aux équipements réseau.
- **Activer le serveur FTP** : partage un dossier par FTP.
- **Activer le serveur SSH** : partage un dossier par SFTP.
- **Activer le serveur Telnet** : ouvre un terminal sur cet ordinateur, sans chiffrement.
- **Activer le planificateur** : exécute des commandes à des heures fixées.
- **Activer le serveur DHCP** : attribue des adresses aux équipements de votre réseau.
- **Activer le serveur DNS** : répond aux noms à partir d'une liste.
- **Activer le serveur de test de débit** : un autre Shellglow peut mesurer le réseau avec lui.
- **Activer le serveur NTP** : donne l'heure de cet ordinateur aux équipements.
- **Activer le serveur syslog** : les équipements lui envoient leurs lignes de journal, qui sont conservées dans un fichier.

@index: serveurs locaux; serveur HTTP; serveur FTP; TFTP; DHCP; DNS; NTP; syslog

## Scripts {#settings-scripting}

La façon dont les scripts Lua s'exécutent, et ce qui est conservé de leurs exécutions. Les quatre limites partent du maximum que Shellglow autorise : vous pouvez les baisser, pas les augmenter. Voir aussi [Scripts](#scripts).

- **Autoriser les approbations durables** : vous permet d'approuver définitivement une version précise d'un script, avec **Toujours autoriser cette version**. Désactivé, chaque exécution qui a besoin d'une permission pose la question. Activé par défaut.
- **Exécuter les scripts dans un processus séparé** : là où Shellglow a son processus de scripts (installé à côté de lui), chaque script s'exécute déjà dans son propre processus, isolé par le système, que Shellglow peut arrêter à tout moment ; là où le système ne peut pas l'isoler, les scripts ne s'exécutent pas. Activé, les scripts ne s'exécutent pas là où ce processus manque ; désactivé, vos propres scripts et ceux fournis avec Shellglow s'exécutent alors dans Shellglow lui-même. Les scripts que vous avez importés ne s'exécutent que dans ce processus. Désactivé par défaut.
- **Durée maximale d'exécution d'un script** : combien de temps un script peut s'exécuter, en secondes, avant d'être arrêté. La valeur par défaut est 600, soit dix minutes.
- **Mémoire maximale pour un script** : la quantité de mémoire qu'un script peut utiliser, en mégaoctets. La valeur par défaut est 64.
- **Nombre maximal d'hôtes pour un script** : combien d'hôtes une exécution peut atteindre. La valeur par défaut est 100.
- **Sortie maximale d'un script** : ce qu'un script peut écrire dans sa sortie, en kilooctets, avant d'être arrêté. La valeur par défaut est 1024.
- **Conserver l'historique des scripts** : nombre de jours pendant lesquels la liste des exécutions terminées est conservée sur cet ordinateur. Elle indique quand chaque script s'est exécuté et comment il s'est terminé, jamais sa sortie. La valeur par défaut est 30 ; 0 n'en garde aucune.

@index: paramètres des scripts; approbations durables; processus séparé; limites des scripts; durée maximale d'exécution d'un script; mémoire d'un script; historique des scripts

## Historique {#settings-history}

- **Conserver l'historique des connexions et des commandes** : conserve un historique local de vos connexions et des commandes que vous tapez, que Shellglow utilise pour vous les suggérer à nouveau. Activé par défaut. L'historique ne quitte jamais cet ordinateur.
- **Effacer l'historique** : choisissez **Effacer** pour oublier les sessions que vous avez ouvertes et les commandes que vous avez tapées.

@index: historique; historique des commandes; historique des connexions

## Journaux de session {#settings-logs}

Ce que Shellglow note de vos sessions, et combien de temps il le garde. Voir aussi [Journaux](#logs).

- **Journaliser la sortie du terminal** : enregistre la sortie de chaque terminal dans un fichier. Désactivé par défaut ; vous pouvez toujours enregistrer un terminal à la fois.
- **Dossier des journaux de terminal** : l'endroit où vont ces fichiers. Vide (par défaut), le dossier des journaux dans le dossier de données de Shellglow est utilisé.
- **Horodatage dans les journaux de terminal** : ajoute l'heure à chaque ligne journalisée. Activé par défaut.
- **Conserver les journaux de session** : conserve une liste locale des sessions que vous avez ouvertes. Activé par défaut.
- **Supprimer les journaux après (jours)** : les journaux plus anciens que cela sont supprimés. La valeur par défaut est 90 ; 0 les garde pour toujours.
- **Conserver les journaux au moins (jours)** : les journaux plus récents que cela ne peuvent pas du tout être supprimés. La valeur par défaut est 0, ce qui permet de les supprimer à tout moment. Elle ne peut pas être plus longue que **Supprimer les journaux après (jours)**.
- **Espace pour tous les journaux (Mo)** : l'espace que tous les journaux ensemble peuvent occuper. La valeur par défaut est 2048 ; 0 signifie sans limite.
- **Quand l'espace est plein** : **Supprimer les journaux les plus anciens** (par défaut) ou **Arrêter l'enregistrement**. Les journaux plus récents que la durée de conservation, et ceux marqués, ne sont jamais supprimés pour faire de la place.

@index: journaliser la sortie du terminal; dossier des journaux; horodatage; conserver les journaux; supprimer les journaux; espace des journaux

## Coffre {#settings-vault}

Le coffre conserve vos mots de passe et vos clés sur cet ordinateur, chiffrés. Voir aussi [Le coffre](#vault).

La page commence par les lignes propres au coffre, qui dépendent de son état :

- **Mot de passe principal**, avec **Modifier** : le mot de passe qui ouvre le coffre.
- **Code de récupération**, avec **Nouveau code** : crée un nouveau code de récupération ; l'ancien cesse de fonctionner. Affiché seulement si votre organisation autorise les codes de récupération.
- **PIN**, avec **Activer**, ou **Modifier** et **Désactiver le PIN** : un PIN court, d'au moins 4 caractères, qui déverrouille Shellglow à la place du mot de passe principal. Le PIN lui-même n'est jamais enregistré. Voir [PIN](#vault-pin).
- **Pas encore de coffre**, avec **Configurer** : affiché quand il n'y a pas de coffre ; vous choisissez un mot de passe principal.
- Quand le coffre ne peut pas être utilisé ici (il appartient à un autre compte, son fichier ne peut pas être lu, ou il n'est pas lié à votre compte), une ligne le dit, avec **Choisir** pour en créer un nouveau ou le récupérer avec son code de récupération. Voir [Récupération](#vault-recovery).

Tant que Shellglow est verrouillé, ces lignes ne sont pas affichées. Viennent ensuite les paramètres :

- **Verrouiller le coffre après (minutes)** : verrouille après ce délai sans utilisation. La valeur par défaut est 15. 0, ou taper **Jamais**, signifie qu'il ne se verrouille jamais de lui-même.
- **Redemander le mot de passe principal après (heures)** : passé ce délai depuis la saisie du mot de passe principal, seul le mot de passe principal déverrouille. La valeur par défaut est 12. **Sans expiration** garde le PIN valable et grise les heures.
- **Demander le mot de passe principal à la première ouverture de Shellglow** : activé au départ. Désactivé, le PIN ouvre aussi Shellglow au démarrage.
- **Garder les mots de passe des gestionnaires de mots de passe** : le nombre de secondes pendant lesquelles un mot de passe lu dans un gestionnaire de mots de passe reste en mémoire, pour ne pas être redemandé. La valeur par défaut est 0, qui le demande à chaque fois. Il est effacé quand Shellglow se verrouille ou se ferme.
- **Enregistrer les mots de passe** : si les mots de passe que vous tapez en vous connectant sont enregistrés dans le coffre. **Demander à chaque fois** (par défaut), **Toujours** ou **Jamais**.

@index: coffre; mot de passe principal; code de récupération; PIN; verrouillage automatique; enregistrer les mots de passe

## Gestionnaires de mots de passe {#settings-password-managers}

Shellglow peut vous identifier sur vos hôtes avec les identifiants conservés dans vos gestionnaires de mots de passe : les identifiants correspondants sont proposés quand vous vous connectez, et un hôte peut être lié à l'un d'eux. Les mots de passe ne sont lus que lorsqu'il le faut et ne sont jamais affichés. Voir [Gestionnaires de mots de passe](#managers).

La page a une ligne par gestionnaire de mots de passe, chacune avec un interrupteur : **1Password**, **Proton Pass**, **Passbolt** et **Bitwarden**. Sous le nom, la ligne indique son état, par exemple :

- **Nécessite son programme en ligne de commande** : 1Password a besoin de **op**, Proton Pass de **pass-cli** et Bitwarden de **bw**. Passbolt n'a besoin d'aucun programme.
- **Non installé** : le programme est introuvable sur cet ordinateur.
- **Installé, mais non identifié** : identifiez-vous dans ce programme comme la ligne l'explique, puis revenez.
- **Pas encore connecté** : pour Passbolt et Bitwarden, appuyez sur **Se connecter** et indiquez votre compte.
- **Prêt** : ses identifiants sont proposés quand vous vous connectez à un hôte auquel ils correspondent. Proton Pass ne peut pas lister ses identifiants : donnez plutôt sa référence à l'hôte.
- **Vérification…** : affiché seulement la première fois que l'on demande son état à un gestionnaire. À chaque ouverture de la page, Shellglow redemande en arrière-plan tandis que la ligne continue d'afficher le dernier état connu ; activer ou désactiver un gestionnaire n'interroge que celui-là.

Passbolt et Bitwarden ont un bouton **Se connecter** (**Changer de compte** une fois prêts), affiché dès que leur état est connu. Désactiver un gestionnaire oublie aussi ce qui avait été conservé pour s'y identifier. Si votre organisation gère lesquels sont activés, les interrupteurs ne peuvent pas être modifiés, mais vous pouvez toujours connecter un compte.

Voir aussi [Passbolt](#managers-passbolt), [Bitwarden](#managers-bitwarden), [1Password](#managers-1password) et [Proton Pass](#managers-protonpass).

@index: gestionnaires de mots de passe; 1Password; Proton Pass; Passbolt; Bitwarden; identifiants

## Accès IA {#settings-ai-access}

Ce que les programmes d'IA peuvent faire avec Shellglow. Voir aussi [Accès IA](#ai). Une stratégie ne peut que rendre ces paramètres plus stricts, certains choix peuvent donc être limités.

- **Autoriser l'accès IA** : permet aux outils d'IA d'utiliser Shellglow via MCP. Désactivé par défaut.
- **Ce que les programmes d'IA font seuls** : le profil, qui dit à quelle fréquence la question vous est posée dans le cadre de vos règles : **Assisté** (par défaut), **Semi-autonome** ou **Entièrement autonome**. Il n'autorise jamais plus que les règles. Voir [Profils](#ai-profile).
- **Gestion des sessions d'IA** (**Où les agents IA doivent-ils travailler ?**) : ce que vous voyez quand un programme d'IA exécute une commande : **En arrière-plan** (aucun onglet), **Terminal dédié** (un onglet que vous pouvez suivre ; par défaut) ou **Me demander**. Voir [Où travaillent les programmes d'IA](#ai-where).
- **Passer à un nouveau terminal d'IA quand il s'ouvre** : désactivé par défaut ; un nouvel onglet pour un programme d'IA s'ouvre donc à côté des vôtres et vous restez où vous êtes.
- **Réutiliser le même terminal d'IA** : un programme d'IA garde un onglet par hôte au lieu d'en ouvrir un nouveau à chaque fois. Activé par défaut.
- **Garder les vues d'IA ouvertes ensuite** : activé par défaut. Quand il est désactivé, une vue des commandes d'un programme d'IA se ferme cinq minutes après la fin de la dernière. Shellglow ne ferme jamais un terminal de lui-même.
- **Montrer quand un programme d'IA travaille** : une marque sur l'onglet pendant qu'un programme y fait quelque chose. Activé par défaut. Le programme qu'un terminal écoute est toujours indiqué.
- **Me laisser partager mes terminaux avec des programmes d'IA** : vous partagez un terminal depuis le menu de son onglet et confirmez à chaque fois. Activé par défaut. Quand il est désactivé, les programmes d'IA ne tapent que dans les terminaux qu'ils ont ouverts. Voir [Qui un terminal écoute](#ai-share).
- **Durée pendant laquelle un programme d'IA peut travailler seul (minutes)** : comptée à partir de sa première modification pour laquelle la question ne vous a pas été posée ; ensuite il est en pause jusqu'à ce que vous le laissiez reprendre. La valeur par défaut est 15. Voir [Limites et mise en pause](#ai-limits).
- **Modifications qu'un programme d'IA peut faire pendant cette durée** : seules comptent les modifications pour lesquelles la question ne vous a pas été posée. À la limite, le programme est mis en pause. La valeur par défaut est 50.
- **Modifications qu'un programme d'IA peut faire en une minute** : les suivantes sont refusées jusqu'à ce que la minute ait de nouveau de la place. La valeur par défaut est 20.
- **Modifications échouées de suite avant la mise en pause d'un programme d'IA** : une modification qui n'a pas pu être effectuée compte ; une commande qui s'est exécutée et a signalé une erreur ne compte pas. La valeur par défaut est 3.
- **Hôtes qu'un programme d'IA peut modifier en même temps** : tant qu'il modifie quelque chose sur ce nombre d'hôtes, les modifications sur un autre sont refusées. La valeur par défaut est 1.
- **Relever un profil pendant au plus (minutes)** : la durée la plus longue pendant laquelle un programme d'IA peut recevoir un profil plus élevé sur un hôte, de 5 à 60. La valeur par défaut est 15.
- **Permission IA maximale** : le maximum qui puisse jamais être accordé à un outil d'IA : **Désactivé**, **Consulter seulement**, **Demander à chaque fois** (par défaut), **Demander une fois par session** ou **Autoriser**. Voir [Approbations](#ai-approvals).
- **Outils d'IA autorisés** : les outils que l'IA peut utiliser. Un astérisque (par défaut) signifie tous ; vide signifie aucun.
- **Programmes d'IA autorisés** : les programmes d'IA qui peuvent utiliser Shellglow. Les **Autres programmes** sont ceux configurés à la main avec la commande. Tous par défaut ; les assistants sur le web ont leur propre réglage plus bas.
- **Types d'outils d'IA autorisés** : ouvrez la liste et cochez parmi **Lecture** (outils qui ne font que regarder), **Action** (exécuter des commandes, taper dans des sessions, ouvrir et fermer des sessions, démarrer et arrêter des redirections) et **Transfert** (écrire, envoyer, récupérer ou supprimer des fichiers). Le bouton affiche ce qui est coché. Les trois par défaut.
- **Dossiers de cet ordinateur depuis et vers lesquels l'IA peut transférer** : les envois doivent venir de l'un de ces dossiers, et les téléchargements y aller. Vide (par défaut) signifie aucun.
- **Hôtes que l'IA peut atteindre** : un astérisque (par défaut) signifie tous les hôtes ; vide signifie aucun.
- **Commandes que l'IA ne peut jamais exécuter** : un astérisque correspond à n'importe quel texte. Vide par défaut.
- **Désactiver l'accès IA après (minutes)** : l'accès IA reste activé jusqu'à ce que vous le désactiviez ; un nombre plus petit le désactive de lui-même après ce délai. La valeur par défaut, 525600, correspond à un an.
- **Me prévenir quand un programme d'IA attend** : une notification du système quand un programme d'IA demande quelque chose et que Shellglow n'est pas au premier plan. Activé par défaut.
- **Autoriser les assistants sur le web** : permet aux assistants sur le web de se connecter par un tunnel que vous ouvrez. Désactivé par défaut.
- **Port pour les assistants sur le web** : le port sur lequel Shellglow écoute sur cet ordinateur pour votre tunnel. La valeur par défaut est 47821.

@index: accès IA; MCP; permission IA; outils d'IA; hôtes autorisés; commandes interdites; assistants sur le web; profil d'IA; limites d'IA; terminaux d'IA; partager des terminaux avec l'IA

## Assistant IA {#settings-assist}

L'Assistant IA suggère comment terminer ce que vous tapez dans un terminal, en texte plus clair après le curseur, et ajoute une courte remarque sous la ligne quand une commande semble erronée ou a échoué. Il interroge une application d'IA que vous avez déjà sur cet ordinateur, identifiée avec votre propre compte. Il ne fait que suggérer : rien ne s'exécute à moins que vous n'appuyiez sur Entrée. Il est désactivé tant que vous ne l'activez pas, avec le bouton robot de la barre d'outils du terminal (entre **Enregistrer l'espace de travail** et **Fichiers sur cet hôte**) ou son raccourci, **Ctrl+Maj+I** par défaut.

Le bouton robot agit sur l'hôte du terminal où vous êtes. Activé, il coche cet hôte dans **Hôtes où l'Assistant IA est activé** (et active l'Assistant IA s'il était désactivé) ; désactivé, il le décoche, et l'Assistant IA reste activé pour les autres hôtes que vous avez cochés. Appuyer dessus est la façon de choisir cet hôte : inutile de le cocher ici d'abord. Avant l'activation, l'application d'IA choisie est vérifiée. Si aucune n'est choisie, ou si celle qui l'est est absente, non identifiée ou sans modèle choisi, un message dit ce qui manque, avec un bouton vers cette page ; l'Assistant IA reste désactivé. Les programmes de la page **Accès IA**, comme Claude Desktop, ne comptent pas : ils utilisent Shellglow, et l'Assistant IA ne peut pas les interroger. Quand votre organisation a désactivé l'Assistant IA, ou n'autorise pas l'application choisie, appuyer dessus ne change rien et son info-bulle en donne la raison.

- **Application d'IA** : **Aucune** (par défaut), **Claude Code**, **Codex**, **Gemini CLI**, **Ollama sur cet ordinateur** ou **Modèles cloud d'Ollama**. La note en dessous indique si l'application a été trouvée et est identifiée, et que faire sinon. Les applications sont trouvées de la même façon que pour l'**Accès IA** : dans le PATH, là où npm et vos propres installations placent les programmes, ou (Codex) dans l'application Codex du Microsoft Store. Une application présente mais non identifiée indique **Trouvé, mais non identifié**, avec la commande à exécuter dans un terminal (**codex login** pour Codex, **claude auth login** pour Claude Code). Shellglow n'installe jamais d'application et ne s'identifie jamais à votre place. **Vérifier à nouveau** redemande une fois.
- **Modèle** : choisi dans la liste propre à l'application quand elle peut les lister (Ollama) ; sinon tapé, ou laissé vide pour le choix de l'application. **Tester** envoie une courte ligne inventée, jamais le texte de votre terminal, pour vérifier que le modèle répond.
- **Effort de raisonnement** : affiché seulement quand l'application et le modèle permettent de le choisir. Plus bas, la réponse arrive plus tôt.
- **Forcer le modèle à répondre vite** : dit au modèle de répondre sans réfléchir d'abord. Désactivé par défaut et déconseillé : cela peut rendre l'assistant IA bien moins bon, qui peut alors laisser passer des erreurs et des commandes risquées, ou en suggérer de fausses. Un message le dit avant l'activation. Essayez d'abord un **Effort de raisonnement** plus bas.
- **Assistant IA dans le terminal** : activé ou désactivé pour tous les hôtes. Désactivé par défaut.
- **Suggestions pendant la saisie** et **Remarques sous la ligne** : chacun peut être désactivé séparément. Activés par défaut.
- **Lignes de sortie envoyées avec une requête** : la part de ce qui se trouve au-dessus de l'invite qui accompagne une requête. 10 par défaut ; 0 n'envoie que la ligne que vous tapez.
- **Seulement sur les hôtes que je choisis** et **Hôtes où l'Assistant IA est activé** : l'Assistant IA ne fonctionne que sur les hôtes que vous cochez ici ou avec le bouton robot, terminal local compris. Activé par défaut, sans aucun hôte coché.
- **Conserver ce qui a été envoyé dans le journal IA** : désactivé par défaut ; le journal ne garde alors que les tailles.
- Les touches de l'Assistant IA se trouvent dans [Raccourcis clavier](#settings-keyboard-shortcuts), sous **Assistant IA** : **Accepter une suggestion** (**Flèche droite** par défaut), **Accepter un mot** (**Ctrl+Flèche droite**), **Fermer une remarque** (**Échap**) et **Activer ou désactiver l'Assistant IA** (**Ctrl+Maj+I**, comme le bouton robot). Les trois premières n'agissent que lorsqu'une suggestion ou une remarque est affichée ; sinon, les touches vont au terminal comme d'habitude.

Une suggestion est dessinée par-dessus le terminal et ne fait jamais partie de son texte : elle n'est ni copiée, ni sélectionnée, ni recherchée, ni écrite dans un journal de session. L'accepter tape seulement le texte, jamais Entrée. Une remarque occupe sa propre ligne sous celle que vous tapez, se ferme avec **Échap** ou un clic, et disparaît quand la ligne change ou qu'une commande s'exécute ; les lecteurs d'écran lisent l'une et l'autre comme la description du terminal. Tant que les remarques sont activées, la dernière ligne du terminal leur reste réservée : rien ne bouge quand l'une d'elles apparaît. **Échap** atteint toujours le terminal après avoir fermé une remarque, donc un shell ou un éditeur qui l'utilise ne perd rien. Tant que la saisie va à plusieurs volets à la fois, l'Assistant IA reste silencieux et revient quand cela prend fin.

Quand l'application d'IA n'a rien à suggérer, rien ne s'affiche. Une réponse qui explique au lieu de terminer la commande, ou qui dépasse 80 caractères, est aussi écartée. Une suggestion ne s'affiche que si elle tient sur le reste de la ligne, jusqu'au bord droit du terminal ; elle n'est jamais coupée, donc en accepter une tape toujours exactement ce que vous voyez. Quand une remarque indique que la ligne contient une erreur (**//ERROR:**), cette ligne ne reçoit pas de suggestion.

L'Assistant IA démarre l'application d'IA avec ses outils désactivés : Codex sans vos propres paramètres Codex et sans serveur MCP ; Gemini CLI sans extension, sans serveur MCP et sans outil, ce qui est défini dans un fichier de paramètres placé dans le dossier propre à Shellglow, que Gemini fait passer avant vos propres paramètres (vos propres fichiers de paramètres ne sont jamais modifiés). Ce dossier ne contient que ce fichier : si quoi que ce soit d'autre y apparaît, l'Assistant IA n'interroge plus rien et Paramètres › Assistant IA le signale. Si le journal d'utilisation de l'IA ne peut pas être écrit, l'Assistant IA n'interroge rien. Si Windows ne peut pas maintenir ensemble une application d'IA et les programmes qu'elle démarre, l'application n'est pas lancée.

Avant tout envoi, les secrets sont retirés, ainsi que vos mots de passe déverrouillés et les noms de vos hôtes, adresses et utilisateur. Rien n'est envoyé tant que le terminal n'affiche pas ce que vous tapez (une invite de mot de passe), pendant qu'un programme plein écran s'exécute, ou sur un hôte que vous n'avez pas coché. Chaque requête fait une ligne dans le journal IA. L'arrêt rouge de la barre de titre arrête aussi l'Assistant IA : toute requête en cours ou en attente s'arrête immédiatement, avec l'application d'IA et ce qu'elle a démarré. Une stratégie peut le désactiver, limiter les applications et les modèles, ou exiger que les hôtes soient choisis ; dans ce cas, le bouton robot reste la façon de choisir un hôte. Quand le bouton robot est grisé, son info-bulle en donne la raison.

@index: Assistant IA; assistant; suggestions; saisie semi-automatique; autocomplétion; remarques; bouton robot; Claude Code; Codex; Gemini CLI; Ollama; texte fantôme

## Mises à jour {#settings-updates}

- **Rechercher des mises à jour** : cherche une nouvelle version sur la page GitHub du projet une fois par jour et la propose dans la barre de titre. Activé par défaut.

Quand votre organisation met à jour votre copie pour vous, la ligne affiche **Les mises à jour sont gérées par votre organisation** et ne peut pas être modifiée. Vous pouvez aussi vérifier à la main depuis [À propos](#settings-about). Voir [Mises à jour](#updates).

@index: mises à jour; rechercher des mises à jour; nouvelle version

## À propos {#settings-about}

La dernière page vous renseigne sur cette copie de Shellglow :

- le logo (ou celui de votre organisation), le nom et la version, avec la licence : logiciel libre sous la GNU General Public License, version 3. **Propulsé par Shellglow** est toujours affiché.
- **GitHub**, qui ouvre la page du projet.
- **Stratégies**, quand votre organisation en a défini : chaque valeur définie par une stratégie, sa provenance (**Gérée pour cet ordinateur**, **Gérée pour vous**, **Recommandée pour cet ordinateur** ou **Recommandée pour vous**) et si elle est **En vigueur**, **Sans effet** parce qu'une stratégie plus forte en décide, ou **Ignorée** avec la raison. **Retour** ramène à À propos.
- **Rechercher des mises à jour**, ou **Mettre à jour vers** une nouvelle version quand il en a été trouvé une, sauf si les mises à jour sont gérées par votre organisation.
- Ce que votre organisation ajoute, quand elle le définit : un message d'accueil, une section **Aide** avec le nom, le téléphone, l'e-mail et le **Site du support** du service d'assistance, et des liens vers sa propre documentation.

@index: à propos; version; licence; stratégies en vigueur; service d'assistance; support
