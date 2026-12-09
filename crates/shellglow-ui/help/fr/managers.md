# Gestionnaires de mots de passe {#managers}

Si vous gardez déjà vos mots de passe dans un gestionnaire de mots de passe, Shellglow peut s'en servir pour s'identifier sur vos hôtes. Il fonctionne avec **1Password**, **Proton Pass**, **Passbolt**, **Bitwarden** et **KeePassXC**. LastPass et Keeper ne peuvent pas encore être connectés : voir [LastPass et Keeper](#managers-others).

- Les identifiants correspondants sont proposés quand vous vous connectez à un hôte, et un hôte peut être lié à l'un d'eux. Voir [Identifiants proposés à la connexion](#managers-logins).
- Les mots de passe ne sont lus que lorsqu'ils sont nécessaires, ne sont jamais affichés et ne parviennent jamais aux programmes d'IA.
- Un hôte lié à un gestionnaire de mots de passe ne garde que l'emplacement du mot de passe (une référence), jamais le mot de passe lui-même.

#### En activer un

Ouvrez **Paramètres**, puis **Gestionnaires de mots de passe** (juste sous **Coffre**). Chaque gestionnaire a un interrupteur et une ligne qui indique son état :

- **Prêt. Ses identifiants sont proposés quand vous vous connectez à un hôte auquel ils correspondent.** : il fonctionne.
- **Non installé** : son programme en ligne de commande est introuvable. Installez-le, puis revenez.
- **Installé, mais non identifié** : identifiez-vous avec ce programme, puis revenez.
- **Pas encore connecté** : Passbolt et Bitwarden ont besoin de votre compte, et KeePassXC de votre accord. Appuyez sur **Se connecter**.

Les pages suivantes indiquent ce dont chacun a besoin. Un gestionnaire désactivé est laissé tranquille : Shellglow ne lance aucun de ses programmes, ne contacte aucun de ses serveurs et ne lit aucun de ses fichiers.

#### Combien de temps les mots de passe sont conservés

**Garder les mots de passe des gestionnaires de mots de passe**, dans **Paramètres**, **Coffre**, est le nombre de secondes pendant lesquelles un mot de passe lu dans un gestionnaire reste en mémoire, pour ne pas être redemandé. À 0 (le réglage de départ), il est lu à chaque fois. Il est effacé quand Shellglow se verrouille ou se ferme, et n'est jamais écrit nulle part.

Votre organisation peut choisir quels gestionnaires peuvent être utilisés, ou en imposer un.

@index: gestionnaires de mots de passe; 1Password; Proton Pass; Passbolt; Bitwarden; KeePassXC; Garder les mots de passe des gestionnaires de mots de passe

## 1Password {#managers-1password}

Shellglow lit 1Password au moyen du programme en ligne de commande de 1Password, **op**, que vous installez depuis 1Password. Shellglow ne s'identifie pas à votre place : c'est 1Password qui le fait.

1. Installez le programme en ligne de commande de 1Password (op).
2. Dans l'application 1Password, ouvrez **Paramètres**, **Développeur**, et activez **Intégrer avec 1Password CLI**. Ou exécutez **op signin** dans un terminal.
3. Dans Shellglow, ouvrez **Paramètres**, **Gestionnaires de mots de passe** et activez **1Password**.

Quand la ligne indique **Prêt**, les identifiants de 1Password sont proposés quand vous vous connectez à un hôte dont ils contiennent l'adresse. On peut aussi donner à un hôte une référence à la main, comme **op://vault/item/password**.

1Password peut afficher sa propre demande d'approbation quand Shellglow lit un mot de passe. Shellglow ne garde rien de votre compte 1Password. Votre organisation peut limiter les comptes et les coffres 1Password utilisables.

Shellglow ne peut pas fournir op lui-même : les conditions de 1Password n'autorisent pas la redistribution de ses outils, et son SDK a besoin d'un composant de l'application 1Password qui n'est pas open source. op vient donc de 1Password, et la ligne dans **Paramètres** indique ce qui manque.

@index: 1Password; op; Intégrer avec 1Password CLI; op signin; op://

## Proton Pass {#managers-protonpass}

Shellglow lit Proton Pass au moyen de son programme en ligne de commande, **pass-cli**, que vous installez depuis Proton.

1. Installez le programme en ligne de commande de Proton Pass (pass-cli).
2. Exécutez **pass-cli login** dans un terminal et identifiez-vous.
3. Dans Shellglow, ouvrez **Paramètres**, **Gestionnaires de mots de passe** et activez **Proton Pass**.

Le programme de Proton Pass ne peut pas lister ses identifiants : ils ne sont donc pas proposés à la connexion. Sa ligne indique **Prêt. Il ne peut pas lister ses identifiants : donnez à un hôte sa référence (pass://…).** Saisissez la référence dans le champ **Référence du gestionnaire de mots de passe** de l'hôte : voir [Utiliser un gestionnaire dans un hôte](#managers-hosts).

Shellglow ne garde rien de votre compte Proton Pass. Votre organisation peut limiter les coffres utilisables.

#### Quand pass-cli est introuvable

Shellglow cherche pass-cli dans son PATH, dans les dossiers qu'utilise le programme d'installation de Proton (**%LOCALAPPDATA%\Programs\ProtonPass** sous Windows, **~/.local/bin** ou **/usr/local/bin** sous Linux), et dans le PATH tel que votre compte le définit actuellement : un programme installé après le démarrage de Shellglow est donc trouvé sans le redémarrer.

Si vous activez Proton Pass et que pass-cli est introuvable, **Installer le programme de Proton Pass** s'ouvre. Il affiche la commande de Proton pour cet ordinateur, telle que la donne sa [page d'installation](https://protonpass.github.io/pass-cli/get-started/installation/) :

- Windows : **Invoke-WebRequest -Uri https://proton.me/download/pass-cli/install.ps1 -OutFile install.ps1; .\install.ps1**
- Linux : **curl -fsSL https://proton.me/download/pass-cli/install.sh | bash**

**Copier la commande** la copie, et **Page d'installation** ouvre la page de Proton dans votre navigateur. **Installer pour moi** demande d'abord confirmation, puis ouvre un nouvel onglet de terminal qui exécute exactement cette commande (dans Windows PowerShell sous Windows, dans votre propre shell sous Linux) : vous voyez ainsi tout ce qu'elle fait et répondez à tout ce qu'elle demande. Elle télécharge le programme d'installation de Proton depuis proton.me et l'exécute avec les droits de votre compte. Shellglow ne l'exécute jamais à votre insu. Quand la commande de l'onglet se termine, Shellglow cherche de nouveau pass-cli ; **Vérifier à nouveau** fait de même à tout moment. Tant que pass-cli manque, la ligne de Proton Pass propose **Installer** pour rouvrir cette fenêtre.

Votre organisation peut masquer **Installer pour moi** ; la commande et la page restent affichées.

@index: Proton Pass; pass-cli; pass-cli login; pass://; référence; installer pass-cli; Installer pour moi; pass-cli introuvable

## Passbolt {#managers-passbolt}

Passbolt ne nécessite aucune installation : Shellglow s'identifie lui-même auprès de votre serveur Passbolt.

1. Dans **Paramètres**, **Gestionnaires de mots de passe**, activez **Passbolt**, puis appuyez sur **Se connecter**.
2. Dans **Connecter Passbolt**, choisissez **Passbolt Cloud** ou **Auto-hébergé**, et saisissez l'**Adresse** à laquelle vous ouvrez Passbolt dans votre navigateur (elle commence par https://). Si votre organisation a fixé l'adresse, elle est déjà remplie.
3. Choisissez votre fichier de clé privée avec **Choisir un fichier** : **passbolt-recovery-kit.asc** (téléchargé lors de la configuration de Passbolt) ou **passbolt_private.asc** (téléchargé depuis les clés de votre profil). Pas le kit de compte.
4. Saisissez la **Phrase secrète de cette clé** et appuyez sur **Se connecter**. Appuyer de nouveau pendant l'opération l'arrête.

La clé et sa phrase secrète sont conservées dans le [coffre](#vault) chiffré de Shellglow, et nulle part ailleurs. L'identification ne dure que tant que Shellglow est ouvert et déverrouillé. Rien n'est écrit sur votre serveur Passbolt.

Les comptes qui demandent une seconde étape (MFA) à l'identification ne sont pas encore pris en charge. **Changer de compte** en connecte un autre.

@index: Passbolt; Connecter Passbolt; clé privée; phrase secrète; passbolt-recovery-kit.asc; MFA; authentification à deux facteurs

## Bitwarden {#managers-bitwarden}

Shellglow lit Bitwarden au moyen du programme en ligne de commande de Bitwarden, **bw**. S'il n'est pas installé, **Obtenir le programme** dans la boîte de dialogue ouvre la page de Bitwarden qui le présente.

1. Dans **Paramètres**, **Gestionnaires de mots de passe**, activez **Bitwarden**, puis appuyez sur **Se connecter**.
2. Dans **Connecter Bitwarden**, choisissez **Bitwarden cloud (US)**, **Bitwarden cloud (UE)** ou **Auto-hébergé**. Pour votre propre serveur, saisissez son **Adresse** (commençant par https://).
3. Saisissez les deux parties de votre clé d'API personnelle dans **Clé d'API : client_id** et **Clé d'API : client_secret**. Vous les trouverez dans le coffre web de Bitwarden, sous Paramètres du compte > Sécurité > Clés > Clé d'API.
4. Saisissez votre **Mot de passe principal** Bitwarden et appuyez sur **Se connecter**.

La clé d'API et le mot de passe principal sont conservés dans le [coffre](#vault) chiffré de Shellglow. La clé qui ouvre votre coffre Bitwarden reste uniquement en mémoire et est effacée quand Shellglow se verrouille.

Si vous utilisez aussi bw vous-même : la connexion le déconnecte de tout autre compte et le dirige vers ce serveur.

@index: Bitwarden; bw; clé d'API; client_id; client_secret; Connecter Bitwarden; auto-hébergé

## KeePassXC {#managers-keepassxc}

KeePassXC ne nécessite aucune installation supplémentaire : Shellglow dialogue avec l'application KeePassXC de cet ordinateur comme le fait son extension de navigateur, et KeePassXC vous demande votre accord avant de donner quoi que ce soit.

1. Dans KeePassXC, ouvrez **Outils > Paramètres > Intégration aux navigateurs** et activez **Activer l'intégration aux navigateurs**. Il n'est pas nécessaire de cocher un navigateur.
2. Dans Shellglow, ouvrez **Paramètres**, **Gestionnaires de mots de passe** et activez **KeePassXC**. La connexion démarre aussitôt.
3. KeePassXC ouvre sa propre fenêtre pour demander s'il faut autoriser une nouvelle connexion. Donnez-lui un nom, comme Shellglow, et autorisez-la.

Quand la ligne indique **Prêt**, les entrées KeePassXC dont l'**URL** est l'adresse d'un hôte sont proposées quand vous vous connectez à cet hôte : **ssh://10.0.0.5** pour le port 22, ou **ssh://10.0.0.5:2222** pour un autre port. KeePassXC peut demander une fois de plus, dans sa propre fenêtre **Demande d'accès du navigateur**, avant de donner une entrée ; il peut mémoriser votre réponse. Shellglow attend cette réponse tant que l'identification est ouverte, et cesse d'attendre quand vous fermez l'identification ou son onglet.

- KeePassXC doit être ouvert. Si sa base de données est verrouillée, les identifiants ne sont pas listés et l'identification indique **KeePassXC est verrouillé : déverrouillez-le pour voir ses identifiants** ; quand un hôte lié à une entrée a besoin de son mot de passe, KeePassXC vous demande de le déverrouiller.
- Appuyer de nouveau sur **Se connecter** alors que Shellglow est déjà connecté ne fait que vérifier la connexion : KeePassXC n'est pas sollicité pour une deuxième connexion.
- KeePassXC ne peut pas lister toutes ses entrées : on ne peut donc pas les rechercher par nom, elles sont demandées un hôte à la fois.
- Ce que KeePassXC a donné à Shellglow pour le reconnaître est conservé dans le [coffre](#vault) chiffré de Shellglow, nulle part ailleurs. Désactiver **KeePassXC** l'oublie. Pour retirer aussi l'accès de Shellglow dans KeePassXC, supprimez la connexion dans les paramètres de la base de données de KeePassXC, sous **Intégration aux navigateurs**.

KeePassXC peut aussi transmettre des clés SSH à l'agent SSH de votre ordinateur (ses paramètres **Agent SSH**). Shellglow utilise ces clés sans être connecté à KeePassXC : activez **Utiliser l'agent SSH** pour l'hôte. Voir [S'identifier](#hosts-sign-in).

@index: KeePassXC; Intégration aux navigateurs; Activer l'intégration aux navigateurs; ssh://; Agent SSH; KeePassXC verrouillé

## LastPass et Keeper {#managers-others}

Ceux-ci ne peuvent pas encore être connectés.

- **LastPass** : l'interface de LastPass destinée aux applications gère les utilisateurs d'une entreprise, pas les identifiants de ses coffres. Le programme en ligne de commande de LastPass lit les identifiants, mais pas sous Windows. En attendant, donnez à un hôte son mot de passe dans le [coffre](#vault) de Shellglow, ou déplacez vos identifiants SSH vers l'un des gestionnaires ci-dessus.
- **Keeper** : le Secrets Manager de Keeper, dans lequel lisent les applications, est réservé aux comptes Keeper Business, et un administrateur doit d'abord le configurer. Il pourrait arriver plus tard pour ces comptes.

@index: LastPass; Keeper; Keeper Secrets Manager

## Identifiants proposés à la connexion {#managers-logins}

Quand un hôte demande sous quel nom s'identifier, Shellglow cherche dans vos gestionnaires de mots de passe connectés les identifiants conservés pour l'adresse de cet hôte. S'il en trouve, la question d'identification les affiche, par exemple **De Passbolt : Web server (admin)**, avec en premier les identifiants pour le nom d'utilisateur de l'hôte.

- Choisissez-en un pour vous identifier avec. Le mot de passe est lu et transmis à la connexion sans être affiché.
- Activez **Lier cet hôte à l'identifiant que je choisis** pour que l'hôte l'utilise de lui-même la fois suivante. Seul l'emplacement du mot de passe est enregistré, jamais le mot de passe.
- Ou saisissez vous-même le nom d'utilisateur et le mot de passe, sous **Ou saisissez-les :**.

Les adresses sont comparées uniquement par nom d'hôte ou adresse IP : le nom d'utilisateur, le port et le chemin dans l'adresse enregistrée n'ont pas d'importance, et 10.0.0.1 ne correspond jamais à 10.0.0.10.

1Password, Passbolt et Bitwarden peuvent lister leurs identifiants ; Proton Pass ne le peut pas. KeePassXC n'est interrogé que sur l'adresse de l'hôte lui-même, comme indiqué plus haut. Les listes ne contiennent que des noms, sont conservées une minute au plus et sont oubliées quand Shellglow se verrouille.

@index: identifiants; s'identifier avec un gestionnaire de mots de passe; Lier cet hôte à l'identifiant que je choisis; identifiants correspondants; De Passbolt

## Utiliser un gestionnaire dans un hôte {#managers-hosts}

Dans l'éditeur d'hôte (voir [Ajouter un hôte](#hosts-add)), un hôte sans mot de passe peut en prendre un dans un gestionnaire de mots de passe :

- Appuyez sur **Utiliser un identifiant d'un gestionnaire de mots de passe**. Les identifiants conservés pour l'adresse de l'hôte sont listés. Pour en trouver un autre, tapez dans **Rechercher tous les identifiants par nom**. Choisissez-en un, puis enregistrez l'hôte.
- Ou, sous **Accès**, saisissez une référence dans **Référence du gestionnaire de mots de passe**, comme **op://vault/item/password** pour 1Password ou **pass://share/item/field** pour Proton Pass.

Dès lors, l'hôte s'identifie de lui-même avec cet identifiant. Si vous changez le mot de passe dans le gestionnaire, Shellglow utilise le nouveau la fois suivante.

Les hôtes gérés par votre organisation ne peuvent pas être liés. Votre organisation peut aussi n'autoriser que certains gestionnaires pour les hôtes.

@index: Référence du gestionnaire de mots de passe; Utiliser un identifiant d'un gestionnaire de mots de passe; Rechercher tous les identifiants par nom; mot de passe de l'hôte; référence
