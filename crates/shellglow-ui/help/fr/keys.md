# Clés et identités {#keys}

La page **Clés**, intitulée **Clés et identités** en haut, rassemble tout ce que Shellglow utilise pour prouver qui vous êtes, ainsi que les serveurs qu'il a appris à reconnaître. Ouvrez-la depuis la barre de gauche.

Elle comporte quatre parties :

- **Clés** : vos clés SSH. Une clé vous identifie sans mot de passe. Voir [Créer une clé](#keys-make) et [Importer une clé](#keys-import).
- **Identités** : des noms d'utilisateur enregistrés avec leurs mots de passe, que plusieurs hôtes peuvent partager. Voir [Identités](#keys-signins).
- **Serveurs connus** : les serveurs dont vous avez accepté l'identité. Voir [Serveurs connus](#keys-known).
- **Gestionnaires de mots de passe** : si les gestionnaires de mots de passe que vous utilisez sont joignables. Voir [Les gestionnaires de mots de passe sur cette page](#keys-managers).

Les parties secrètes, comme les clés privées et les mots de passe, restent dans le coffre chiffré de Shellglow ou dans votre gestionnaire de mots de passe. Elles ne sont jamais affichées sur cette page. Voir [Le coffre](#vault).

@index: clés; clés SSH; identités; Clés et identités; serveurs connus; identifiants

## Créer une clé {#keys-make}

Pour créer une nouvelle clé SSH :

1. Appuyez sur **Nouvelle clé** en haut de la page **Clés**.
2. Saisissez un **Nom**, pour pouvoir la reconnaître plus tard (par exemple, Portable du travail).
3. Choisissez un **Type** : **Ed25519** (le premier, et un bon choix pour presque tout le monde), **ECDSA P-256**, **ECDSA P-384**, **ECDSA P-521** ou **RSA 4096**. Ne choisissez RSA que pour un ancien serveur qui n'accepte rien d'autre.
4. Si vous le souhaitez, saisissez une **Phrase secrète (facultatif)**. Elle verrouille la clé : une copie de celle-ci est inutile sans la phrase secrète.
5. Appuyez sur **Créer la clé**.

La nouvelle clé apparaît dans la liste **Clés**, avec son type et son empreinte (un code court qui l'identifie). Sa partie privée va dans le coffre ; seule la partie publique est conservée en clair.

Ensuite, installez la clé sur les serveurs auxquels vous voulez vous identifier : voir [Installer une clé sur un hôte](#keys-send). Puis choisissez-la dans le champ **Clé** de l'hôte : voir [Ajouter un hôte](#hosts-add).

Pour supprimer une clé, appuyez sur **Supprimer** à côté d'elle. Un message propose d'annuler l'opération pendant quelques instants.

@index: nouvelle clé; créer une clé; générer une clé; Ed25519; RSA; ECDSA; phrase secrète; empreinte

## Importer une clé {#keys-import}

Si vous avez déjà un fichier de clé privée SSH, par exemple créé avec ssh-keygen, vous pouvez l'importer.

1. Appuyez sur **Importer une clé** en haut de la page **Clés**.
2. Choisissez le fichier de clé privée (pas celui qui se termine par .pub).

La clé prend le nom du fichier, et sa partie privée est stockée dans le coffre. Le fichier d'origine reste où il était.

Une clé protégée par une phrase secrète reste protégée : Shellglow demande la phrase secrète quand la clé est utilisée. Comme la clé est verrouillée, Shellglow ne peut pas lire sa partie publique lors de l'importation : sa ligne dans la liste n'affiche donc pas d'empreinte, et copier sa clé publique ou l'installer sur un hôte ne fonctionnera pas. Pour une telle clé, utilisez le fichier .pub qui l'accompagnait.

@index: importer une clé; fichier de clé privée; ssh-keygen; id_ed25519; id_rsa; phrase secrète

## Copier la clé publique {#keys-copy}

La partie publique d'une clé peut être partagée sans risque : c'est ce dont un serveur a besoin pour accepter la clé.

Pour la copier, appuyez sur **Copier la clé publique** à côté de la clé, ou cliquez simplement sur la ligne de la clé. La clé publique est maintenant dans le presse-papiers sous forme d'une ligne de texte, prête à être collée dans le fichier authorized_keys d'un serveur, dans un panneau de contrôle web, ou dans un message à la personne qui s'occupe du serveur.

Pour que Shellglow installe plutôt la clé sur un serveur à votre place, voir [Installer une clé sur un hôte](#keys-send).

@index: copier la clé publique; clé publique; authorized_keys; presse-papiers; partager une clé

## Installer une clé sur un hôte {#keys-send}

Shellglow peut ajouter une clé à un serveur pour vous, afin que vous puissiez ensuite vous identifier avec elle.

1. Appuyez sur **Installer sur un hôte** à côté de la clé.
2. Dans la fenêtre qui s'ouvre (intitulée **Se connecter**), saisissez le nom d'un hôte enregistré, exactement comme il apparaît dans votre liste d'hôtes, ou son adresse.
3. Appuyez sur OK.

Shellglow se connecte à cet hôte de la façon habituelle (avec son mot de passe, par exemple) et ajoute la clé publique au fichier .ssh/authorized_keys de votre dossier personnel sur cet hôte. Il crée le dossier et le fichier si nécessaire, avec des permissions que vous seul pouvez lire, et n'ajoute pas la clé deux fois. Une fois terminé, vous voyez **Clé ajoutée à** suivi du nom de l'hôte.

Si le nom ne correspond à aucun hôte enregistré, rien ne se passe. Cela fonctionne pour les serveurs qui utilisent un shell de type Unix, comme Linux, BSD ou macOS.

@index: installer sur un hôte; installer une clé; copier la clé sur le serveur; ssh-copy-id; authorized_keys

## Identités {#keys-signins}

Une identité est un nom d'utilisateur avec son mot de passe, enregistrés une fois et utilisés par autant d'hôtes que vous voulez. Quand le mot de passe change, vous le modifiez à un seul endroit.

Pour en ajouter une, appuyez sur **Nouvelle identité** et remplissez :

- **Nom** : comment elle s'appelle dans les listes. S'il reste vide, le nom d'utilisateur est utilisé.
- **Nom d'utilisateur** : le nom avec lequel s'identifier.
- **Mot de passe, ou une référence comme op://vault/item/password** : soit le mot de passe lui-même, qui va dans le coffre de Shellglow, soit une référence à l'endroit où il se trouve dans votre gestionnaire de mots de passe. Vous pouvez le laisser vide.

Appuyez sur **Enregistrer**. L'identité apparaît sous **Identités**, avec son nom d'utilisateur. Pour l'utiliser, choisissez-la dans le champ **Identité** d'un hôte (voir [Ajouter un hôte](#hosts-add)).

Appuyez sur **Supprimer** à côté d'une identité pour l'effacer ; un message propose d'annuler. Pour les gestionnaires de mots de passe, voir [Gestionnaires de mots de passe](#managers).

@index: identités; nouvelle identité; identifiants; mot de passe enregistré; nom d'utilisateur; référence de mot de passe

## Serveurs connus {#keys-known}

La première fois que vous vous connectez à un serveur, Shellglow affiche son empreinte et demande s'il faut lui faire confiance. Quand vous répondez oui, le serveur est ajouté aux **Serveurs connus**, avec son nom et son empreinte. La fois suivante, Shellglow vérifie que le serveur a toujours la même clé, ce qui vous protège de quelqu'un qui se ferait passer pour lui.

Si la clé d'un serveur connu change, Shellglow vous avertit et ne se connecte pas sans votre accord. Une clé peut changer pour une bonne raison (le serveur a été réinstallé) ou une mauvaise : vérifiez donc auprès de la personne qui le gère. Voir [Problèmes de connexion](#trouble-connect).

Appuyez sur **Oublier** à côté d'un serveur pour le retirer de la liste ; un message propose d'annuler. La connexion suivante redemande alors, comme lors de la première visite. Faites-le quand vous savez qu'un serveur a été reconstruit et que sa clé a changé.

@index: serveurs connus; hôtes connus; known hosts; clé du serveur; clé d'hôte; empreinte; oublier un serveur

## Les gestionnaires de mots de passe sur cette page {#keys-managers}

Le panneau **Gestionnaires de mots de passe**, en bas à droite, affiche chaque gestionnaire de mots de passe activé, avec une coche quand Shellglow peut le joindre et un signe d'avertissement quand il ne le peut pas, plus une courte note qui explique pourquoi.

Si aucun n'est configuré, il indique **Aucun n'est configuré.** et propose **En configurer un dans les Paramètres**. Sinon, le bouton indique **Modifier dans les Paramètres**. Les deux ouvrent les paramètres des gestionnaires de mots de passe.

La façon de connecter 1Password, Bitwarden, Passbolt et d'autres est expliquée dans [Gestionnaires de mots de passe](#managers).

@index: gestionnaires de mots de passe; 1Password; Bitwarden; Passbolt; Modifier dans les Paramètres
