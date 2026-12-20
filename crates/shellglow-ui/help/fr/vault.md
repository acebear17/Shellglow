# Le coffre {#vault}

Le coffre est l'endroit où Shellglow garde vos secrets : les mots de passe que vous choisissez de mémoriser, la partie privée de vos clés, et ce dont Shellglow a besoin pour s'identifier auprès d'un gestionnaire de mots de passe à votre place. Tout son contenu est chiffré, et il ne s'ouvre qu'avec votre **mot de passe principal**.

Le coffre est un seul fichier, conservé dans le dossier de données de votre propre compte :

- Sous Windows : **%APPDATA%\Shellglow\vault.sgv**.
- Sous Linux : **~/.local/share/shellglow/vault.sgv** (ou le dossier shellglow dans **$XDG_DATA_HOME**, quand c'est un dossier situé dans votre dossier personnel).
- Sous macOS : **~/Library/Application Support/Shellglow/vault.sgv**.

Il n'est pas possible d'indiquer à Shellglow un autre fichier de coffre, et une copie portable de Shellglow ne garde à côté d'elle que ses paramètres, jamais vos secrets.

#### Lié à votre compte

Le coffre est lié au compte avec lequel vous êtes connecté sur l'ordinateur. Une partie de ce qui l'ouvre est conservée par le système pour votre seul compte (sous Windows par Windows lui-même, sous macOS par le trousseau de session, sous Linux par systemd ou par votre trousseau : GNOME Keyring, KWallet ou KeePassXC). Ainsi, une copie du fichier emportée vers un autre compte ou un autre ordinateur ne s'ouvre pas avec le seul mot de passe principal, et Shellglow ne demande jamais le mot de passe d'un coffre qui appartient à quelqu'un d'autre.

Sous macOS, cette partie est un élément nommé **Shellglow vault binding** dans votre trousseau de session. Après chaque mise à jour de Shellglow, macOS demande une fois votre mot de passe de session avant que Shellglow puisse le lire : saisissez-le et choisissez **Toujours autoriser**. Si vous choisissez **Refuser**, le coffre reste fermé ; quittez Shellglow et rouvrez-le pour que la question soit posée à nouveau.

Cela signifie aussi que copier le fichier du coffre ne suffit pas comme sauvegarde. Gardez aussi le [code de récupération](#vault-recovery) en lieu sûr.

#### Le mot de passe principal

Vous le choisissez à la création du coffre : au moins 10 caractères (votre organisation peut en exiger davantage). Un coffre dont le mot de passe principal est plus court s'ouvre toujours ; seul un mot de passe nouveau ou modifié doit en compter 10. Personne ne peut le récupérer pour vous : choisissez-en un dont vous vous souviendrez, ou gardez le code de récupération. Vous pouvez le modifier plus tard dans **Paramètres**, **Coffre** : voir [Paramètres du coffre](#vault-settings).

@index: coffre; mot de passe principal; chiffré; chiffrement; secrets; vault.sgv; lié à votre compte; sauvegarde

## Créer le coffre {#vault-create}

Shellglow fonctionne sans coffre : les hôtes demandent simplement leur mot de passe à chaque fois. Il vous faut un coffre pour que les mots de passe soient mémorisés.

Pour en créer un :

1. Ouvrez **Paramètres**, puis **Coffre**. La première ligne indique **Pas encore de coffre**. Appuyez sur **Configurer**.
2. Saisissez un mot de passe principal dans **Choisissez un mot de passe principal** et appuyez sur **Continuer**.
3. Saisissez-le une deuxième fois dans **Saisissez à nouveau le mot de passe principal** et appuyez sur **Créer le coffre**.
4. Shellglow affiche **Votre code de récupération**. Notez-le ou gardez-le dans un gestionnaire de mots de passe, puis appuyez sur **Je l'ai conservé**. Voir [Le code de récupération](#vault-recovery).
5. Shellglow propose **Déverrouiller avec un PIN**. Choisissez-en un, ou fermez la question pour vous en passer. Voir [Le PIN](#vault-pin).

Quand un mot de passe doit être enregistré et qu'il n'y a pas encore de coffre, le message l'indique et propose un bouton **Configurer** qui vous fait passer par les mêmes étapes. Ce que vous avez saisi reste dans le formulaire.

Appuyer sur **Verrouiller** quand il n'y a pas encore de coffre vous fait aussi passer par ces étapes, puis verrouille.

Sous Linux, si l'ordinateur n'a aucun moyen de lier le coffre à votre compte, Shellglow vous le dit : installez GNOME Keyring, KWallet ou KeePassXC (avec son Secret Service activé), puis réessayez.

@index: créer un coffre; configurer le coffre; Créer le coffre; Pas encore de coffre; nouveau coffre

## Le PIN {#vault-pin}

Un PIN est un code court qui déverrouille Shellglow à la place du long mot de passe principal. Il est facultatif, et il appartient à votre compte sur cet ordinateur.

- Il doit compter au moins 4 caractères (lettres, chiffres ou les deux), ou davantage si votre organisation l'exige (jusqu'à 12). Il ne peut pas être identique au mot de passe principal.
- Vous le saisissez deux fois. Si les deux ne correspondent pas, Shellglow le redemande.
- Le PIN lui-même n'est jamais enregistré. Ce qui permet de le vérifier est conservé dans le coffre : cela ne peut être lu qu'une fois le coffre ouvert, et cela continue de fonctionner après un redémarrage de Shellglow.

Shellglow propose un PIN juste après la première création du coffre : **Déverrouiller avec un PIN**. Vous pouvez aussi en choisir un à tout moment dans **Paramètres**, **Coffre**, sur la ligne **PIN**, avec **Activer**. Avec un PIN, la ligne **PIN** propose **Modifier**, et **Désactiver le PIN** le supprime immédiatement. Tout cela nécessite que le coffre soit ouvert.

#### Quand le mot de passe principal est demandé à la place

- À la première ouverture de Shellglow, tant que **Demander le mot de passe principal à la première ouverture de Shellglow** est activé (il l'est au départ). Désactivé, le PIN ouvre aussi Shellglow au démarrage.
- Lorsque les heures indiquées dans **Redemander le mot de passe principal après (heures)** se sont écoulées depuis la dernière saisie du mot de passe principal (12 au départ). Saisir le PIN ne remet pas ce délai à zéro. Activez **Sans expiration** pour que le PIN continue de fonctionner ; les heures sont grisées tant que cette option est activée.
- Après trop de PIN erronés à la suite (5, sauf si votre organisation en fixe moins). L'écran indique **Trop de PIN erronés : saisissez le mot de passe principal.** Fermer Shellglow ne donne pas d'essais supplémentaires.
- Quand le PIN est désactivé, ou que votre organisation ne l'autorise pas.

Quand le PIN peut ouvrir Shellglow au démarrage, Shellglow garde à côté du coffre un fichier que seul votre compte sur cet ordinateur peut utiliser. Quelqu'un capable d'agir en tant que votre compte pourrait essayer des PIN contre ce fichier sans limite : un PIN plus long est donc plus sûr. Quand le mot de passe principal est demandé en premier, ce fichier n'est pas conservé.

@index: PIN; code PIN; déverrouillage rapide; Déverrouiller avec un PIN; Redemander le mot de passe principal après; Sans expiration; Demander le mot de passe principal à la première ouverture de Shellglow; PIN erroné; Activer; Désactiver le PIN; Modifier

## Déverrouiller avec votre compte {#vault-account}

Le compte avec lequel vous êtes connecté à cet ordinateur peut ouvrir le coffre au démarrage de Shellglow, sans que vous saisissiez le mot de passe principal. C'est désactivé tant que vous ne l'activez pas : **Paramètres**, **Coffre**, **Déverrouiller avec votre compte**, **Activer**. Shellglow demande alors une fois de plus le mot de passe principal.

- Au démarrage de Shellglow, l'écran de verrouillage affiche le bouton **Déverrouiller avec votre compte**.
- Après un verrouillage, automatique ou par vous, ce bouton n'est pas là : saisissez le PIN ou le mot de passe principal. Quand votre compte a ouvert le coffre, le PIN fonctionne une fois que vous avez saisi le mot de passe principal.
- Le mot de passe principal fonctionne toujours, et vous en avez toujours besoin. Conservez-le en lieu sûr.

Toute personne pouvant utiliser votre compte sur cet ordinateur peut alors démarrer Shellglow et se servir de ce que contient le coffre. Un programme lancé sous votre compte le peut aussi, même quand Shellglow est verrouillé ou fermé. Laissez cette option désactivée si d'autres utilisent le même compte, ou si vous laissez l'ordinateur avec la session ouverte et non verrouillée.

Si votre compte ne peut plus ouvrir le coffre (la puce de sécurité de l'ordinateur a été effacée, ou votre trousseau vidé), Shellglow le dit et demande le mot de passe principal. Désactivez puis réactivez ensuite **Déverrouiller avec votre compte**. **Désactiver** y met fin aussitôt et supprime ce que le système conservait pour cela. Les anciennes copies du fichier du coffre, comme les sauvegardes, peuvent toujours s'ouvrir avec votre compte.

La ligne n'existe que si le coffre est lié à votre compte. Elle est verrouillée si votre organisation ne l'autorise pas, ou si elle exige le mot de passe principal à chaque ouverture de Shellglow.

@index: Déverrouiller avec votre compte; déverrouillage par le compte; DPAPI; trousseau; démarrer sans le mot de passe principal

## L'écran de verrouillage {#vault-lock}

Quand Shellglow est verrouillé, chaque fenêtre est recouverte par l'écran de verrouillage, qui indique **Shellglow est verrouillé**. Rien de ce qui se trouve derrière ne peut être vu, recevoir de saisie ni être atteint au clavier ou avec un lecteur d'écran. Si vous ouvrez l'aide depuis l'écran de verrouillage, elle s'ouvre sur cette page.

#### Verrouiller

- Shellglow se verrouille de lui-même après un certain temps sans utilisation : **Verrouiller le coffre après (minutes)** dans **Paramètres**, **Coffre** (15 au départ, ou **Jamais**). Seules vos propres actions comptent : des connexions qui lisent un mot de passe ne le maintiennent pas ouvert.
- Pour verrouiller tout de suite, choisissez **Verrouiller** dans **Aller à ou exécuter…** (**Ctrl+K**), ou **Verrouiller** dans le menu de la zone de notification.
- Verrouiller votre ordinateur ne verrouille pas Shellglow : son propre délai continue de courir. Pour verrouiller les deux, verrouillez d'abord Shellglow ou choisissez un délai plus court.

Le verrouillage efface de la mémoire le coffre ouvert, ainsi que les mots de passe lus dans les gestionnaires de mots de passe.

#### Déverrouiller

Saisissez votre **PIN** ou votre **Mot de passe principal** dans le champ et appuyez sur **Déverrouiller** (ou Entrée). Quand le champ demande un PIN, **Utiliser le mot de passe principal** passe au mot de passe principal. Si vous avez oublié le mot de passe principal, utilisez **Oublié ? Utilisez le code de récupération** : voir [Le code de récupération](#vault-recovery). Chaque essai erroné vous fait attendre un peu plus longtemps.

#### Ce qui continue pendant le verrouillage

Les connexions, redirections et serveurs déjà en cours continuent de fonctionner. Les programmes d'IA se voient tout refuser jusqu'à ce que vous déverrouilliez. Les écrans distants dans leurs propres fenêtres sont aussi recouverts. Ce que la ligne de commande a demandé à Shellglow d'ouvrir attend votre retour.

#### Quitter l'écran de verrouillage

Les boutons de la barre de titre fonctionnent toujours : la fenêtre peut être déplacée, réduite ou fermée. Lorsque le coffre ne peut pas être ouvert ici, ou qu'il n'y a pas de zone de notification, l'écran de verrouillage affiche **Quitter Shellglow**. Si quelque chose est encore en cours, il faut choisir deux fois **Quitter Shellglow**, sur l'écran de verrouillage ou dans la zone de notification ; la première fois, l'écran de verrouillage affiche : **Quelque chose est encore en cours : sélectionnez à nouveau Quitter Shellglow pour l'arrêter.** Est compté comme en cours tout ce que **Fermer Shellglow ?** énumérerait (voir [La zone de notification et la fermeture](#start-tray)), ainsi que les documents aux modifications non enregistrées. Les redirections de ports et les serveurs locaux ne sont pas comptés : ils s'arrêtent quand Shellglow se ferme. Avec des modifications non enregistrées, le message invite plutôt à déverrouiller pour les enregistrer, ou à sélectionner à nouveau **Quitter Shellglow** pour les perdre. Le choisir dans la zone de notification pendant que quelque chose est en cours affiche aussi le bouton sur l'écran de verrouillage. Tant que Shellglow est verrouillé, fermer la fenêtre ne pose jamais de question. Avec **Quitter** dans **Quand la fenêtre est fermée**, ou sans zone de notification, Shellglow se ferme ; si quelque chose est encore en cours, la fenêtre est réduite à la place. Sinon, la fenêtre va dans la zone de notification.

Au démarrage uniquement, si le coffre ne peut pas encore être vérifié (par exemple parce que votre trousseau est encore verrouillé), **Continuer sans mots de passe enregistrés** vous laisse entrer sans lui. **Verrouiller** réessaie le coffre plus tard.

@index: écran de verrouillage; verrouiller; déverrouiller; verrouillage automatique; Verrouiller le coffre après; Quitter Shellglow; verrouillé; Continuer sans mots de passe enregistrés

## Le code de récupération {#vault-recovery}

Le code de récupération vous permet de revenir dans le coffre si vous oubliez le mot de passe principal, ou si ce qui liait le coffre à votre compte est perdu (un nouvel ordinateur, un mot de passe Windows réinitialisé, un profil perdu). Il compte 52 lettres et chiffres, et il ouvre le coffre sur n'importe quel ordinateur.

#### Quand il est affiché

Shellglow affiche **Votre code de récupération** une fois, à la création du coffre, et à nouveau chaque fois que vous en créez un nouveau. Il n'est plus jamais affiché ensuite et Shellglow ne l'enregistre jamais. La fenêtre ne se ferme qu'avec **Je l'ai conservé**, afin qu'un clic ou une touche malencontreux ne puisse pas le faire perdre.

Gardez-le sur papier, en lieu sûr, ou dans un gestionnaire de mots de passe. Shellglow ne propose pas de l'enregistrer dans un fichier : quiconque aurait ce fichier et une copie de votre coffre pourrait l'ouvrir. Il n'y a pas non plus de bouton Copier, car le presse-papiers est partagé avec tous les programmes.

#### L'utiliser sur l'écran de verrouillage

1. Appuyez sur **Oublié ? Utilisez le code de récupération**.
2. Saisissez le code dans **Code de récupération** et appuyez sur **Continuer**. Les espaces, les tirets et la casse des lettres n'ont pas d'importance.
3. Choisissez un **Nouveau mot de passe principal**, puis saisissez-le à nouveau dans **Confirmez le nouveau mot de passe principal**.

Le coffre s'ouvre, de nouveau lié à ce compte, avec le nouveau mot de passe principal. **Retour** revient au mot de passe principal. Une récupération laissée à mi-chemin est oubliée au bout de deux minutes.

Lorsque le coffre ne peut pas être ouvert (parce qu'il appartient à un autre compte, par exemple), **Restaurer avec un code de récupération** fait la même chose depuis le message affiché par Shellglow.

#### En créer un nouveau

Dans **Paramètres**, **Coffre**, appuyez sur **Nouveau code** sur la ligne **Code de récupération** et saisissez le mot de passe principal. L'ancien code cesse de fonctionner, et le contenu du coffre est chiffré à nouveau avec une nouvelle clé : une ancienne copie du fichier, avec l'ancien code, ne peut donc pas lire ce que vous y conservez à partir de maintenant.

Votre organisation peut désactiver les codes de récupération. Aucun n'est alors affiché, et un mot de passe principal perdu ne peut pas être récupéré.

@index: code de récupération; mot de passe principal oublié; Je l'ai conservé; Nouveau code; restaurer; récupération; Restaurer avec un code de récupération

## Paramètres du coffre {#vault-settings}

Ouvrez **Paramètres**, puis **Coffre**. Quand le coffre est ouvert, la page commence par :

- **Mot de passe principal**, avec **Modifier** : saisissez le mot de passe principal actuel, puis le nouveau deux fois. Le nouveau remplace l'ancien immédiatement.
- **Code de récupération**, avec **Nouveau code** : voir [Le code de récupération](#vault-recovery).
- **PIN**, avec **Activer**, ou **Modifier** et **Désactiver le PIN** : voir [Le PIN](#vault-pin).

En dessous :

- **Verrouiller le coffre après (minutes)** : la durée sans utilisation avant que Shellglow se verrouille de lui-même, ou **Jamais**.
- **Redemander le mot de passe principal après (heures)** : combien de temps après le mot de passe principal le PIN continue de fonctionner, et **Sans expiration** pour qu'il continue toujours.
- **Demander le mot de passe principal à la première ouverture de Shellglow** : activé au départ. Désactivé, le PIN ouvre aussi Shellglow au démarrage.
- **Garder les mots de passe des gestionnaires de mots de passe** : voir [Gestionnaires de mots de passe](#managers).
- **Enregistrer les mots de passe** : si les mots de passe saisis à la connexion sont enregistrés dans le coffre : **Demander à chaque fois**, **Toujours** ou **Jamais**. Avec Demander, la question d'identification affiche **Mémoriser cette identification**.

Un paramètre décidé par votre organisation indique qu'il est fixé par elle et ne peut pas être modifié. Lorsqu'elle impose une durée de verrouillage, **Jamais** n'est pas proposé.

@index: paramètres du coffre; modifier le mot de passe principal; changer le mot de passe principal; Verrouiller le coffre après; Enregistrer les mots de passe; Mémoriser cette identification

## Quand le coffre ne peut pas être ouvert {#vault-problems}

Shellglow vérifie le coffre avant de demander quoi que ce soit. Quand quelque chose ne va pas, il dit quoi, laisse le fichier tel quel et montre les solutions possibles.

- **Ce coffre appartient à un autre compte** : il a été créé pour un autre compte ou sur un autre ordinateur, ou ce qui le liait à votre compte a été réinitialisé. Shellglow ne demande jamais son mot de passe. Choisissez **Restaurer avec un code de récupération** pour l'ouvrir ici, ou **Créer un nouveau coffre**. Un nouveau coffre ne supprime jamais l'ancien : celui-ci est mis de côté, et son code de récupération peut encore le rétablir plus tard.
- **Le fichier du coffre ne peut pas être lu** : il a été modifié ou endommagé. Les deux mêmes choix sont proposés.
- **Ce coffre a été créé par un Shellglow plus récent** : mettez Shellglow à jour pour l'ouvrir.
- **Le coffre n'a pas pu être vérifié** : sous Linux, votre trousseau est peut-être encore verrouillé ; sous Windows, le système n'a pas pu répondre à ce moment-là. Déverrouillez le trousseau, puis saisissez le mot de passe principal ou appuyez sur **Réessayer** dans **Paramètres**, **Coffre**.
- Sous macOS, le même message peut signifier que le trousseau de session n'a pas laissé entrer Shellglow, par exemple après **Refuser** : quittez Shellglow, rouvrez-le et choisissez **Toujours autoriser** quand macOS le demande. Sur tout système, il peut aussi signifier que le fichier du coffre n'a pas pu être lu, par exemple parce que le disque qui le contient a signalé une erreur ; rouvrir n'y change alors rien, vérifiez ce disque.
- **Le fichier du coffre a disparu** pendant que Shellglow était verrouillé : remettez-le en place, puis saisissez le mot de passe principal, ou utilisez le code de récupération.

Si le problème persiste, voir [Dépannage](#trouble).

@index: autre compte; coffre endommagé; coffre ne peut pas être vérifié; Shellglow plus récent; trousseau verrouillé; problèmes de coffre
