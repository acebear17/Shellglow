# KI-Zugriff {#ai}

Mit dem KI-Zugriff kann ein KI-Programm wie Claude Code, Claude Desktop, Codex, Cursor oder VS Code über Shellglow mit Ihren Hosts arbeiten. Er ist ausgeschaltet, bis Sie ihn einschalten, und Sie behalten die Kontrolle: Nichts ist erlaubt, bis Sie eine Regel festlegen, und Sie können alles auf einmal stoppen.

Öffnen Sie die Seite **KI-Zugriff** in der Leiste links. Wenn er eingeschaltet ist, steht in der Leiste **KI-Zugriff: an**, mit der Zahl der Fragen, die auf Sie warten.

#### Was ein KI-Programm tun kann

Mit Ihrer Erlaubnis kann ein KI-Programm:

- Ihre Hosts und die offenen Sitzungen auflisten und lesen, was ein Terminal anzeigt;
- einen Befehl ausführen, in eine Sitzung tippen oder ein Snippet ausführen;
- Sitzungen öffnen und schließen sowie Portweiterleitungen starten oder stoppen;
- Dateien auf einem Host auflisten, lesen, schreiben, senden, holen und löschen.

Es gibt sie in drei Arten: Werkzeuge, die nur ansehen, Werkzeuge, die handeln (Befehle, Tippen, Sitzungen, Weiterleitungen), und Werkzeuge, die Dateien verschieben oder entfernen. Ein Tab, den ein KI-Programm verwendet hat, ist mit dem Namen des Programms gekennzeichnet, zum Beispiel **Von Claude Code verwendet**.

#### Drei Dinge, die Sie festlegen

Drei Dinge werden getrennt voneinander festgelegt, und keines ändert ein anderes:

