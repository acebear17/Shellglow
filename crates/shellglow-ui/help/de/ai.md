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

#### Was es nie tun kann

- Ihre Passwörter, Schlüssel oder irgendetwas im [Tresor](#vault) lesen. Ein Aufruf, der ein gespeichertes Geheimnis nennt, wird abgelehnt, und nach dem dritten solchen Aufruf schaltet sich der KI-Zugriff selbst aus.
- Private Schlüssel, Passwortspeicher und Systemgeheimnisse auf einem Host lesen: **Private Schlüssel, Passwortspeicher und Systemgeheimnisse werden immer abgelehnt.**
- Irgendetwas tun, während Shellglow gesperrt ist.

Schalten Sie den KI-Zugriff oben auf der Seite mit **Einschalten** ein, dann [verbinden Sie ein Programm](#ai-connect) und [geben ihm Regeln](#ai-rules).

@index: KI-Zugriff; KI-Programme; MCP; Assistenten; was die KI tun kann; Claude; Einschalten; künstliche Intelligenz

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

@index: Regeln; Was KI-Programme tun dürfen; Nur ansehen; Jedes Mal fragen; Einmal pro Sitzung fragen; Höchste KI-Berechtigung; Befehle, die die KI nie ausführen darf; Ablauf; Berechtigungen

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

Damit keine Geheimnisse auf die Festplatte gelangen, enthält das Protokoll nie Text, den ein KI-Programm in eine Sitzung getippt hat, nur dessen Länge.

@index: Protokoll; Prüfung; Audit; KI-Prüfprotokoll; Filter des Prüfprotokolls; audit.jsonl; Protokoll der KI-Aufrufe

## Alles stoppen {#ai-kill}

Um den KI-Zugriff sofort zu stoppen, klicken Sie oben auf der Seite **KI-Zugriff** auf **Alles sofort stoppen** oder wählen Sie **KI-Zugriff stoppen** im Menü des Infobereichs (unter macOS im Menü des Shellglow-Symbols in der Menüleiste).

Das stoppt jeden laufenden Aufruf, lehnt jeden neuen ab und schaltet den KI-Zugriff aus. Ihre Regeln und verbundenen Programme bleiben erhalten. Der KI-Zugriff bleibt ausgeschaltet, bis Sie wieder auf **Einschalten** klicken.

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
