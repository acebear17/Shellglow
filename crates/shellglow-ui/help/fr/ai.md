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

#### Ce qu'il ne peut jamais faire

- Lire vos mots de passe, vos clés ou quoi que ce soit dans le [coffre](#vault). Un appel qui désigne un secret enregistré est refusé, et après le troisième appel de ce genre, l'accès IA se désactive de lui-même.
- Lire les clés privées, les gestionnaires de mots de passe et les secrets du système sur un hôte : **Les clés privées, les gestionnaires de mots de passe et les secrets du système sont toujours refusés.**
- Faire quoi que ce soit pendant que Shellglow est verrouillé.

Activez l'accès IA avec **Activer** en haut de la page, puis [connectez un programme](#ai-connect) et [donnez-lui des règles](#ai-rules).

@index: accès IA; programmes d'IA; intelligence artificielle; MCP; assistants; ce que l'IA peut faire; Claude; Activer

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

@index: règles; Ce que les programmes d'IA peuvent faire; Consulter seulement; Me demander à chaque fois; Demander une fois par session; Permission IA maximale; Commandes que l'IA ne peut jamais exécuter; expiration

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

Pour que les secrets ne soient pas écrits sur le disque, le journal ne contient jamais le texte qu'un programme d'IA a tapé dans une session, seulement sa longueur.

@index: journal; audit; Journal d'audit IA; filtre du journal d'audit; audit.jsonl; historique des appels d'IA

## Tout arrêter {#ai-kill}

Pour arrêter immédiatement l'accès IA, appuyez sur **Tout arrêter maintenant** en haut de la page **Accès IA**, ou choisissez **Arrêter l'accès IA** dans le menu de la zone de notification (sous macOS, le menu de l'icône de Shellglow dans la barre des menus).

Cela arrête tous les appels en cours, refuse tous les nouveaux et désactive l'accès IA. Vos règles et vos programmes connectés sont conservés. L'accès IA reste désactivé jusqu'à ce que vous appuyiez de nouveau sur **Activer**.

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
