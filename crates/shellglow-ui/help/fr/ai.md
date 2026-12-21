# Accès IA {#ai}

L'accès IA permet à un programme d'IA, comme Claude Code, Claude Desktop, Codex, Cursor ou VS Code, de travailler sur vos hôtes par l'intermédiaire de Shellglow. Il est désactivé tant que vous ne l'activez pas, et vous gardez le contrôle : rien n'est autorisé tant que vous ne donnez pas de règle, et vous pouvez tout arrêter d'un coup.

Ouvrez la page **Accès IA** depuis la barre de gauche. Quand il est activé, la barre indique **Accès IA : activé**, avec le nombre de questions qui vous attendent.

#### Ce qu'un programme d'IA peut faire

Avec votre permission, un programme d'IA peut :

- lister vos hôtes et les sessions ouvertes, et lire ce qu'affiche un terminal ;
- exécuter une commande, taper dans une session ou exécuter un extrait ;
- ouvrir et fermer des sessions, et démarrer ou arrêter des redirections de ports ;
- lister, lire, écrire, envoyer, récupérer et supprimer des fichiers sur un hôte.

Ces actions sont de trois sortes : les outils qui se contentent de consulter, les outils qui agissent (commandes, saisie, sessions, redirections) et les outils qui déplacent ou suppriment des fichiers. Un onglet utilisé par un programme d'IA est marqué **Utilisé par** suivi du nom du programme.

#### Trois choses que vous réglez

Trois choses se règlent séparément, et aucune ne change une autre :

