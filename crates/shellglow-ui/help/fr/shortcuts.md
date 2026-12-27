# Raccourcis clavier {#shortcuts}

Tout dans Shellglow est accessible au clavier. Ce chapitre liste les raccourcis existants, regroupés selon l'endroit où ils fonctionnent, avec leurs touches d'origine. La plupart peuvent être modifiés, supprimés ou recevoir des touches dans [Paramètres › Raccourcis clavier](#settings-keyboard-shortcuts), qui affiche toujours les touches telles qu'elles sont actuellement.

Quelques points à savoir :

- Tant que Shellglow est verrouillé, aucun raccourci ne fonctionne, sauf l'aide : seul l'écran de verrouillage reçoit les touches.
- Les raccourcis avec **Ctrl+Maj** sont utilisés dans les terminaux, car les programmes du serveur utilisent eux-mêmes les touches **Ctrl** simples (**Ctrl+C** y arrête une commande).
- Quand un terminal a le clavier, les touches qu'utilisent ses programmes (comme **Ctrl+K**, **Ctrl+R**, **Alt+B**, les flèches et **F2** à **F12**) vont au terminal, sauf si vous les avez vous-même attribuées à une action. C'est pourquoi **Ctrl+K** ouvre la palette partout sauf dans un terminal, tant que vous ne l'avez pas enregistré pour la palette.
- Le menu du clic droit d'un terminal, la palette de commandes et les info-bulles des boutons affichent les touches de chaque action telles qu'elles sont actuellement.
- Les touches qui permettent de se déplacer dans une boîte de dialogue ou une liste (**Tab**, les flèches, **Entrée**, **Échap**, **Espace**) sont les mêmes que dans les autres programmes et ne peuvent pas être modifiées.
- Sous Linux, la touche Windows s'appelle **Super**. Les combinaisons avec elle, et les autres touches que le système se réserve, ne peuvent pas être des raccourcis (voir [Paramètres › Raccourcis clavier](#settings-keyboard-shortcuts)).
- Sur un Mac, **Commande** (⌘) remplace **Ctrl** dans les raccourcis, et les touches sont affichées avec les symboles du Mac, comme **⌘K**. Dans un terminal, **Contrôle** (⌃) reste au terminal, et **⌘C** et **⌘V** copient et collent, sauf si vous donnez d'autres touches à Copier ou à Coller. Les programmes d'un terminal ne reçoivent jamais les touches ⌘ : ⌘K ouvre donc la palette là aussi.
- Sur un Mac, avec les touches par défaut, aucun raccourci ne change d'onglet : macOS réserve **⌘Tab** et **⇧⌘Tab** pour changer d'application, et **Option** (⌥) avec une lettre ou un chiffre tape un caractère au lieu de lancer un raccourci, ce qui empêche **⌥1** à **⌥9** (onglets 1 à 9), **⌥Z** (renvoi à la ligne) et le choix facultatif **⌥F** pour accepter un mot de l'Assistant IA. macOS réserve aussi **⌘Espace** (Spotlight) et **⌘H** (masquer). Les raccourcis associant **⌘** à une lettre nécessitent une disposition de clavier latine ; avec une disposition cyrillique, grecque ou similaire, **⌘C** et **⌘V** ne copient ni ne collent dans un terminal (le menu continue de copier et de coller). Vous pouvez attribuer d'autres touches aux actions dans [Paramètres › Raccourcis clavier](#settings-keyboard-shortcuts) (les touches avec **Contrôle** (⌃) ne peuvent pas encore être utilisées comme raccourcis).

@index: raccourcis clavier; raccourcis; touches de raccourci; touches; clavier; modifier les raccourcis; touches pour le terminal

## Fenêtre et pages {#shortcuts-window}

Ces raccourcis fonctionnent partout dans la fenêtre principale.

- **F1** : ouvre cette aide à la page qui concerne l'endroit où vous êtes.
- **Ctrl+K** : ouvre ou ferme la palette de commandes (dans un terminal, seulement une fois que vous l'avez enregistré pour la palette).
- **Ctrl+,** (virgule) : ouvre les Paramètres.
- **Ctrl+Maj+H** : ouvre Hôtes.
- **Verrouiller Shellglow**, **Nouvel hôte** et **Importer des hôtes** n'ont pas de touches tant que vous ne leur en attribuez pas.
- **Tab** et **Maj+Tab** : passent à la commande suivante ou précédente.
- **Espace** ou **Entrée** : appuie sur le bouton qui a le clavier, ou ouvre la page d'un élément du rail.
- **Suppr** : sur un espace de travail enregistré dans le rail, le supprime.

@index: F1; aide; Ctrl+K; Ctrl+,; Ctrl+Maj+H; Tab; raccourci des Paramètres

## Onglets et volets {#shortcuts-tabs}

- **Ctrl+T** : un nouvel onglet.
- **Ctrl+Maj+T** : un nouveau terminal sur cet ordinateur, avec votre shell habituel.
- **Ctrl+Tab** et **Ctrl+Maj+Tab** : l'onglet suivant ou précédent.
- **Alt+1** à **Alt+9** : aller à l'onglet 1 à 9.
- **Ctrl+Maj+W** : ferme le volet où vous êtes.
- **Ctrl+Maj+D** : divise le volet, le nouveau étant à droite.
- **Ctrl+Maj+E** : divise le volet, le nouveau étant en dessous.
- **Alt+Maj+Flèche gauche**, **Flèche droite**, **Flèche haut** et **Flèche bas** : passent au volet situé dans cette direction.
- **Ctrl+Alt+Maj** avec une touche fléchée (sous Linux, **Ctrl+Maj** avec une touche fléchée ; sur un Mac, **⇧⌘** avec une touche fléchée) : redimensionne le volet dans cette direction (voir [Volets divisés](#terminal-split)).
- **Ctrl+=** (ou **Ctrl++**) : agrandit le texte du terminal.
- **Ctrl+-** : réduit le texte du terminal (sur la page Terminaux).
- **Ctrl** et la molette de la souris au-dessus d'un terminal : agrandit ou réduit son texte.

Les touches de division, de déplacement et de redimensionnement fonctionnent sur la page Terminaux. **Ctrl+Maj+W** aussi, et il ferme également un nouvel onglet. La taille de texte choisie ainsi est le paramètre **Taille de police du terminal**.

@index: onglets; volets; diviser; Ctrl+T; Ctrl+Tab; Alt+1; zoom; taille du texte

## Dans un terminal {#shortcuts-terminal}

- **Ctrl+Maj+C** : copie le texte sélectionné.
- **Ctrl+Maj+V** ou **Maj+Inser** : colle. Un clic du bouton du milieu de la souris colle aussi.
- **Ctrl+Maj+F** : recherche du texte dans ce terminal. Dans la zone de recherche, **Entrée** va à la correspondance précédente et **Échap** la ferme.
- **Ctrl+Maj+I** : active ou désactive l'Assistant IA pour l'hôte du terminal où vous êtes, comme le bouton robot (voir [Assistant IA](#settings-assist)). Quand une suggestion s'affiche, **Flèche droite** l'accepte et **Ctrl+Flèche droite** en accepte un mot ; **Échap** ferme une remarque et parvient quand même au terminal.
- **Maj+Page préc.** et **Maj+Page suiv.** : font défiler d'un écran vers l'arrière ou vers l'avant.
- **Ctrl+Espace** : suggère des commandes déjà utilisées. **Flèche haut** et **Flèche bas** les parcourent, **Tab** ou **Entrée** en accepte une, **Échap** ferme la liste.
- **Entrée**, après la fin d'une session : se reconnecte à l'hôte.

Quand Shellglow demande confirmation avant un collage (plusieurs lignes, ou quelque chose qui semble dangereux), **Ctrl+Entrée** colle et **Échap** annule. Dans le champ de texte de cette fenêtre, **Entrée** ajoute une ligne ; ces touches sont fixes, comme celles des autres boîtes de dialogue, et ne figurent pas dans la liste des raccourcis.

Toutes les autres touches, y compris les touches de fonction, vont au programme du terminal. **Enregistrer l'espace de travail** et **Fichiers sur cet hôte** n'ont pas de touches tant que vous ne leur en attribuez pas.

@index: copier; coller; Ctrl+Maj+C; Ctrl+Maj+V; rechercher dans le terminal; historique de défilement; suggestions de commandes; se reconnecter

## Dans un document {#shortcuts-documents}

Ces raccourcis fonctionnent dans un fichier ouvert dans un onglet (voir [Modifier des fichiers](#files-edit)). Ils figurent sous **Documents** dans [Paramètres › Raccourcis clavier](#settings-keyboard-shortcuts).

- **Ctrl+S** : enregistre le document là où se trouve son fichier.
- **Ctrl+Maj+S** : l'enregistre sous un autre nom.
- **Ctrl+F** : recherche du texte dans le document. **Ctrl+H** recherche et remplace.
- **Ctrl+G** : va à une ligne d'après son numéro.
- **Alt+Z** : renvoie à la ligne les lignes plus larges que le volet, ou cesse de le faire.
- **Ctrl+W** : ferme le document. Demande d'abord quand des modifications ne sont pas enregistrées.
- **F5** : exécute le script de l'onglet, tel qu'il est actuellement dans l'éditeur. **Maj+F5** l'arrête. Dans tout autre document, ces touches ne font rien (voir [Exécuter un script](#scripts-run)).
- **Relire** et **Comparer avec la version enregistrée** n'ont pas de touches tant que vous ne leur en attribuez pas.

Les touches pour se déplacer dans le texte, sélectionner, copier, coller et annuler sont les touches habituelles et ne peuvent pas être modifiées. Les touches des onglets et des volets continuent de fonctionner pendant que vous tapez dans un document.

Dans une comparaison, **F8** ou **Alt+Flèche bas** va à la modification suivante, et **Maj+F8** ou **Alt+Flèche haut** à la précédente (voir [Comparaison de fichiers](#files-compare)).

@index: touches des documents; raccourcis des documents; Ctrl+S; enregistrer; Ctrl+F; rechercher; remplacer; aller à la ligne; renvoi à la ligne; Ctrl+W; F5; exécuter le script; Maj+F5; arrêter le script; F8; modification suivante

## Dans un bureau à distance {#shortcuts-desktops}

Tant qu'un bureau à distance a le clavier, toutes les autres touches vont à l'ordinateur distant.

- **Ctrl+Alt+Début** : rend le clavier à Shellglow. Un clic sur le bureau le lui redonne.
- **Ctrl+Alt+Entrée** : plein écran, et retour.
- **Ctrl+Alt+Fin** : envoie Ctrl+Alt+Suppr à l'ordinateur distant.

Les autres combinaisons de touches que votre ordinateur garde pour lui se trouvent sous **Envoyer des touches spéciales**, dans la barre d'outils du bureau (voir [Bureaux à distance](#hosts-desktops)).

@index: touches du bureau à distance; Ctrl+Alt+Début; Ctrl+Alt+Entrée; Ctrl+Alt+Fin; rendre le clavier

## Palette de commandes {#shortcuts-palette}

La palette trouve les hôtes, les pages, les extraits, les scripts, les outils et les actions, et se connecte à une adresse que vous tapez, comme ssh user@host.

- **Ctrl+K** : l'ouvre et la ferme. Le bouton de la palette dans la barre de titre affiche ses touches telles qu'elles sont actuellement.
- Tapez pour rechercher ; les actions affichent leurs touches à côté d'elles ; **Flèche haut** et **Flèche bas** parcourent les résultats.
- **Entrée** : exécute l'élément en surbrillance.
- **Échap** : la ferme.

@index: palette de commandes; Ctrl+K; connexion rapide; rechercher des hôtes

## Boîtes de dialogue, listes et écran de verrouillage {#shortcuts-dialogs}

Dans les boîtes de dialogue et les questions :

- **Entrée** : confirme (comme le bouton principal).
- **Échap** : annule et ferme. Dans l'éditeur d'hôte, ferme celui-ci sans enregistrer.
- **Tab** et **Maj+Tab** : passent d'une commande à l'autre de la boîte de dialogue ; le clavier y reste jusqu'à sa fermeture.

Dans les listes et les commandes :

- Dans une liste de choix, **Flèche haut** et **Flèche bas** sélectionnent le choix précédent ou suivant.
- Dans une zone numérique, **Flèche haut** et **Flèche bas** augmentent ou diminuent d'un cran.
- Dans un menu, **Flèche haut** et **Flèche bas** déplacent la sélection, **Entrée** choisit, **Échap** ferme.

Sur l'écran de verrouillage :

- **Entrée** : déverrouille avec ce que vous avez tapé.
- **Tab** : passe uniquement d'une commande à l'autre de l'écran de verrouillage.
- **Échap**, quand un PIN est demandé : utiliser plutôt le mot de passe principal.
- Dans une autre fenêtre de Shellglow (un écran distant, par exemple), **Entrée** ou **Espace** fait apparaître la fenêtre principale, où vous déverrouillez.

Voir [L'écran de verrouillage](#vault-lock).

@index: boîtes de dialogue; Échap; Entrée; écran de verrouillage; déverrouiller; Tab

## La fenêtre d'aide {#shortcuts-help}

- **F1**, dans n'importe quelle fenêtre de Shellglow et sur l'écran de verrouillage : ouvre l'aide à la page qui concerne l'endroit où vous êtes : la boîte de dialogue ouverte, l'outil ou le serveur affiché, la page de paramètres, ou la page de la fenêtre. Shellglow se réserve F1 pour cela : un programme qui s'exécute dans un terminal ne la reçoit donc pas.
- **Tab** : passe d'une partie à l'autre de la fenêtre d'aide (les onglets Sommaire, Index et Rechercher, la liste, les boutons Précédent et Suivant, la page et les pages listées sous **Voir aussi**).
- **Alt+Flèche gauche** et **Alt+Flèche droite** : reculent et avancent dans les pages déjà vues. Leurs touches peuvent aussi être modifiées ; les info-bulles des boutons Précédent et Suivant les affichent.
- **Échap** : ferme la fenêtre d'aide, depuis n'importe quel endroit, même avec des mots tapés dans un champ. Ce que vous avez tapé dans Index et Rechercher est encore là à la prochaine ouverture.

Sur les onglets **Sommaire**, **Index** et **Rechercher**, **Entrée** ou **Espace** ouvre l'onglet.

Dans l'arborescence du Sommaire :

- **Flèche haut** et **Flèche bas** : la page précédente ou suivante ; **Début** et **Fin** : la première ou la dernière.
- **Flèche droite** : ouvre un chapitre (ou y entre s'il est ouvert) ; **Flèche gauche** : le ferme, ou remonte à son chapitre.
- **Entrée** ou **Espace** : ouvre ou ferme un chapitre.

Dans les onglets Index et Rechercher, tapez dans le champ, puis appuyez sur **Flèche bas** pour aller à la liste. Là, **Flèche haut**, **Flèche bas**, **Début** et **Fin** déplacent la sélection, et **Entrée** ou **Espace** ouvre la page.

Sur la page elle-même, **Flèche haut** et **Flèche bas** font défiler un peu, **Page préc.**, **Page suiv.** et **Espace** d'un écran, et **Début** et **Fin** vont en haut ou en bas.

@index: fenêtre d'aide; F1; sommaire; index; rechercher dans l'aide; Alt+Flèche gauche; précédent; fermer l'aide; Échap