- [Regeln](#ai-rules) legen fest, was ein KI-Programm tun darf: auf welchen Hosts, mit welchen Werkzeugen, welche Befehle und welche Dateien.
- Ein [Profil](#ai-profile) legt fest, wie oft Sie innerhalb dieser Regeln gefragt werden. Es erlaubt nie etwas, was die Regeln nicht erlauben.
- [Wo KI-Programme arbeiten](#ai-where) legt fest, was Sie davon sehen: einen Tab, in dem Sie zusehen können, oder nur das Protokoll.

Das KI-Programm plant, was zu tun ist. Shellglow entscheidet, ob jeder einzelne Schritt geschehen darf, fragt Sie, wenn es das soll, und hält ihn fest. Das ist nicht der KI-Assistent, der nur vorschlägt, was Sie tippen könnten: siehe [KI-Assistent](#settings-assist).

#### Was es nie tun kann

- Ihre Passwörter, Schlüssel oder irgendetwas im [Tresor](#vault) lesen. Ein Aufruf, der ein gespeichertes Geheimnis nennt, wird abgelehnt, und nach dem dritten solchen Aufruf schaltet sich der KI-Zugriff selbst aus.
- Private Schlüssel, Passwortspeicher und Systemgeheimnisse auf einem Host lesen: **Private Schlüssel, Passwortspeicher und Systemgeheimnisse werden immer abgelehnt.**
- Irgendetwas tun, während Shellglow gesperrt ist.

Schalten Sie den KI-Zugriff oben auf der Seite mit **Einschalten** ein, dann [verbinden Sie ein Programm](#ai-connect) und [geben ihm Regeln](#ai-rules).

@index: KI-Zugriff; KI-Programme; MCP; Assistenten; was die KI tun kann; Claude; Einschalten; künstliche Intelligenz; drei Dinge, die Sie festlegen

## Ein KI-Programm verbinden {#ai-connect}

1. Klicken Sie auf der Seite **KI-Zugriff** auf **KI-Programm hinzufügen**.
2. Klicken Sie unter **Auf diesem Computer gefunden** neben dem Programm auf **Verbinden**. Shellglow trägt sich in die Einstellungen dieses Programms ein.
3. Lassen Sie das Programm Shellglow laden, wie Shellglow es Ihnen dann sagt.

Was jedes Programm braucht, bevor es Shellglow lädt:

- **Claude Desktop** und **LM Studio** müssen neu gestartet werden: Beenden Sie sie vollständig und öffnen Sie sie erneut. Bei Programmen, die im Infobereich bleiben, wie Claude Desktop, reicht es nicht, das Fenster zu schließen: Beenden Sie sie auch im Infobereich. Unter macOS ist das die Menüleiste.
- Bei **Cursor**, **Windsurf** und **VS Code** muss das Fenster neu geladen werden (in VS Code mit dem Befehl **Developer: Reload Window**, in der deutschen Oberfläche **Entwickler: Fenster neu laden**), oder Sie schließen es und öffnen es erneut.
- **Claude Code**, **Codex** und **Gemini CLI** brauchen eine neue Sitzung: Eine bereits laufende sieht Shellglow nicht.

Shellglow findet Claude Code, Claude Desktop, Codex, Cursor, Gemini CLI, LM Studio, VS Code und Windsurf. Für jedes andere Programm verwenden Sie **Anderes Programm**: **Befehl kopieren** kopiert den Befehl, den es ausführen soll, zum Einfügen in die Einstellungen dieses Programms.

Programme, die Sie verbunden haben, stehen unter **KI-Programme**, jeweils mit ihrem Stand:

- **Eingerichtet, noch nicht verbunden**: Shellglow steht in seinen Einstellungen, aber es hat sich seit dem Start von Shellglow nicht gemeldet. Starten Sie das Programm neu, laden Sie sein Fenster neu oder starten Sie eine neue Sitzung, wie es in der Zeile steht.
- **Verbunden**: Es hat sich gemeldet und kann Shellglow verwenden.

Die Seite bleibt auf dem Laufenden, solange sie geöffnet ist: Ein Programm, das sich meldet, zeigt sofort **Verbunden**, und neue Einträge erscheinen im **KI-Prüfprotokoll**, ohne dass Sie die Seite verlassen und zurückkehren müssen.

Claude Code, Codex und Gemini CLI werden über ihren Einstellungsordner oder über das Programm selbst gefunden: im PATH, dort, wo npm und Ihre eigenen Installationen Programme ablegen, oder (Codex) in der Codex-App aus dem Microsoft Store. Der KI-Assistent findet sie auf dieselbe Weise.

**Trennen** entfernt Shellglow aus den Einstellungen dieses Programms; sein alter Schlüssel öffnet dann nichts mehr.

Wenn Sie ein Programm verbinden, das bereits verbunden ist, erhält es einen neuen Schlüssel. Nehmen Sie das zurück, während es geschieht, bleibt das Programm verbunden, aber mit dem neuen Schlüssel: Shellglow meldet **Weiterhin verbunden, mit neuem Schlüssel**.

#### Ein Schlüssel für jedes Programm

**Jedes Programm erhält einen eigenen Schlüssel und kann so eigene Regeln haben.** Shellglow bewahrt nur einen Fingerabdruck des Schlüssels auf. Ein von Hand eingerichtetes Programm ohne Schlüssel erhält nur die Regeln für **Alle KI-Programme**.

Nur Programme, die unter Ihrem Konto auf diesem Computer laufen, können Shellglow erreichen: Unter Windows, Linux und macOS weist das System selbst andere Konten auf demselben Computer ab.

Assistenten, die Sie in einem Webbrowser verwenden, verbinden sich auf anderem Weg: siehe [Assistenten im Web](#ai-web).

@index: KI-Programm verbinden; KI-Programm hinzufügen; Claude Code; Claude Desktop; Cursor; VS Code; Codex; Trennen

## Freigabefragen {#ai-approvals}

Wenn ein KI-Programm etwas tun möchte, wofür Ihre Regeln eine Nachfrage vorsehen, erscheint auf der Seite **KI-Zugriff** unter **Wartet auf Sie** eine Frage. Sind Sie auf einer anderen Seite, zeigt ein Banner sie dort an, mit **KI-Zugriff öffnen**. Ist Shellglow nicht im Vordergrund, zeigt das System eine Benachrichtigung (ausschalten mit **Benachrichtigen, wenn ein KI-Programm wartet** unter **Einstellungen**, **KI-Zugriff**). Die Benachrichtigung nennt das KI-Programm mit dem Namen, unter dem Shellglow es von seinem Schlüssel her kennt (nie einen Namen, den sich das Programm selbst gibt; **Ein KI-Programm**, wenn Shellglow es nicht erkennen kann), und den Host, wie er in Shellglow gespeichert ist, aber nie, was es ausführen möchte. Sie beantwortet nie etwas: Sie holt Shellglow nur in den Vordergrund.

Jede Frage sagt, wer fragt und wo (zum Beispiel **Claude Code möchte Folgendes auf web-1 tun**), warum gefragt wird, und zeigt den ganzen Befehl, wie lang er auch ist. Wer fragt, ist der Name, unter dem Shellglow das Programm von seinem Schlüssel her kennt; nennt sich das Programm selbst anders, folgt dies, wie in **Claude Code (sagt: …)**, und das Aktivitätsprotokoll schreibt es in Anführungszeichen, wie in Claude Code ("…"), gekürzt auf 64 Zeichen. Ist der Host nicht mehr gespeichert, wird kein Host genannt. Lesen Sie die Frage, dann:

- **Nein** lehnt ab.
- **Einmal erlauben** erlaubt es dieses eine Mal.
- **Immer erlauben**, nur für einen vollständigen Befehl auf einem gespeicherten Host angeboten, erlaubt **genau dieser Befehl, auf diesem Host, von diesem Programm, ab jetzt**. Ein Befehl, der sich auch nur um ein Zeichen unterscheidet, wird erneut erfragt.

Wenn sich die Liste der Fragen ändert, warten die Schaltflächen einen Moment, bevor man auf sie klicken kann, damit Sie nichts versehentlich erlauben.

Wie oft eine Frage kommt, hängt vom [Profil](#ai-profile) ab. Eine Frage kann auch wissen wollen, wo ein Befehl angezeigt werden soll: siehe [Wo KI-Programme arbeiten](#ai-where).

#### Immer erlaubt

Befehle, die Sie dauerhaft erlaubt haben, stehen auf derselben Seite unter **Immer erlaubt**, jeweils mit **Zurücknehmen**.

Fragen, die länger als 16 KB oder 400 Zeilen sind, werden ohne Nachfrage abgelehnt, weil niemand sie prüfen kann.

@index: Freigabe; Genehmigung; Wartet auf Sie; Einmal erlauben; Immer erlauben; Immer erlaubt; Zurücknehmen; Benachrichtigung; Fragen

## Regeln {#ai-rules}

Regeln legen fest, was KI-Programme tun dürfen. Sie stehen auf der Seite **KI-Zugriff** unter **Was KI-Programme tun dürfen**. Solange es keine gibt, wird nichts geteilt.

Um eine Regel hinzuzufügen, wählen Sie:

- **Wo**: **Alle Hosts**, eine Gruppe (und die Gruppen darin) oder einen Host.
- **Wie viel**: **Nur ansehen** (nichts wird geändert), **Jedes Mal fragen** (jede Änderung wird erfragt), **Einmal pro Sitzung fragen** (einmal gefragt, dann darf dasselbe Programm dasselbe Werkzeug auf diesem Host verwenden, bis seine Sitzung endet oder Shellglow beendet wird) oder **Erlauben**.
- **Für**: **Alle KI-Programme** oder ein Programm.

Klicken Sie dann auf **Hinzufügen**. Eine Regel entfernen Sie mit ihrer Papierkorb-Schaltfläche.

Die nächstliegende Regel gilt: Die Regel eines Hosts geht der seiner Gruppe vor, und die einer Gruppe der für **Alle Hosts**. An derselben Stelle geht eine Regel für ein Programm einer für alle Programme vor. Manches wird immer erfragt, unabhängig von der Regel: Programme, die von außerhalb der Systemordner gestartet werden, und Befehle, die ganze Ordner lesen.

#### Grenzen in den Einstellungen

**Einstellungen**, **KI-Zugriff** enthält Grenzen, die über jeder Regel stehen:

- **Höchste KI-Berechtigung**: das Höchste, was eine Regel erlauben darf. Sie steht anfangs auf **Jedes Mal fragen**, sodass auch bei einer Regel mit **Erlauben** nachgefragt wird, bis Sie sie anheben.
- **Erlaubte KI-Programme**, **Hosts, die die KI erreichen darf**, **Erlaubte KI-Werkzeuge** und **Erlaubte Arten von KI-Werkzeugen**. Ein Programm, das Ihre Organisation ausschließt, wird unter **KI-Programm hinzufügen** nicht angeboten, und seine Aufrufe werden abgelehnt.
- **Befehle, die die KI nie ausführen darf**: Ein Sternchen steht für beliebigen Text. Ein Befehl wird als Ganzes und Stück für Stück geprüft, sodass er sich nicht in einem anderen verstecken lässt.
- **Ordner auf diesem Computer, aus denen die KI senden und in die sie holen darf**: leer bedeutet keine.
- **KI-Zugriff ausschalten nach (Minuten)**: Der KI-Zugriff schaltet sich nach dieser Zeit selbst aus.

Ihre Organisation kann diese nur strenger machen.

Wie viel ein Programm ohne Nachfrage tut, hat eigene Grenzen: siehe [Grenzen und Pausieren](#ai-limits).

@index: Regeln; Was KI-Programme tun dürfen; Nur ansehen; Jedes Mal fragen; Einmal pro Sitzung fragen; Höchste KI-Berechtigung; Befehle, die die KI nie ausführen darf; Ablauf; Berechtigungen

## Profile: wie oft Sie gefragt werden {#ai-profile}

Ein Profil legt fest, wie oft Shellglow Sie fragt, bevor ein KI-Programm etwas ändert. Es wirkt innerhalb Ihrer Regeln: Es gibt einem Programm nie einen Host, ein Werkzeug, einen Befehl oder eine Datei, die Ihre Regeln ihm nicht geben. Werkzeuge, die nur ansehen, sind davon nicht betroffen, und was immer abgelehnt oder immer erfragt wird, bleibt so.

Wählen Sie das Profil unter **Einstellungen**, **KI-Zugriff**, bei **Wie viel KI-Programme selbstständig tun**:

- **Assistiert**: Sie prüfen und genehmigen Aktionen, bevor die KI Änderungen vornimmt. Jede Änderung, die Ihre Regeln erlauben, wird erfragt. Ein früheres Ja wird nicht wiederverwendet, weder **Immer erlauben** noch ein Ja für die Sitzung. Beide bleiben erhalten und zählen unter einem anderen Profil wieder.
- **Teilautonom**: Die KI kann genehmigte Routineaktionen selbstständig ausführen und fragt nach, bevor sie etwas außerhalb dieser Berechtigungen tut. Befehle, die Sie immer erlaubt haben, und ein Ja für die Sitzung werden wiederverwendet. Eine Regel mit **Erlauben** zählt wie **Einmal pro Sitzung fragen**.
- **Vollautonom**: Die KI kann innerhalb Ihrer Berechtigungen und der eingestellten Sicherheitsgrenzen selbstständig handeln. Regeln gelten so, wie sie geschrieben sind. Die [Grenzen](#ai-limits) legen fest, wie viel ein Programm tun darf, bevor es pausiert wird.

Ein Beispiel: Claude Code hat auf web-01 eine Regel mit **Erlauben**, und die **Höchste KI-Berechtigung** steht auf **Erlauben**. Unter **Assistiert** wird jeder Befehl erfragt. Unter **Teilautonom** wird die erste Verwendung eines Werkzeugs dort erfragt, spätere in dieser Sitzung nicht mehr. Unter **Vollautonom** wird keiner erfragt. Bleibt die **Höchste KI-Berechtigung** auf **Jedes Mal fragen**, zählt die Regel unter allen drei Profilen wie **Jedes Mal fragen**.

Bevor **Vollautonom** gewählt wird, fragt Shellglow nach und zeigt, was dann ohne Nachfrage geschieht, was weiterhin erfragt wird, was abgelehnt bleibt, und die Grenzen. Gilt eine Ihrer Regeln für einen einzelnen Host, eine Gruppe oder ein Programm, steht dabei, was das Profil dort bedeutet. Das erste Profil, das Sie je wählen, wird genauso erfragt, welches es auch ist.

Dieselbe Seite fasst unter **Berechtigungen** zusammen, was jedes KI-Programm auf jedem Host darf. Ist der KI-Zugriff ausgeschaltet, sagen diese Zusammenfassung und die Frage oben weiterhin, was Ihre Regeln geben, und sagen zuerst, dass er aus ist. Nennt **Hosts, die die KI erreichen darf** oder **Erlaubte KI-Programme** nur einige, sagen sie, dass die Zeilen nur für diese gelten.

#### Welches Profil gilt

Für ein Programm auf einem Host gilt das Profil, das Sie gewählt haben, mit drei Ausnahmen:

- Eine Regel, die diesen Host und dieses Programm erfasst, kann ein eigenes Profil nennen. Dann gilt das niedrigere der beiden, auch wenn eine näherliegende Regel keines nennt.
- Sie haben es vorübergehend angehoben (siehe unten).
- Ihre Organisation kann das höchste Profil festlegen. Darüber geht nichts hinaus.

Ein Terminal, das ein KI-Programm hält, zeigt an seinem unteren Rand, welches Profil dort gilt. Die Frage vor dem Teilen eines Terminals zeigt es ebenfalls.

#### Ein Profil vorübergehend anheben

**Vorübergehend anheben…** gibt einem Programm auf einem gespeicherten Host für einige Minuten ein höheres Profil. Die längste Zeit steht unter **Einstellungen**, **KI-Zugriff** bei **Profil höchstens anheben für (Minuten)**: anfangs 15 Minuten, nie mehr als 60.

- Auch dann gibt es nichts, was Ihre Regeln nicht geben, und es geht nie über das höchste Profil Ihrer Organisation hinaus. Geben Ihre Regeln dem Programm auf diesem Host nichts zu ändern, gibt es nichts anzuheben, und Shellglow sagt das.
- Erneutes Anheben für dasselbe Programm und denselben Host ersetzt das frühere.
- Es endet von selbst, wenn die Zeit um ist. Es endet auch, wenn Sie auf **Jetzt beenden** klicken, wenn Shellglow gesperrt wird, mit **Alles sofort stoppen**, wenn der KI-Zugriff aus- oder eingeschaltet wird, wenn das Programm getrennt oder mit einem neuen Schlüssel erneut verbunden wird, wenn Ihre Regeln dem Programm auf diesem Host nichts mehr zu ändern geben, wenn der Host gelöscht wird und wenn Shellglow beendet wird.
- **Jetzt beenden** stoppt auch die Aufrufe, die nur deswegen ausgeführt wurden.

Ihre Organisation kann das Anheben verbieten.

#### Wenn Sie den KI-Zugriff schon verwendet haben

Wenn Sie den KI-Zugriff schon verwendet haben, bevor es Profile gab, ändert sich nichts von selbst. Ihre Regeln gelten wie bisher: ohne Profil, ohne Grenzen, und Befehle laufen, ohne angezeigt zu werden (**Umgang mit KI-Sitzungen** steht auf **Im Hintergrund**). Shellglow sagt das, bis Sie ein Profil wählen. Sobald Sie ein Profil wählen, gilt alles wie für alle anderen: das Profil und die [Grenzen](#ai-limits) mit ihren Werten in den **Einstellungen**. Bis dahin gilt eine Grenze erst, wenn Sie sie selbst festlegen. Was Ihre Organisation begrenzt, gilt immer. Mit der Wahl eines Profils endet das dauerhaft, deshalb fragt Shellglow vor der ersten Wahl nach: Sie können das Profil später ändern, aber nicht mehr zu keinem Profil zurückkehren.

Eines gilt für alle, auch wenn Sie den KI-Zugriff schon verwendet haben: Ein KI-Programm tippt in ein Terminal, das Sie geöffnet haben, erst, nachdem Sie es [geteilt](#ai-share) haben.

Wenn Sie den KI-Zugriff jetzt zum ersten Mal verwenden, beginnen Sie mit **Assistiert**, den Grenzen auf ihren Standardwerten und Befehlen, die in einem Tab angezeigt werden.

@index: Profil; Autonomie; Assistiert; Teilautonom; Vollautonom; Wie viel KI-Programme selbstständig tun; Vorübergehend anheben; Jetzt beenden; seltener gefragt werden

## Grenzen und Pausieren {#ai-limits}

Grenzen legen fest, wie viel ein KI-Programm ohne Sie tut. Gezählt werden nur Änderungen, zu denen Sie nicht gefragt wurden: Eine Änderung, zu der Sie Ja gesagt haben, wird nicht gezählt. Ansehen wird nie gezählt, begrenzt oder pausiert.

Jedes Programm wird für sich gezählt, solange Shellglow läuft. Von Hand eingerichtete Programme ohne Schlüssel werden gemeinsam gezählt.

Die Grenzen stehen unter **Einstellungen**, **KI-Zugriff**, im Abschnitt **Grenzen**. Klicken Sie neben **Grenzen für selbstständiges Arbeiten** auf **Ändern…**, um sie zu sehen und einzustellen:

- **Zeit, die ein KI-Programm selbstständig arbeiten darf (Minuten)**: anfangs 15. Sie beginnt mit der ersten Änderung, zu der Sie nicht gefragt wurden. Ist sie um, wird das Programm bei seiner nächsten solchen Änderung pausiert.
- **Änderungen, die ein KI-Programm in dieser Zeit vornehmen darf**: anfangs 50. Danach wird das Programm bei der nächsten pausiert.
- **Änderungen, die ein KI-Programm in einer Minute vornehmen darf**: anfangs 20. Weitere werden abgelehnt, bis in der Minute wieder Platz ist. Das Programm wird nicht pausiert.
- **Fehlgeschlagene Änderungen in Folge, bevor ein KI-Programm pausiert wird**: anfangs 3. Eine Änderung, die sich nicht ausführen ließ, zählt. Ein Befehl, der lief und einen Fehler meldete, zählt nicht. Ebenso wenig zählt, wenn einem Programm gesagt wurde, es gleich noch einmal zu versuchen, etwa solange sein Terminal noch verbindet: Das verbraucht nichts.
- **Hosts, die ein KI-Programm gleichzeitig ändern darf**: anfangs 1. Solange es auf so vielen Hosts etwas ändert, wird eine Änderung auf einem weiteren Host abgelehnt. Bei dieser Grenze zählen auch Änderungen, zu denen Sie Ja gesagt haben. Ein Terminal auf diesem Computer ist auf keinem Host: Dort zu tippen wird wegen dieser Grenze nie abgelehnt und belegt keinen Platz eines Hosts.

Ihre Organisation kann diese nur strenger machen.

#### Pausiert

Ein pausiertes Programm kann nichts ändern: Jede Änderung wird abgelehnt, bevor Sie gefragt werden, und das Programm erfährt den Grund. Ansehen kann es weiterhin. Was es auf einem Server bereits gestartet hat, läuft dort weiter.

Ein Programm wird pausiert, wenn es eine Grenze erreicht, wenn Sie auf **Pausieren** klicken oder wenn Sie für dieses Programm auf einem Host auf **Stoppen** klicken. Es bleibt pausiert, bis Sie auf **Fortsetzen** klicken, auch nachdem Shellglow geschlossen und wieder geöffnet wurde. **Fortsetzen** ist nicht möglich, solange der KI-Zugriff ausgeschaltet oder Shellglow gesperrt ist.

Nach **Fortsetzen** wird die nächste Änderung des Programms nach Ihren Regeln beurteilt, wie sie dann sind, und Zeit und Zählung beginnen von vorn. Die Zählungen beginnen auch von vorn, wenn Shellglow wieder geöffnet wird; eine Pause endet dadurch nicht.

@index: Grenzen; Limits; pausiert; Pausieren; Fortsetzen; Zeit, die ein KI-Programm selbstständig arbeiten darf; Änderungen in einer Minute; fehlgeschlagene Änderungen; Hosts gleichzeitig

## Wo KI-Programme arbeiten {#ai-where}

**Umgang mit KI-Sitzungen** unter **Einstellungen**, **KI-Zugriff** fragt **Wo sollen KI-Agenten arbeiten?** Ihre Wahl legt fest, was Sie sehen, wenn ein KI-Programm einen Befehl oder ein Snippet ausführt. Es ändert nicht, was das Programm tun darf: Jede Prüfung findet vorher statt, wo auch immer der Befehl angezeigt wird, und die Grenzen zählen gleich.

- **Im Hintergrund**: Es öffnet sich kein Tab. Der Befehl steht im [Protokoll](#ai-record).
- **Eigenes Terminal** (der Standard): Was der Befehl ausgibt, erscheint, sobald es eintrifft, in einem Tab, der nach dem Host und dem Programm benannt ist, etwa **web-01 · Claude Code**.
- **Mich fragen**: Eine Frage will wissen, wo der Befehl arbeiten soll, in einem Tab oder im Hintergrund. Wird der Befehl ohnehin erfragt, ist es dieselbe Frage. Die Antwort kann für dieses Programm auf diesem Host behalten und später unter **Optionen für KI-Terminals**, **Gemerkte Antworten** auf derselben Seite wieder entfernt werden. Eine behaltene Antwort gilt nur, solange **Mich fragen** gewählt ist. Sie verschwindet, wenn das Programm getrennt oder der Host gelöscht wird.

Ihre Organisation kann Arbeitsweisen wegnehmen, zum Beispiel damit jeder Befehl angezeigt wird.

#### Eine Ansicht ist kein Terminal

Der Tab, der die Befehle eines KI-Programms zeigt, ist eine Ansicht. Sie zeigt an; sie ist keine Shell.

- Man kann nichts hineintippen, und sie hat keine Eingabeaufforderung.
- Jeder Befehl läuft einmal und für sich, und das KI-Programm erhält dieselbe Antwort, wie wenn nichts angezeigt würde: die Ausgabe, die Fehlerausgabe und den Exit-Code. Nichts wird von einem Befehl zum nächsten mitgenommen.
- Sie zeigt den Text und die Farben, die der Server gesendet hat. Ein Titel oder Ähnliches, das ein Befehl beginnt und nie beendet, endet am Zeilenende, und als verborgen markierter Text wird gezeigt: Beides verbirgt nichts von dem, was der Befehl ausgibt. Die eigenen Zeilen von Shellglow, die sagen, welches Programm was ausführt und wie es endete, sind blasser und abgesetzt. Ein Befehl kann Text ausgeben, der wie sie aussieht: Was wirklich lief und wie es endete, steht im [Protokoll](#ai-record).
- Sie sehen, was der Server gesendet hat. In der Kopie für das KI-Programm wird wie immer alles ersetzt, was wie ein Geheimnis aussieht.
- Sie lässt sich nicht teilen oder übernehmen. Ein KI-Programm findet sie nicht unter den offenen Sitzungen.
- Ein Befehl, der angezeigt werden soll und nicht angezeigt werden kann, wird nicht ausgeführt.

Ist **Dasselbe KI-Terminal wiederverwenden** eingeschaltet, behält ein Programm eine Ansicht je Host; es kann höchstens acht haben. Für einen neunten Host schließt sich die Ansicht, in der am längsten nichts geschehen ist. Ist **KI-Ansichten danach geöffnet lassen** ausgeschaltet, schließt sich eine Ansicht fünf Minuten nach dem Ende ihres letzten Befehls.

#### Ein eigenes Terminal des Programms

Öffnet ein KI-Programm eine Sitzung, erhält es ein echtes Terminal in einem eigenen Tab, unabhängig von der Auswahl oben. Es tippt dort, und Sie können ihm zusehen und es [übernehmen](#ai-step-in). Ein Programm kann höchstens acht haben. Ist **Dasselbe KI-Terminal wiederverwenden** eingeschaltet, erhält es das, das es auf diesem Host bereits hat. Sind Sitzungsprotokolle eingeschaltet, wird ein solches Terminal wie jedes andere aufgezeichnet: siehe [Sitzungsprotokolle](#logs).

Unter **Mich fragen** bietet die Frage zu einer neuen Sitzung auch die Terminals an, die Sie auf diesem Host geöffnet haben und die sich [teilen](#ai-share) lassen. Jedes wird als **Mein Terminal „…“ mit ihm teilen** angeboten: Wer eines wählt, teilt es. Das Programm liest, was dieses Terminal zeigt, und dort tippt nur das Programm, bis Sie übernehmen. Zwei Terminals mit demselben Namen sagen auch, in welchem Tab sie sind. Ein so gewähltes Terminal wird nie als Antwort behalten.

Ein neuer Tab für ein KI-Programm öffnet sich neben Ihren, und die Tastatur bleibt, wo sie ist, es sei denn, **Zu einem neuen KI-Terminal wechseln, wenn es sich öffnet** ist eingeschaltet.

@index: wo KI-Programme arbeiten; Im Hintergrund; Eigenes Terminal; Mich fragen; Ansicht; KI-Terminal; einem KI-Programm zusehen; KI-Ansichten danach geöffnet lassen; Dasselbe KI-Terminal wiederverwenden

## Auf wen ein Terminal hört {#ai-share}

Ein Terminal hört immer nur auf eine Seite: auf Sie oder auf ein KI-Programm. Hat ein Programm ein Terminal, steht auf dem Tab, welches.

Solange ein Programm ein Terminal hat, kommt dort nicht an, was Sie tippen, einfügen oder senden, und es wird auch nicht für später aufgehoben. Das gilt ebenso für Snippets, Makros, Skripte und das Eingeben in mehrere Bereiche. Shellglow sagt es Ihnen und bietet **Übernehmen** an. Scrollen, markieren, kopieren und suchen können Sie weiterhin. Was ein Host beim Verbinden von selbst eingibt (**Beim Verbinden ausführen** und **Makro beim Verbinden**), wird trotzdem eingegeben, und das Programm wartet, bis das erledigt ist.

Ein KI-Programm tippt nur in ein Terminal, das es hat: eines, das es selbst geöffnet hat, oder eines, das Sie mit ihm geteilt haben. Es kann weder in ein Terminal eines anderen Programms tippen noch es schließen. Ohne Frage schließt es nur ein Terminal, das es selbst geöffnet hat; das Schließen eines Ihrer Terminals wird immer erfragt, auch wenn Sie es mit ihm geteilt haben.

#### Ein Terminal teilen

Damit ein KI-Programm in ein Terminal tippen kann, das Sie geöffnet haben, wählen Sie im Menü des Tabs **Mit KI-Agent teilen…** und bestätigen Sie. Shellglow fragt jedes Mal. Was das Programm dort noch tippen wollte, entfällt: Es sendet es erneut.

Ein Programm kann auch darum bitten. Möchte es in eines Ihrer Terminals tippen, sagt die Frage, dass ein Ja das Terminal mit ihm teilt, und zeigt, was es tippen möchte. Ihr Ja heißt **Teilen und tippen**. Das wird erfragt, was auch immer Ihre Regeln erlauben, und **Immer erlauben** wird nicht angeboten.

Das Teilen gibt dem Programm dieses eine Terminal. Was es dort tippt, wird weiterhin Zeile für Zeile anhand Ihrer Regeln geprüft, und Ihre Regeln müssen diesem Programm das Tippen auf diesem Host erlauben.

Ein Terminal lässt sich nicht teilen:

- solange es nach einem Passwort fragt;
- solange darin ein Vollbildprogramm geöffnet ist, etwa ein Editor;
- solange etwas, das Sie getippt haben, noch nicht gesendet ist;
- solange es nicht verbunden ist oder nur anzeigt;
- solange **In alle Bereiche eingeben** eingeschaltet ist, in irgendeinem Tab;
- solange ein anderes KI-Programm es hat;
- wenn **Meine Terminals mit KI-Programmen teilen lassen** unter **Einstellungen**, **KI-Zugriff** ausgeschaltet ist.

Um das festzustellen, wird nichts in das Terminal getippt. Nachdem Sie ein Terminal zurückgenommen haben, kann das Programm nicht erneut darum bitten: Teilen Sie es über das Menü des Tabs neu.

@index: Terminal teilen; Mit KI-Agent teilen; auf wen ein Terminal hört; KI-Programm hat ein Terminal; Eingabe wird nicht gesendet; Meine Terminals mit KI-Programmen teilen lassen

## Pausieren, übernehmen und stoppen {#ai-step-in}

Sie können jederzeit eingreifen:

- **Pausieren**: ein Programm, überall. Es ändert nichts mehr, bis Sie auf **Fortsetzen** klicken. Ansehen kann es weiterhin. Ein Programm wird an seinem Schlüssel erkannt: Verbindet es sich ohne ihn, zählt es als von Hand eingerichtetes Programm, ist nicht mit pausiert und erhält nur die Regeln für **Alle KI-Programme**.
- **Fortsetzen**: lässt ein pausiertes Programm weitermachen. Seine nächste Änderung wird wie jede andere beurteilt. Eine Schaltfläche **Fortsetzen**, die gerade erst erschienen ist, wo eben noch **Pausieren** stand oder in einer Liste, die sich gerade geändert hat, reagiert auf den ersten Druck nicht: Shellglow sagt das, und Sie drücken erneut. Siehe [Grenzen und Pausieren](#ai-limits).
- **Übernehmen**: ein Terminal. Es hört sofort wieder auf Sie. Die Aufrufe des Programms zu diesem Terminal werden abgebrochen, samt allen Fragen dazu. Das Programm erhält das Terminal erst wieder, wenn Sie es neu teilen.
- **Stoppen**: ein Programm auf einem Host. Seine Aufrufe auf diesem Host werden abgebrochen, die Terminals, die es dort hat, gehören wieder Ihnen, und das Programm wird pausiert. In einem Terminal auf diesem Computer, das keinen Host hat, stoppt **Stoppen** das Programm überall.
- **Alles sofort stoppen**: alle Programme. Siehe [Alles stoppen](#ai-kill).

Wo Sie sie finden:

- Am Fuß eines Terminals, das ein Programm hat: **Pausieren** oder **Fortsetzen**, **Übernehmen** und **Stoppen**. Ist dort wenig Platz, stehen sie im Menü am Ende dieser Zeile; dort lässt sich auch das Profil des Programms vorübergehend anheben oder ein angehobenes beenden. Mit etwas mehr Platz sind die Schaltflächen da, der Name des Profils und die verbleibende Zeit aber nicht; die drei Balken zeigen das Profil weiterhin.
- Im Menü des Tabs: **Übernehmen**.
- In der Befehlspalette, für das Terminal im Vordergrund.
- Auf der Seite **KI-Zugriff**, in der Liste dessen, was gerade läuft: **Fortsetzen** neben einem pausierten Programm, **Pausieren** neben den gezählten Änderungen eines Programms, **Übernehmen** neben einem Terminal, **Jetzt beenden** neben einem angehobenen Profil und **Stoppen** neben einem Aufruf, den kein Tab zeigt.

#### Was das nicht bewirkt

- Nichts davon beendet oder macht rückgängig, was ein Server bereits ausführt. Shellglow schließt seine eigene Verbindung zu einem Befehl, den es abbricht; ob der Befehl dann endet, entscheidet der Server.
- **Übernehmen** tippt nichts und lässt in Ruhe, was im Terminal läuft. Um ein dort laufendes Programm zu beenden, beenden Sie es selbst, zum Beispiel mit **Strg+C**.
- Nichts davon ändert Ihre Regeln oder trennt das Programm.

#### Was Terminals sonst zurückgibt

- **Der KI-Zugriff wird ausgeschaltet**, von Ihnen oder weil er so lange eingeschaltet war, wie Ihre Organisation es erlaubt: Jedes Terminal, das ein Programm hat, gehört wieder Ihnen. Angehobene Profile enden, ebenso jedes Ja, das für die Sitzung gegeben wurde.
- **Meine Terminals mit KI-Programmen teilen lassen** wird ausgeschaltet: Geteilte Terminals gehören wieder Ihnen. Ein Terminal, das ein Programm geöffnet hat, bleibt seines.
- **Ein Programm wird getrennt oder mit einem neuen Schlüssel erneut verbunden**: Seine Aufrufe werden gestoppt, und seine Terminals gehören sofort wieder Ihnen.
- **Ein Programm ist seit einer Minute nicht mehr verbunden**: Seine Terminals gehören wieder Ihnen. Ein Programm, das seine Verbindung in dieser Zeit nur neu startet, behält sie. Ein Terminal, das Sie mit einem Programm geteilt haben, das gerade nicht läuft, geht auf dieselbe Weise zurück.
- **Shellglow wird beendet**: Wenn es wieder geöffnet wird, gehört jedes Terminal Ihnen. Eine Pause bleibt erhalten, ebenso eine behaltene Antwort dazu, wo Befehle angezeigt werden. Angehobene Profile nicht.

Das Sperren von Shellglow lehnt jeden KI-Aufruf ab, stoppt die laufenden und beendet angehobene Profile. Ein Terminal, das ein Programm hat, bleibt bei ihm: Solange Shellglow gesperrt ist, wird nichts hineingetippt, und nach dem Entsperren hat das Programm es wieder, sofern Sie es nicht übernehmen.

@index: Pausieren; Fortsetzen; Übernehmen; Stoppen; eingreifen; Terminal zurückholen; KI-Programm stoppen

## Das Protokoll {#ai-record}

Jeder Aufruf eines KI-Programms und was ihm geantwortet wurde, wird in ein Protokoll geschrieben. Die Seite **KI-Zugriff** zeigt seine neuesten Zeilen unter **KI-Prüfprotokoll**: ein Häkchen für das, was ausgeführt wurde, ein Kreuz für das, was abgelehnt wurde oder fehlschlug, und in jeder Zeile wann, welches Programm, welche Art von Eintrag es ist und den Befehl oder Pfad.

Die Liste neben dem Titel wählt, welche Arten von Einträgen angezeigt werden; anfangs sind es alle. Setzen oder entfernen Sie das Häkchen bei:

- **Eingegangen**: Ein KI-Programm hat um etwas gebeten, bevor irgendetwas entschieden wurde.
- **Erlaubt**: Es wurde durchgelassen, durch Ihre Regeln oder weil Sie Ja gesagt haben.
- **Nachgefragt**: Shellglow hat Sie zuerst gefragt.
- **Abgelehnt**: Ihre Regeln haben Nein gesagt, oder Sie (oder Sie haben nicht rechtzeitig geantwortet).
- **Fertig**: Was erlaubt wurde, ist abgeschlossen.
- **Fehlgeschlagen oder abgebrochen**: Es ist schiefgegangen oder wurde gestoppt.
- **KI-Zugriff ein-, ausgeschaltet oder gestoppt**: Der KI-Zugriff wurde umgeschaltet, oder es wurde auf **Alles sofort stoppen** geklickt.

Das Entfernen eines Häkchens ändert nur, was die Seite anzeigt: Alles wird weiterhin ins Protokoll geschrieben.

Das Protokoll ist die Datei **audit.jsonl** im Datenordner von Shellglow. Jede Zeile trägt einen Fingerabdruck der vorherigen, sodass eine in der Mitte geänderte oder entfernte Zeile bemerkt wird. Shellglow prüft das Protokoll, wenn die Seite **KI-Zugriff** geöffnet wird; wurde es manipuliert oder verschoben, zeigt Shellglow eine Warnung und lehnt KI-Aufrufe ab.

Damit keine Geheimnisse auf die Festplatte gelangen, enthält das Protokoll nie Text, den ein KI-Programm in eine Sitzung getippt hat, nur dessen Länge. Was ein Terminal oder eine Ansicht zeigt, wird nie hineingeschrieben.

#### Was Sie tun, wird auch festgehalten

Was Sie in Bezug auf ein KI-Programm tun, steht im selben Protokoll, unter den Einträgen **KI-Zugriff ein-, ausgeschaltet oder gestoppt**: ein Programm pausieren und fortsetzen, es stoppen, ein Terminal zurücknehmen, eines teilen, ein Profil anheben und das Ende davon sowie Änderungen am Profil, an den Grenzen, daran, wo Programme arbeiten, und daran, ob Terminals geteilt werden dürfen. Auch ein Programm, das durch eine Grenze pausiert wurde, wird dort festgehalten, mit dem Grund. Was Shellglow von sich aus tut, etwa Terminals von einem Programm zurücknehmen, das nicht mehr verbunden ist, oder ein angehobenes Profil beenden, dessen Zeit um ist, wird unter dem Namen Shellglow festgehalten. Ein Programm kann sich dort nicht als Sie oder als Shellglow ausgeben: Gibt es sich einen solchen Namen, steht er in Anführungszeichen.

Einträge zu dem, was ausgeführt wurde, sagen, welches Profil galt und ob der Befehl im Tab des Programms angezeigt oder die Sitzung in einem von Ihnen geteilten Terminal geöffnet wurde.

@index: Protokoll; Prüfung; Audit; KI-Prüfprotokoll; Filter des Prüfprotokolls; audit.jsonl; Protokoll der KI-Aufrufe

## Alles stoppen {#ai-kill}

Um den KI-Zugriff sofort zu stoppen, klicken Sie oben auf der Seite **KI-Zugriff** auf **Alles sofort stoppen** oder wählen Sie **KI-Zugriff stoppen** im Menü des Infobereichs (unter macOS im Menü des Shellglow-Symbols in der Menüleiste).

Das stoppt jeden laufenden Aufruf, lehnt jeden neuen ab und schaltet den KI-Zugriff aus. Es beendet auch jedes angehobene Profil und gibt Ihnen jedes Terminal zurück, das ein KI-Programm hat. Ihre Regeln und verbundenen Programme bleiben erhalten. Der KI-Zugriff bleibt ausgeschaltet, bis Sie wieder auf **Einschalten** klicken.

Es funktioniert auch, während Shellglow gesperrt ist. Es beendet nicht, was ein Server bereits ausführt: siehe [Pausieren, übernehmen und stoppen](#ai-step-in).

Wenn Shellglow nicht speichern kann, dass die KI-Nutzung ausgeschaltet ist, etwa weil der Datenträger voll ist, ist sie trotzdem ausgeschaltet, und eine Warnung bleibt sichtbar. Shellglow versucht weiter, es zu speichern. Wenn Sie Shellglow vorher schließen, ist die KI-Nutzung beim nächsten Start möglicherweise wieder eingeschaltet.

**Ausschalten** oben auf der Seite schaltet den KI-Zugriff ebenfalls aus, ohne den Notstopp. Auch das Sperren von Shellglow lehnt alle KI-Aufrufe ab, bis Sie entsperren.

@index: Notschalter; Alles sofort stoppen; KI-Zugriff stoppen; KI-Zugriff ausschalten; Notstopp; Notaus

## Assistenten im Web {#ai-web}

Assistenten, die Sie in einem Webbrowser verwenden, können Programme auf Ihrem Computer nicht direkt erreichen. Shellglow kann ihnen eine Tür öffnen, die Sie mit einem Tunnel erreichbar machen. Programme auf diesem Computer brauchen das nicht.

1. Schalten Sie unter **Einstellungen**, **KI-Zugriff** die Option **Assistenten im Web erlauben** ein (anfangs aus; Ihre Organisation kann es verbieten).
2. Klicken Sie auf der Seite **KI-Zugriff** auf **KI-Programm hinzufügen** und dann neben **Assistenten im Web** auf **Einschalten**.
3. Ist cloudflared installiert, klicken Sie auf **Tunnel öffnen**. Die Zeile nennt dann die Adresse, die Sie in Ihrem Web-Assistenten als Connector hinzufügen. Andernfalls richten Sie Ihren eigenen Tunnel auf den angezeigten Port (47821, sofern Sie **Port für Assistenten im Web** nicht ändern).
4. **Adresse kopieren** kopiert die Adresse, die Sie dem Assistenten geben.

Die Adresse enthält einen Schlüssel, der bei jedem Einschalten neu ist, sodass eine früher weitergegebene Adresse nicht mehr funktioniert. Andere Konten auf diesem Computer erreichen die Tür auch, aber nur mit diesem Schlüssel. Assistenten im Web durchlaufen dieselben Regeln und Fragen wie jedes andere Programm. **Ausschalten** schließt die Tür.

@index: Assistenten im Web; Web-Assistenten; Browser-Assistenten; Tunnel; cloudflared; Adresse kopieren; Connector