- Les [règles](#ai-rules) disent ce qu'un programme d'IA peut faire : sur quels hôtes, avec quels outils, quelles commandes et quels fichiers.
- Un [profil](#ai-profile) dit à quelle fréquence la question vous est posée dans le cadre de ces règles. Il n'autorise jamais rien que les règles n'autorisent pas.
- [Où travaillent les programmes d'IA](#ai-where) dit ce que vous en voyez : un onglet que vous pouvez suivre, ou seulement le journal.

Le programme d'IA prévoit ce qu'il va faire. Shellglow décide si chaque étape peut avoir lieu, vous pose la question quand il le doit, et la consigne. Ce n'est pas l'Assistant IA, qui se contente de suggérer quoi taper : voir [Assistant IA](#settings-assist).

#### Ce qu'il ne peut jamais faire

- Lire vos mots de passe, vos clés ou quoi que ce soit dans le [coffre](#vault). Un appel qui désigne un secret enregistré est refusé, et après le troisième appel de ce genre, l'accès IA se désactive de lui-même.
- Lire les clés privées, les gestionnaires de mots de passe et les secrets du système sur un hôte : **Les clés privées, les gestionnaires de mots de passe et les secrets du système sont toujours refusés.**
- Faire quoi que ce soit pendant que Shellglow est verrouillé.

Activez l'accès IA avec **Activer** en haut de la page, puis [connectez un programme](#ai-connect) et [donnez-lui des règles](#ai-rules).

@index: accès IA; programmes d'IA; intelligence artificielle; MCP; assistants; ce que l'IA peut faire; Claude; Activer; trois choses que vous réglez

## Connecter un programme d'IA {#ai-connect}

1. Sur la page **Accès IA**, appuyez sur **Ajouter un programme d'IA**.
2. Sous **Trouvés sur cet ordinateur**, appuyez sur **Se connecter** à côté du programme. Shellglow s'inscrit dans les paramètres de ce programme.
3. Faites charger Shellglow par le programme, comme Shellglow vous l'indique alors.

Ce dont chaque programme a besoin avant de charger Shellglow :

- **Claude Desktop** et **LM Studio** doivent être redémarrés : quittez-les complètement et rouvrez-les. Fermer la fenêtre ne suffit pas pour les programmes qui restent dans la zone de notification, comme Claude Desktop : quittez-les aussi depuis la zone de notification. Sous macOS, c'est la barre des menus.
- **Cursor**, **Windsurf** et **VS Code** doivent recharger leur fenêtre (dans VS Code, la commande **Developer: Reload Window**), ou être fermés puis rouverts.
- **Claude Code**, **Codex** et **Gemini CLI** ont besoin d'une nouvelle session : une session déjà en cours ne voit pas Shellglow.

Shellglow trouve Claude Code, Claude Desktop, Codex, Cursor, Gemini CLI, LM Studio, VS Code et Windsurf. Pour tout autre programme, utilisez **Un autre programme** : **Copier la commande** copie la commande qu'il doit exécuter, à coller dans les paramètres de ce programme.

Les programmes que vous avez connectés sont listés sous **Programmes d'IA**, chacun avec son état :

- **Configuré, pas encore connecté** : Shellglow figure dans ses paramètres, mais le programme ne s'est pas présenté depuis le démarrage de Shellglow. Redémarrez le programme, rechargez sa fenêtre ou démarrez une nouvelle session, comme l'indique la ligne.
- **Connecté** : il s'est présenté et peut utiliser Shellglow.

La page se met à jour tant qu'elle est ouverte : un programme qui se présente affiche aussitôt **Connecté**, et les nouvelles entrées apparaissent dans le **Journal d'audit IA**, sans qu'il soit nécessaire de quitter la page et d'y revenir.

Claude Code, Codex et Gemini CLI sont trouvés grâce à leur dossier de paramètres ou au programme lui-même : dans le PATH, là où npm et vos propres installations placent les programmes, ou (pour Codex) dans l'application Codex du Microsoft Store. L'Assistant IA les trouve de la même manière.

**Déconnecter** retire Shellglow des paramètres de ce programme ; son ancienne clé n'ouvre alors plus rien.

Connecter un programme déjà connecté lui donne une nouvelle clé. Si vous annulez pendant l'opération, le programme reste connecté, mais avec la nouvelle clé : Shellglow indique **Toujours connecté, avec une nouvelle clé**.

#### Une clé pour chaque programme

**Chaque programme reçoit sa propre clé, pour pouvoir avoir ses propres règles.** Shellglow ne conserve qu'une empreinte de la clé. Un programme configuré à la main, sans clé, ne reçoit que les règles faites pour **Tous les programmes d'IA**.

Seuls les programmes exécutés sous votre compte sur cet ordinateur peuvent atteindre Shellglow : sous Windows, Linux et macOS, les autres comptes du même ordinateur sont refusés par le système lui-même.

Les assistants que vous utilisez dans un navigateur web se connectent autrement : voir [Assistants sur le web](#ai-web).

@index: connecter un programme d'IA; Ajouter un programme d'IA; Claude Code; Claude Desktop; Cursor; VS Code; Codex; Déconnecter

## Questions d'approbation {#ai-approvals}

Quand un programme d'IA veut faire quelque chose pour lequel vos règles disent de demander, une question apparaît sous **En attente de vous** sur la page **Accès IA**. Si vous êtes sur une autre page, un bandeau l'affiche là, avec **Ouvrir Accès IA**. Si Shellglow n'est pas au premier plan, le système affiche une notification (désactivez-la avec **Me prévenir quand un programme d'IA attend** dans **Paramètres**, **Accès IA**). La notification nomme le programme d'IA, sous le nom que Shellglow lui connaît d'après sa clé (jamais un nom que le programme se donne lui-même ; **Un programme d'IA** quand Shellglow ne peut pas le savoir), et l'hôte, tel qu'il est enregistré dans Shellglow, mais jamais ce que le programme veut exécuter. Elle ne répond jamais à rien : elle ne fait que mettre Shellglow au premier plan.

Chaque question dit qui demande et où (par exemple **Claude Code veut faire ceci sur web-1**), pourquoi la question est posée, et affiche la commande entière, quelle que soit sa longueur. Qui demande, c'est le nom sous lequel Shellglow connaît le programme, d'après sa clé ; si le programme se présente sous un autre nom, celui-ci suit, comme dans **Claude Code (dit : …)**, et le journal d'activité l'écrit entre guillemets, comme dans Claude Code ("…"), coupé à 64 caractères. Quand l'hôte n'est plus enregistré, aucun hôte n'est nommé. Lisez-la, puis :

- **Non** la refuse.
- **Autoriser une fois** autorise cette seule fois.
- **Toujours autoriser**, proposé uniquement pour une commande complète sur un hôte enregistré, autorise **cette commande exacte, sur cet hôte, de ce programme, à partir de maintenant**. Une commande qui diffère d'un seul caractère est de nouveau soumise à la question.

Quand la liste des questions change, les boutons attendent un instant avant de pouvoir être pressés, pour que vous n'autorisiez rien par accident.

La fréquence des questions dépend du [profil](#ai-profile). Une question peut aussi demander où une commande doit être affichée : voir [Où travaillent les programmes d'IA](#ai-where).

#### Toujours autorisés

Les commandes que vous avez autorisées définitivement sont listées sous **Toujours autorisés** sur la même page, chacune avec **Retirer**.

Les questions de plus de 16 Ko ou de 400 lignes sont refusées sans être posées, car personne ne peut les vérifier.

@index: approbation; autorisation; En attente de vous; Autoriser une fois; Toujours autoriser; Toujours autorisés; Retirer; notification; questions

## Règles {#ai-rules}

Les règles disent ce que les programmes d'IA peuvent faire. Elles se trouvent sur la page **Accès IA**, sous **Ce que les programmes d'IA peuvent faire**. Tant qu'il n'y en a aucune, rien n'est partagé.

Pour ajouter une règle, choisissez :

- **Où** : **Tous les hôtes**, un groupe (et les groupes qu'il contient) ou un hôte.
- **Combien** : **Consulter seulement** (rien n'est modifié), **Me demander à chaque fois** (chaque modification fait l'objet d'une question), **Demander une fois par session** (une question une fois, puis le même programme peut utiliser le même outil sur cet hôte jusqu'à la fermeture de sa session ou jusqu'à ce que Shellglow quitte) ou **Autoriser**.
- **Pour** : **Tous les programmes d'IA**, ou un seul programme.

Appuyez ensuite sur **Ajouter**. Supprimez une règle avec son bouton corbeille.

La règle la plus proche l'emporte : la règle d'un hôte passe avant celle de son groupe, et celle d'un groupe avant **Tous les hôtes**. Au même niveau, une règle pour un seul programme passe avant une règle pour tous les programmes. Certaines choses font toujours l'objet d'une question, quelle que soit la règle : les programmes lancés depuis l'extérieur des dossiers du système, et les commandes qui lisent des dossiers entiers.

#### Limites dans les Paramètres

**Paramètres**, **Accès IA** contient des limites qui s'appliquent à toutes les règles :

- **Permission IA maximale** : le maximum qu'une règle peut accorder. Elle vaut au départ **Demander à chaque fois** : une règle réglée sur **Autoriser** fait donc encore l'objet d'une question tant que vous ne la relevez pas.
- **Programmes d'IA autorisés**, **Hôtes que l'IA peut atteindre**, **Outils d'IA autorisés** et **Types d'outils d'IA autorisés**. Un programme que votre organisation exclut n'est pas proposé dans **Ajouter un programme d'IA**, et ses appels sont refusés.
- **Commandes que l'IA ne peut jamais exécuter** : un astérisque remplace n'importe quel texte. Une commande est vérifiée en entier et morceau par morceau : elle ne peut donc pas être cachée dans une autre.
- **Dossiers de cet ordinateur depuis et vers lesquels l'IA peut transférer** : vide signifie aucun.
- **Désactiver l'accès IA après (minutes)** : l'accès IA se désactive de lui-même au bout de cette durée.

Votre organisation peut seulement les rendre plus stricts.

Ce qu'un programme fait sans qu'on vous demande a ses propres limites : voir [Limites et mise en pause](#ai-limits).

@index: règles; Ce que les programmes d'IA peuvent faire; Consulter seulement; Me demander à chaque fois; Demander une fois par session; Permission IA maximale; Commandes que l'IA ne peut jamais exécuter; expiration

## Profils : à quelle fréquence la question vous est posée {#ai-profile}

Un profil dit à quelle fréquence Shellglow vous pose la question avant qu'un programme d'IA modifie quelque chose. Il agit dans le cadre de vos règles : il ne donne jamais à un programme un hôte, un outil, une commande ou un fichier que vos règles ne lui donnent pas. Les outils qui se contentent de consulter ne sont pas concernés, et ce qui est toujours refusé ou fait toujours l'objet d'une question le reste.

Choisissez le profil dans **Paramètres**, **Accès IA**, sous **Ce que les programmes d'IA font seuls** :

- **Assisté** : Vous examinez et approuvez les actions avant que l'IA n'apporte des modifications. Chaque modification que vos règles autorisent fait l'objet d'une question. Un oui donné plus tôt n'est pas réutilisé, ni **Toujours autoriser** ni un oui pour la session. Les deux sont conservés et comptent de nouveau avec un autre profil.
- **Semi-autonome** : L'IA peut effectuer seule les actions courantes approuvées et demande avant tout ce qui sort de ces permissions. Les commandes que vous avez toujours autorisées, et un oui donné pour la session, sont réutilisés. Une règle réglée sur **Autoriser** compte comme **Demander une fois par session**.
- **Entièrement autonome** : L'IA peut agir seule dans le cadre de vos permissions et des limites de sécurité configurées. Les règles comptent telles qu'elles sont écrites. Les [limites](#ai-limits) disent ce qu'un programme peut faire avant d'être mis en pause.

Un exemple : Claude Code a une règle réglée sur **Autoriser** sur web-01, et la **Permission IA maximale** vaut **Autoriser**. Avec **Assisté**, chaque commande fait l'objet d'une question. Avec **Semi-autonome**, la première utilisation d'un outil sur cet hôte fait l'objet d'une question, et les suivantes dans cette session non. Avec **Entièrement autonome**, aucune n'en fait l'objet. Si la **Permission IA maximale** reste sur **Demander à chaque fois**, la règle compte comme **Me demander à chaque fois** avec les trois profils.

Avant que **Entièrement autonome** soit choisi, Shellglow pose la question et montre ce qui se ferait alors sans demander, ce qui serait encore demandé, ce qui reste refusé, et les limites. Là où l'une de vos règles vaut pour un seul hôte, groupe ou programme, il dit ce que le profil y donne. Le premier profil que vous choisissez est demandé de la même façon, quel qu'il soit.

La même page résume, sous **Permissions**, ce que chaque programme d'IA peut faire sur chaque hôte. Tant que l'accès IA est désactivé, ce résumé et la question ci-dessus disent toujours ce que vos règles donnent, et disent d'abord qu'il est désactivé. Là où **Hôtes que l'IA peut atteindre** ou **Programmes d'IA autorisés** n'en nomme que certains, ils disent que les lignes ne valent que pour ceux-là.

#### Le profil qui compte

Pour un programme sur un hôte, c'est le profil que vous avez choisi qui compte, à trois exceptions près :

- Une règle qui couvre cet hôte et ce programme peut indiquer son propre profil. C'est alors le plus bas des deux qui compte, même quand une règle plus proche n'en indique aucun.
- Vous l'avez relevé pour un moment (voir plus bas).
- Votre organisation peut fixer le profil le plus élevé. Rien ne le dépasse.

Un terminal tenu par un programme d'IA indique, en bas, quel profil y compte. La question posée avant de partager un terminal l'indique aussi.

#### Relever un profil pour un moment

**Relever pour un moment…** donne à un programme un profil plus élevé sur un hôte enregistré, pendant quelques minutes. La durée la plus longue est celle de **Relever un profil pendant au plus (minutes)** dans **Paramètres**, **Accès IA** : 15 minutes au départ, et jamais plus de 60.

- Cela ne donne toujours rien que vos règles ne donnent pas, et ne dépasse jamais le profil le plus élevé de votre organisation. Là où vos règles ne laissent rien à modifier au programme sur cet hôte, il n'y a rien à relever, et Shellglow le dit.
- Relever de nouveau pour le même programme et le même hôte remplace le relèvement précédent.
- Il prend fin de lui-même quand la durée est écoulée. Il prend fin aussi quand vous appuyez sur **Terminer maintenant**, quand Shellglow est verrouillé, avec **Tout arrêter maintenant**, quand l'accès IA est désactivé ou activé, quand le programme est déconnecté ou reconnecté avec une nouvelle clé, quand vos règles ne laissent plus rien à modifier au programme sur cet hôte, quand l'hôte est supprimé, et quand Shellglow est fermé.
- **Terminer maintenant** arrête aussi les appels qui n'ont été effectués que grâce à lui.

Votre organisation peut interdire de relever un profil.

#### Si vous utilisiez déjà l'accès IA

Si vous utilisiez l'accès IA avant qu'il y ait des profils, rien ne change tout seul. Vos règles comptent comme avant : sans profil, sans limites, et les commandes s'exécutent sans être affichées (**Gestion des sessions d'IA** est réglé sur **En arrière-plan**). Shellglow le dit tant que vous n'avez pas choisi de profil. Dès que vous choisissez un profil, tout compte comme pour tout le monde : le profil, et les [limites](#ai-limits) à leurs valeurs dans les **Paramètres**. Jusque-là, une limite ne compte que si vous la définissez vous-même. Ce que votre organisation limite compte toujours. Choisir un profil y met fin pour de bon, c'est pourquoi Shellglow pose la question avant le premier choix : vous pourrez changer de profil plus tard, mais pas revenir à aucun profil.

Une chose vaut pour tout le monde, même si vous utilisiez déjà l'accès IA : un programme d'IA ne tape dans un terminal que vous avez ouvert qu'après que vous l'avez [partagé](#ai-share).

Si vous commencez à utiliser l'accès IA maintenant, vous commencez avec **Assisté**, les limites à leurs valeurs par défaut et les commandes affichées dans un onglet.

@index: profil; autonomie; Assisté; Semi-autonome; Entièrement autonome; Ce que les programmes d'IA font seuls; Relever pour un moment; Terminer maintenant; moins de questions

## Limites et mise en pause {#ai-limits}

Les limites bornent ce qu'un programme d'IA fait sans vous. Seules comptent les modifications pour lesquelles la question ne vous a pas été posée : une modification à laquelle vous avez dit oui n'est pas comptée. Consulter n'est jamais compté, limité ni mis en pause.

Chaque programme est compté séparément, tant que Shellglow est ouvert. Les programmes configurés à la main, sans clé, sont comptés ensemble.

Les limites se trouvent dans **Paramètres**, **Accès IA**, sous **Limites**. Appuyez sur **Modifier…** à côté de **Limites du travail en autonomie** pour les voir et les régler :

- **Durée pendant laquelle un programme d'IA peut travailler seul (minutes)** : 15 au départ. Elle commence à la première modification pour laquelle la question ne vous a pas été posée. Une fois écoulée, le programme est mis en pause à sa prochaine modification de ce genre.
- **Modifications qu'un programme d'IA peut faire pendant cette durée** : 50 au départ. Après ce nombre, le programme est mis en pause à la suivante.
- **Modifications qu'un programme d'IA peut faire en une minute** : 20 au départ. Les suivantes sont refusées jusqu'à ce que la minute ait de nouveau de la place. Le programme n'est pas mis en pause.
- **Modifications échouées de suite avant la mise en pause d'un programme d'IA** : 3 au départ. Une modification qui n'a pas pu être effectuée compte. Une commande qui s'est exécutée et a signalé une erreur ne compte pas. Un programme à qui il a été dit de réessayer dans un instant, par exemple tant que son terminal se connecte encore, ne compte pas non plus : cela ne consomme rien.
- **Hôtes qu'un programme d'IA peut modifier en même temps** : 1 au départ. Tant qu'il modifie quelque chose sur ce nombre d'hôtes, une modification sur un autre hôte est refusée. Pour cette limite, les modifications auxquelles vous avez dit oui comptent aussi. Un terminal sur cet ordinateur n'est sur aucun hôte : y taper n'est jamais refusé pour cette limite, et ne prend la place d'aucun hôte.

Votre organisation peut seulement les rendre plus strictes.

#### En pause

Un programme en pause ne peut rien modifier : chaque modification est refusée avant que la question vous soit posée, et le programme apprend pourquoi. Il peut toujours consulter. Ce qu'il a déjà lancé sur un serveur s'y poursuit.

Un programme est mis en pause quand il atteint une limite, quand vous appuyez sur **Mettre en pause**, ou quand vous appuyez sur **Arrêter** pour lui sur un hôte. Il reste en pause jusqu'à ce que vous appuyiez sur **Reprendre**, même après la fermeture et la réouverture de Shellglow. **Reprendre** n'est pas possible tant que l'accès IA est désactivé ou que Shellglow est verrouillé.

Après **Reprendre**, la prochaine modification du programme est jugée selon vos règles telles qu'elles sont à ce moment-là, et la durée et le compte repartent de zéro. Les comptes repartent aussi de zéro quand Shellglow est rouvert ; une pause ne prend pas fin de cette façon.

@index: limites; en pause; Mettre en pause; Reprendre; durée pendant laquelle un programme d'IA peut travailler seul; modifications en une minute; modifications échouées; hôtes en même temps

## Où travaillent les programmes d'IA {#ai-where}

**Gestion des sessions d'IA**, dans **Paramètres**, **Accès IA**, demande **Où les agents IA doivent-ils travailler ?** Votre choix décide de ce que vous voyez quand un programme d'IA exécute une commande ou un extrait. Cela ne change pas ce que le programme peut faire : toutes les vérifications sont faites d'abord, où que la commande soit affichée, et les limites comptent de la même façon.

- **En arrière-plan** : aucun onglet ne s'ouvre. La commande figure dans [le journal](#ai-record).
- **Terminal dédié** (par défaut) : ce que la commande affiche apparaît, à mesure que cela arrive, dans un onglet qui porte le nom de l'hôte et du programme, par exemple **web-01 · Claude Code**.
- **Me demander** : une question demande où la commande doit travailler, dans un onglet ou en arrière-plan. Quand la commande fait de toute façon l'objet d'une question, c'est la même. La réponse peut être conservée pour ce programme sur cet hôte, et retirée plus tard sous **Options des terminaux d'IA**, **Réponses mémorisées**, sur la même page. Une réponse conservée ne compte que tant que **Me demander** est choisi. Elle disparaît quand le programme est déconnecté ou que l'hôte est supprimé.

Votre organisation peut retirer des façons de travailler, par exemple pour que chaque commande soit affichée.

#### Une vue n'est pas un terminal

L'onglet qui affiche les commandes d'un programme d'IA est une vue. Elle affiche ; ce n'est pas un shell.

- On ne peut rien y taper, et elle n'a pas d'invite.
- Chaque commande s'exécute une fois, seule, et le programme d'IA reçoit la même réponse que lorsque rien n'est affiché : la sortie, la sortie d'erreur et le code de sortie. Rien ne passe d'une commande à la suivante.
- Elle affiche le texte et les couleurs que le serveur a envoyés. Un titre ou une séquence semblable qu'une commande commence sans jamais la terminer s'arrête à la fin de sa ligne, et le texte marqué comme masqué est affiché : ni l'un ni l'autre ne cache ce que la commande affiche. Les lignes de Shellglow lui-même, qui disent quel programme exécute quoi et comment cela s'est terminé, sont plus pâles et mises à part. Une commande peut afficher du texte qui leur ressemble : ce qui s'est réellement exécuté, et comment cela s'est terminé, figure dans [le journal](#ai-record).
- Vous voyez ce que le serveur a envoyé. Dans la copie du programme d'IA, tout ce qui ressemble à un secret est remplacé, comme toujours.
- On ne peut ni la partager ni y prendre la main. Un programme d'IA ne la trouve pas parmi les sessions ouvertes.
- Une commande qui devrait être affichée et ne peut pas l'être n'est pas exécutée.

Quand **Réutiliser le même terminal d'IA** est activé, un programme garde une vue par hôte ; il peut en avoir huit au plus. Pour un neuvième hôte, la vue restée le plus longtemps sans activité se ferme pour faire de la place. Quand **Garder les vues d'IA ouvertes ensuite** est désactivé, une vue se ferme cinq minutes après la fin de sa dernière commande.

#### Un terminal propre au programme

Quand un programme d'IA ouvre une session, il reçoit un vrai terminal dans un onglet à lui, quel que soit le choix ci-dessus. Il y tape, et vous pouvez le regarder faire et [prendre la main](#ai-step-in). Un programme peut en avoir huit au plus. Quand **Réutiliser le même terminal d'IA** est activé, il reçoit celui qu'il a déjà sur cet hôte. Si les journaux de session sont activés, un tel terminal est enregistré comme n'importe quel autre : voir [Journaux de session](#logs).

Avec **Me demander**, la question sur une nouvelle session propose aussi les terminaux que vous avez ouverts sur cet hôte et qui peuvent être [partagés](#ai-share). Chacun est proposé sous la forme **Partager mon terminal « … » avec lui** : en choisir un le partage. Le programme lit ce que ce terminal affiche, et lui seul y tape jusqu'à ce que vous preniez la main. Deux terminaux qui portent le même nom disent aussi dans quel onglet ils se trouvent. Un terminal choisi ainsi n'est jamais conservé comme réponse.

Un nouvel onglet pour un programme d'IA s'ouvre à côté des vôtres et le clavier reste où il est, sauf si **Passer à un nouveau terminal d'IA quand il s'ouvre** est activé.

@index: où travaillent les programmes d'IA; En arrière-plan; Terminal dédié; Me demander; vue; terminal d'IA; regarder un programme d'IA travailler; Garder les vues d'IA ouvertes ensuite; Réutiliser le même terminal d'IA

## Qui un terminal écoute {#ai-share}

Un terminal n'écoute qu'un côté à la fois : vous, ou un programme d'IA. Quand un programme tient un terminal, son onglet dit lequel.

Tant qu'un programme tient un terminal, ce que vous y tapez, collez ou envoyez n'est pas envoyé, et n'est pas gardé pour être envoyé plus tard. Cela vaut aussi pour les extraits, les macros, les scripts et la saisie dans plusieurs volets. Shellglow vous le dit et propose **Prendre la main**. Vous pouvez toujours faire défiler, sélectionner, copier et rechercher. Ce qu'un hôte tape de lui-même à la connexion (**Exécuter à la connexion** et **Macro à la connexion**) est tapé malgré tout, et le programme attend que ce soit terminé.

Un programme d'IA ne tape que dans un terminal qu'il tient : un terminal qu'il a ouvert, ou un terminal que vous avez partagé avec lui. Il ne peut ni taper dans un terminal tenu par un autre programme ni le fermer. Il ne ferme sans question qu'un terminal qu'il a ouvert lui-même ; la fermeture d'un des vôtres fait toujours l'objet d'une question, même si vous l'avez partagé avec lui.

#### Partager un terminal

Pour laisser un programme d'IA taper dans un terminal que vous avez ouvert, choisissez **Partager avec un agent IA…** dans le menu de l'onglet, et confirmez. Shellglow demande à chaque fois. Ce que le programme avait encore demandé à y taper est abandonné : il l'envoie de nouveau.

Un programme peut aussi le demander. Quand il veut taper dans un de vos terminaux, la question dit qu'un oui partage le terminal avec lui, et montre ce qu'il veut taper. Son oui est **Partager et taper**. Cette question est posée quoi que vos règles autorisent, et **Toujours autoriser** n'est pas proposé.

Le partage donne au programme ce seul terminal. Ce qu'il y tape reste vérifié selon vos règles, ligne par ligne, et vos règles doivent permettre à ce programme de taper sur cet hôte.

Un terminal ne peut pas être partagé :

- tant qu'il demande un mot de passe ;
- tant qu'un programme en plein écran, comme un éditeur, y est ouvert ;
- tant que quelque chose que vous avez tapé n'a pas été envoyé ;
- tant qu'il n'est pas connecté, ou qu'il ne fait qu'afficher ;
- tant que **Taper dans tous les volets** est activé, dans n'importe quel onglet ;
- tant qu'un autre programme d'IA le tient ;
- quand **Me laisser partager mes terminaux avec des programmes d'IA** est désactivé dans **Paramètres**, **Accès IA**.

Rien n'est tapé dans le terminal pour le savoir. Une fois que vous avez repris un terminal, le programme ne peut plus le redemander : partagez-le de nouveau depuis le menu de l'onglet.

@index: partager un terminal; Partager avec un agent IA; qui un terminal écoute; un programme d'IA tient un terminal; la saisie n'est pas envoyée; Me laisser partager mes terminaux avec des programmes d'IA

## Mettre en pause, prendre la main et arrêter {#ai-step-in}

Vous pouvez intervenir à tout moment :

- **Mettre en pause** : un programme, partout. Il ne modifie plus rien jusqu'à ce que vous appuyiez sur **Reprendre**. Il peut toujours consulter. Un programme est reconnu à sa clé : s'il se connecte sans elle, il compte comme un programme configuré à la main, n'est pas mis en pause avec le premier et n'obtient que les règles faites pour **Tous les programmes d'IA**.
- **Reprendre** : laisse un programme en pause continuer. Sa prochaine modification est jugée comme n'importe quelle autre. Un bouton **Reprendre** qui vient d'apparaître, là où **Mettre en pause** se trouvait un instant plus tôt ou dans une liste qui vient de changer, n'agit pas au premier appui : Shellglow le dit, et vous appuyez de nouveau. Voir [Limites et mise en pause](#ai-limits).
- **Prendre la main** : un terminal. Il vous écoute de nouveau aussitôt. Les appels du programme concernant ce terminal sont annulés, avec toute question à leur sujet. Le programme ne retrouve le terminal que si vous le partagez de nouveau.
- **Arrêter** : un programme sur un hôte. Ses appels sur cet hôte sont annulés, les terminaux qu'il y tient redeviennent les vôtres, et le programme est mis en pause. Dans un terminal sur cet ordinateur, qui n'a pas d'hôte, **Arrêter** arrête le programme partout.
- **Tout arrêter maintenant** : tous les programmes. Voir [Tout arrêter](#ai-kill).

Où les trouver :

- Au pied d'un terminal tenu par un programme : **Mettre en pause** ou **Reprendre**, **Prendre la main** et **Arrêter**. Quand la place manque, ils sont dans le menu au bout de cette ligne, qui permet aussi de relever le profil du programme pour un moment ou de mettre fin à un profil relevé. Avec un peu plus de place, les boutons sont là mais pas le nom du profil ni le temps restant ; les trois barres montrent toujours le profil.
- Dans le menu de l'onglet : **Prendre la main**.
- Dans la palette de commandes, pour le terminal au premier plan.
- Sur la page **Accès IA**, dans la liste de ce qui est en cours : **Reprendre** à côté d'un programme en pause, **Mettre en pause** à côté du décompte des modifications d'un programme, **Prendre la main** à côté d'un terminal, **Terminer maintenant** à côté d'un profil relevé, et **Arrêter** à côté d'un appel qu'aucun onglet ne montre.

#### Ce que cela ne fait pas

- Aucune de ces actions ne termine ni n'annule ce qu'un serveur exécute déjà. Shellglow ferme sa propre connexion à une commande qu'il annule ; que la commande se termine ensuite dépend du serveur.
- **Prendre la main** ne tape rien et laisse tel quel ce qui s'exécute dans le terminal. Pour terminer un programme qui s'y exécute, terminez-le vous-même, par exemple avec **Ctrl+C**.
- Aucune ne change vos règles ni ne déconnecte le programme.

#### Ce qui rend aussi les terminaux

- **L'accès IA est désactivé**, par vous ou parce qu'il est resté activé aussi longtemps que votre organisation le permet : chaque terminal tenu par un programme redevient le vôtre. Les profils relevés et les oui de la session prennent fin.
- **Me laisser partager mes terminaux avec des programmes d'IA** est désactivé : les terminaux partagés redeviennent les vôtres. Un terminal ouvert par un programme reste le sien.
- **Un programme est déconnecté, ou reconnecté avec une nouvelle clé** : ses appels s'arrêtent et ses terminaux redeviennent les vôtres aussitôt.
- **Un programme n'est plus connecté depuis une minute** : ses terminaux redeviennent les vôtres. Un programme qui ne fait que relancer sa connexion pendant ce temps les garde. Un terminal que vous avez partagé avec un programme qui ne tourne pas vous revient de la même façon.
- **Shellglow est fermé** : à sa réouverture, tous les terminaux sont les vôtres. Une pause est conservée, de même qu'une réponse conservée sur l'endroit où les commandes sont affichées. Les profils relevés ne le sont pas.

Verrouiller Shellglow refuse tous les appels d'IA, arrête ceux qui sont en cours et met fin aux profils relevés. Un terminal tenu par un programme le reste : rien n'y est tapé tant que Shellglow est verrouillé, et le programme le retrouve après le déverrouillage, sauf si vous prenez la main.

@index: Mettre en pause; Reprendre; Prendre la main; Arrêter; intervenir; reprendre un terminal; arrêter un programme d'IA

## Le journal {#ai-record}

Chaque appel d'un programme d'IA, et ce qui lui a été répondu, est écrit dans un journal. La page **Accès IA** en affiche les lignes les plus récentes sous **Journal d'audit IA** : une coche pour ce qui a été effectué, une croix pour ce qui a été refusé ou a échoué, et sur chaque ligne le moment, le programme, le type d'entrée, et la commande ou le chemin.

La liste à côté du titre choisit les types d'entrées affichés ; au départ, tous le sont. Cochez ou décochez :

- **Reçu** : un programme d'IA a demandé quelque chose, avant toute décision.
- **Autorisé** : la demande a été acceptée, par vos règles ou parce que vous avez dit oui.
- **Vous a demandé** : Shellglow vous a d'abord posé la question.
- **Refusé** : vos règles ont dit non, ou vous l'avez fait (ou n'avez pas répondu à temps).
- **Terminé** : ce qui avait été autorisé s'est terminé.
- **Échoué ou annulé** : cela s'est mal passé, ou a été arrêté.
- **Accès IA activé, désactivé ou arrêté** : l'accès IA a été basculé, ou **Tout arrêter maintenant** a été pressé.

Décocher ne change que ce qu'affiche la page : tout reste écrit dans le journal.

Le journal est le fichier **audit.jsonl** dans le dossier de données de Shellglow. Chaque ligne porte une empreinte de la précédente : une ligne modifiée ou supprimée au milieu est donc détectée. Shellglow vérifie le journal à l'ouverture de la page **Accès IA** ; s'il a été altéré ou déplacé, Shellglow affiche un avertissement et refuse les appels d'IA.

Pour que les secrets ne soient pas écrits sur le disque, le journal ne contient jamais le texte qu'un programme d'IA a tapé dans une session, seulement sa longueur. Ce qu'affiche un terminal ou une vue n'y est jamais écrit.

#### Ce que vous faites est consigné aussi

Ce que vous faites à propos d'un programme d'IA figure dans le même journal, parmi les entrées **Accès IA activé, désactivé ou arrêté** : mettre un programme en pause et le laisser reprendre, l'arrêter, reprendre un terminal, en partager un, relever un profil et la fin de ce relèvement, et modifier le profil, les limites, l'endroit où travaillent les programmes ou la possibilité de partager des terminaux. Un programme mis en pause par une limite y est consigné aussi, avec la raison. Ce que Shellglow fait de lui-même, par exemple reprendre les terminaux d'un programme qui n'est plus connecté ou mettre fin à un profil relevé dont la durée est écoulée, est consigné sous le nom Shellglow. Un programme ne peut pas s'y faire passer pour vous ni pour Shellglow : s'il se donne un tel nom, celui-ci est consigné entre guillemets.

Les entrées de ce qui a été effectué disent quel profil comptait, et si la commande a été affichée dans l'onglet du programme ou si la session a été ouverte dans un terminal que vous avez partagé.

@index: journal; audit; Journal d'audit IA; filtre du journal d'audit; audit.jsonl; historique des appels d'IA

## Tout arrêter {#ai-kill}

Pour arrêter immédiatement l'accès IA, appuyez sur **Tout arrêter maintenant** en haut de la page **Accès IA**, ou choisissez **Arrêter l'accès IA** dans le menu de la zone de notification (sous macOS, le menu de l'icône de Shellglow dans la barre des menus).

Cela arrête tous les appels en cours, refuse tous les nouveaux et désactive l'accès IA. Cela met aussi fin à tous les profils relevés et vous rend tous les terminaux tenus par un programme d'IA. Vos règles et vos programmes connectés sont conservés. L'accès IA reste désactivé jusqu'à ce que vous appuyiez de nouveau sur **Activer**.

Cela fonctionne pendant que Shellglow est verrouillé. Cela ne termine pas ce qu'un serveur exécute déjà : voir [Mettre en pause, prendre la main et arrêter](#ai-step-in).

Si Shellglow ne peut pas enregistrer que l'utilisation de l'IA est désactivée, par exemple parce que le disque est plein, elle est tout de même désactivée et un avertissement reste affiché. Shellglow continue d'essayer de l'enregistrer. Si vous fermez Shellglow avant, l'utilisation de l'IA sera peut-être de nouveau activée au prochain démarrage.

**Désactiver** en haut de la page désactive aussi l'accès IA, sans l'arrêt d'urgence. Verrouiller Shellglow refuse aussi tous les appels d'IA, jusqu'à ce que vous déverrouilliez.

@index: arrêt d'urgence; coupe-circuit; Tout arrêter maintenant; Arrêter l'accès IA; désactiver l'accès IA

## Assistants sur le web {#ai-web}

Les assistants que vous utilisez dans un navigateur web ne peuvent pas atteindre directement les programmes de votre ordinateur. Shellglow peut leur ouvrir une porte, que vous rendez accessible avec un tunnel. Les programmes de cet ordinateur n'en ont pas besoin.

1. Dans **Paramètres**, **Accès IA**, activez **Autoriser les assistants sur le web** (désactivé au départ ; votre organisation peut l'interdire).
2. Sur la page **Accès IA**, appuyez sur **Ajouter un programme d'IA**, puis sur **Activer** à côté de **Assistants sur le web**.
3. Si cloudflared est installé, appuyez sur **Ouvrir un tunnel**. La ligne indique alors l'adresse, à ajouter comme connecteur dans votre assistant web. Sinon, dirigez votre propre tunnel vers le port affiché (47821, sauf si vous modifiez **Port pour les assistants sur le web**).
4. **Copier l'adresse** copie l'adresse à donner à l'assistant.

L'adresse contient une clé qui change à chaque activation : une adresse donnée auparavant cesse donc de fonctionner. Les autres comptes de cet ordinateur peuvent aussi atteindre la porte, mais seulement avec cette clé. Les assistants sur le web passent par les mêmes règles et les mêmes questions que n'importe quel programme. **Désactiver** ferme la porte.

@index: assistants sur le web; assistants web; assistants dans le navigateur; tunnel; cloudflared; Copier l'adresse; connecteur
