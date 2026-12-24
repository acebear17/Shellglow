# Snippets und Makros {#snippets}

Ein Snippet ist ein Skript, das Sie oft verwenden, einmal gespeichert, damit Sie es nie wieder tippen müssen. Ein Makro ist eine Aufzeichnung dessen, was Sie in einem Terminal getippt haben, und Shellglow kann es für Sie erneut tippen. Beide befinden sich auf der Seite **Snippets**, die Sie in der Leiste links öffnen.

Die Liste zeigt Ihre Snippets, sortiert nach Paket und dann nach Name, mit der ersten Zeile jedes Skripts darunter. Makros erscheinen darunter, unter **Makros**. Tippen Sie oben in **Suchen**, um die Liste einzugrenzen: Gesucht wird in Namen, Paketen und im Text der Skripte.

Jedes Snippet hat rechts drei Schaltflächen:

- **In diesem Terminal ausführen** tippt es in das Terminal, das Sie gerade verwenden.
- **Auf gewählten Hosts ausführen** führt es auf den Hosts aus, die unter **Ausführen auf** angehakt sind.
- **Entfernen** löscht es. Eine Meldung bietet für einige Augenblicke an, dies rückgängig zu machen.

Ihre Organisation kann Snippets oder Makros ausschalten. Hat sie das getan, wird das Ausführen mit einer entsprechenden Meldung abgelehnt. Siehe [Regeln Ihrer Organisation](#policies).

@index: Snippets; Skripte; gespeicherte Befehle; Makros; Seite Snippets; Snippets suchen; Textbausteine

## Ein Snippet schreiben {#snippets-write}

Klicken Sie oben auf der Seite **Snippets** auf **Neues Snippet**. Es öffnet sich ein Fenster mit drei Feldern:

- **Name**: wie das Snippet in der Liste heißt. Lassen Sie es leer, verwendet Shellglow den Anfang der ersten Zeile des Skripts.
- **Paket**: eine optionale Gruppe, etwa Webserver oder Sicherungen. Snippets im selben Paket stehen zusammen, und die Liste zeigt sie als Paket / Name.
- **Skript**: die Befehle selbst, einer pro Zeile, genau so, wie Sie sie tippen würden.

Klicken Sie auf **Speichern** (oder drücken Sie im Namensfeld die Eingabetaste), um es zu behalten. Ein Snippet mit leerem Skript wird nicht gespeichert.

Um ein Snippet später zu ändern, klicken Sie in der Liste auf seinen Namen. Dasselbe Fenster öffnet sich, nun mit dem Titel **Snippet bearbeiten**.

Ein Skript kann Variablen enthalten, die Sie bei jeder Ausführung ausfüllen, etwa den Namen eines Dienstes oder eines Ordners, und einige, die Shellglow selbst ausfüllt, etwa die Adresse des Servers. Siehe [Variablen](#snippets-blanks).

@index: neues Snippet; Snippet bearbeiten; Paket; Skript; Name des Snippets

## Variablen {#snippets-blanks}

Eine Variable ist ein Wort zwischen doppelten geschweiften Klammern, etwa {{service}}. Bei jeder Ausführung des Snippets fragt Shellglow in einem kleinen Fenster danach, eine Variable nach der anderen, und setzt Ihre Antwort an ihre Stelle.

Zum Beispiel fragt das Skript

sudo systemctl restart {{service}}

nach **service**; tippen Sie nginx, und der ausgeführte Befehl lautet sudo systemctl restart nginx.

Was Variablen noch können:

- **Eine vorgeschlagene Antwort.** Schreiben Sie {{folder:/tmp}}, und das Fenster beginnt mit bereits ausgefülltem /tmp. Sie können es behalten oder etwas anderes tippen.
- **Dieselbe Variable zweimal.** Kommt {{file}} an mehreren Stellen vor, werden Sie einmal gefragt, und jede Stelle erhält dieselbe Antwort.
- **Text, der nur wie eine Variable aussieht.** Geschweifte Klammern, die keinen einfachen Namen enthalten, etwa {{.Names}}, wie es manche Programme verwenden, bleiben genau so, wie sie sind. Um ein echtes {{ im Skript zu behalten, schreiben Sie einen umgekehrten Schrägstrich davor.

Was Sie tippen, wird genau so eingesetzt, wie Sie es getippt haben; eine Antwort kann also mehrere Optionen oder ein Pfad mit Platzhalter sein. Setzen Sie im Skript Anführungszeichen um eine Variable, deren Antwort ein einziges Wort bleiben soll. Ein KI-Programm füllt diese nie aus.

Schließen Sie das Fenster, ohne zu antworten, wird das Snippet nicht ausgeführt.

@index: Lücken; Variablen; Platzhalter; geschweifte Klammern; Standardwert; Vorgabewert

### Variablen, die Shellglow ausfüllt {#snippets-built-in}

Nach diesen fünf wird nie gefragt. Shellglow füllt sie aus dem Server aus, auf dem das Snippet läuft:

- {{host}}: der Name des Hosts, wie er in Shellglow gespeichert ist.
- {{address}}: die Adresse des Servers, wie Shellglow sich mit ihm verbunden hat.
- {{user}}: der angemeldete Benutzername.
- {{hostname}}: der eigene Hostname des Servers, der vom gespeicherten Namen abweichen kann.
- {{uptime}}: wie lange der Server schon läuft, etwa up 3 days, 4 hours.

Zum Beispiel läuft echo {{user}} on {{host}}, up for {{uptime}} auf jedem Server mit dessen eigenen Werten.

Shellglow fügt die Werte nicht in Ihr Skript ein. Es beginnt die Zeile mit denen, die das Skript verwendet, etwa SG_HOST=web-1;, und setzt die Variable dort ein, wo Sie {{host}} geschrieben haben (ebenso SG_ADDRESS, SG_USER, SG_HOSTNAME und SG_UPTIME), passend zu den umgebenden Anführungszeichen geschrieben: "$SG_HOST" außerhalb von Anführungszeichen, ${SG_HOST} innerhalb doppelter Anführungszeichen oder eines Here-Documents, und '"$SG_HOST"' innerhalb einfacher Anführungszeichen, was diese schließt, die Variable liest und sie wieder öffnet. So wird der Wert unverändert übergeben und läuft in Ihrem Skript nie als Befehl. Die ersten drei kennt Shellglow bereits. Die letzten beiden kennt nur der Server: Shellglow fragt die Shell des Servers danach, mit einem kleinen Befehl wie $(hostname), wenn das Snippet läuft. Kennt Shellglow den Benutzer nicht, wird die Shell des Servers auf dieselbe Weise danach gefragt. Kennt es die Adresse nicht, liefert die Shell des Servers die Adresse, über die er andere Netze erreicht (ip route, unter Linux), sonst seine erste Adresse (hostname -I, ebenfalls nur unter Linux), oder seinen Hostnamen, wenn es keine gibt.

Shellglow setzt nur einen gespeicherten Namen, eine Adresse oder einen Benutzer ein, der aus Buchstaben und Ziffern ohne Akzente und den Zeichen . _ : @ - besteht (nicht mit - beginnend), und % nur in einer IPv6-Adresse wie fe80::1%eth0. Alles andere wird abgelehnt, wo immer die Variable im Skript steht, denn ein Programm, an das das Skript sie weitergibt (eval, ssh, sh -c, awk, sudo bash <<EOF und viele mehr), könnte sie erneut als Code lesen. Die Meldung sagt das: Benennen Sie den Host um, oder tippen Sie den Wert stattdessen in das Snippet. Zum Beispiel wird bei einem als web 1 gespeicherten Host echo {{host}} abgelehnt, bei web-1 läuft es. Was der Server selbst liest ({{hostname}}, {{uptime}} sowie eine Adresse oder ein Benutzer, den Shellglow nicht kennt), ist überall erlaubt. Ein Here-Document, dessen Endwort in Anführungszeichen steht (<<'EOF'), füllt nichts aus, daher wird eine Variable dort ebenfalls abgelehnt, ebenso eine nach einem case innerhalb von $(…) oder einer Subshell, oder nach Anführungszeichen oder einem Befehl innerhalb von $((…)), wo Shellglow die Anführungszeichen nicht auseinanderhalten kann.

Diese Variablen brauchen auf dem Server eine POSIX-Shell: sh, bash oder zsh, wie auf fast jedem Linux- oder Unix-Server. fish, csh und PowerShell verstehen sie nicht, und auf einem Server, von dem Shellglow weiß, dass er Windows ausführt, wird das Snippet mit einer Meldung abgelehnt. Shellglow erfährt das System eines Servers bei der ersten Verbindung und erkennt Windows an der Art, wie seine Eingabeaufforderung oder PowerShell antwortet. Es sind einfache Shell-Variablen, nicht exportiert, sodass eine Shell, die Ihr Skript startet (sudo sh -c, bash script.sh), sie nicht sieht; Text, den Sie ihr in der Befehlszeile übergeben, etwa sudo sh -c 'echo {{host}}', erhält den Wert jedoch.

Wenn ein KI-Programm ein Snippet ausführt, werden diese fünf auf dieselbe Weise ausgefüllt, mit einem Unterschied: Die Zeile wird geschrieben, bevor Sie gefragt werden und vor jeder Verbindung, daher ist {{address}} die gespeicherte Adresse, und {{user}} wird auf dem Server gelesen, als der Benutzer, mit dem Shellglow sich anmeldet. Da die Zeile dann Variablen setzt, fragt Shellglow Sie vor der Ausführung, sofern Sie es nicht anders erlaubt haben. Ein Snippet, das nach anderen Variablen fragt, können nur Sie ausführen: Ein KI-Programm, das es versucht, erhält einen entsprechenden Hinweis, und nichts wird ausgeführt.

Im Snippet-Editor sind unter **Skript** alle fünf mit ihrem Inhalt aufgeführt: Klicken Sie auf eine, um sie am Ende des Skripts einzufügen.

@index: eingebaute Variablen; host; address; user; hostname; uptime; Servername; Serveradresse

## Ein Snippet in einem Terminal ausführen {#snippets-here}

So verwenden Sie ein Snippet im Terminal vor Ihnen:

1. Klicken Sie in den Terminal-Tab, den Sie verwenden möchten, damit er der aktive ist.
2. Öffnen Sie die Seite **Snippets**.
3. Klicken Sie neben dem Snippet auf **In diesem Terminal ausführen**.
4. Beantworten Sie alle Variablen, nach denen es fragt.

Shellglow wechselt zurück zum Terminal und tippt das Skript dort ein, gefolgt von der Eingabetaste, genau als hätten Sie es selbst getippt. Ein Skript mit mehreren Zeilen wird Zeile für Zeile getippt.

Ist kein Terminal geöffnet, sehen Sie **Wählen Sie zuerst etwas aus**. Öffnen Sie zuerst eine Sitzung: siehe [Terminal](#terminal).

Da das Skript in die Sitzung getippt wird, läuft es mit dem, was das Terminal in diesem Moment gerade tut. Achten Sie darauf, dass das Terminal an einer Eingabeaufforderung steht und nicht mitten in einem anderen Programm.

@index: in diesem Terminal ausführen; Snippet einfügen; Snippet tippen; aktives Terminal

## Ein Snippet beim Verbinden ausführen {#snippets-start}

Wählen Sie das Snippet in den Einstellungen des Hosts unter **Terminal**, **Beim Verbinden ausführen**. Shellglow tippt es ein, sobald der Server bereit ist, bei jeder Verbindung, auch wenn der Host sich nach einer Unterbrechung neu verbindet.

Es wird ausgefüllt, als würden Sie es selbst ausführen. Nur antwortet dabei niemand: Eine Variable mit einer vorgeschlagenen Antwort, etwa {{folder:/tmp}}, erhält diese Antwort, und ein Snippet mit einer Variablen ohne Vorschlag wird nicht ausgeführt. Die Einstellungen des Hosts sagen das, wenn Sie es wählen, und beim Verbinden nennt eine Meldung, wonach es fragt.

Shellglow sagt Ihnen auch, wenn das Snippet inzwischen entfernt wurde oder Ihre Organisation Snippets ausgeschaltet hat. Der Host verbindet sich trotzdem.

@index: beim Verbinden ausführen; Start-Snippet; Startbefehl; Anmeldeskript

## Ein Snippet auf mehreren Hosts ausführen {#snippets-hosts}

Sie können ein Snippet auf vielen Servern gleichzeitig ausführen, die Ausführung vorher prüfen und verfolgen, was jeder Server tut.

#### Hosts wählen

Der Bereich **Ausführen auf** rechts auf der Seite **Snippets** listet Ihre gespeicherten SSH-Hosts auf: zuerst die Favoriten, dann nach Namen, wobei Zahlen als Zahlen gelten (web-2 vor web-10). Haken Sie die gewünschten Hosts an.

- **Hosts suchen** grenzt die Liste nach Name, Adresse, Gruppe oder Stichwort ein. Das ändert nur, was Sie sehen: angehakte Hosts bleiben angehakt, und die Zeile unter der Suche nennt, wie viele ausgewählt sind.
- **Alle auswählen** hakt jeden Host an. Während einer Suche heißt es **Alle Treffer auswählen** oder **Alle Treffer abwählen** und ändert nur die angezeigten Hosts.
- **Auswahl aufheben** entfernt jeden Haken, ob angezeigt oder nicht.

Mit der Tastatur: Tab erreicht die Liste, die Pfeiltasten, Pos1, Ende, Bild auf und Bild ab bewegen sich darin, Leertaste oder Eingabe hakt einen Host an, und Strg+A hakt alle angezeigten an.

#### Die Ausführung prüfen

Klicken Sie neben dem Snippet auf **Auf gewählten Hosts ausführen** und beantworten Sie alle Variablen, nach denen es fragt. Shellglow zeigt dann, was passieren wird: den Namen des Snippets, wie viele Hosts und welche, ihre Gruppen, das Skript und Ihre Antworten (die Antwort auf eine Variable, deren Name nach Passwort oder Token klingt, ist verdeckt). Außerdem steht dort, welche ausgewählten Hosts ausgelassen werden und warum und welche bei der letzten Prüfung nicht geantwortet haben, und Sie werden gewarnt, wenn das Skript Befehle enthält, die Daten löschen oder überschreiben können. Nichts läuft, bevor Sie **Auf … Hosts ausführen** drücken. Was Sie danach suchen oder anhaken, ändert eine geprüfte Ausführung nicht. Mit **Abbrechen** oder Esc verlassen Sie die Ansicht, ohne etwas auszuführen.

#### Die Ausführung verfolgen

Der Bereich rechts zeigt, wie viele Hosts fertig, erfolgreich, fehlgeschlagen oder gestoppt sind, gerade laufen oder warten, und wie lange es schon dauert. Zehn Hosts laufen gleichzeitig; die anderen warten, bis sie an der Reihe sind. Jeder Host nennt seinen Zustand in Worten, etwa **Verbindet**, **Erfolgreich**, **Fehlgeschlagen, Exit-Code 3**, **Zeitüberschreitung** oder **Ergebnis unbekannt**, und wenn Sie einen wählen, sehen Sie seine Ausgabe. **Nur Fehlgeschlagene** blendet die übrigen aus. Es läuft immer nur eine Ausführung.

Das Skript läuft für sich allein, ohne Terminalfenster, und kann daher keine Fragen beantworten, etwa eine Passwortabfrage von sudo. Ein Host, dessen Skript länger als zwei Minuten braucht, wird als Zeitüberschreitung gemeldet. Ein Host, der entfernt wurde oder dessen Adresse oder Anmeldung sich nach der Prüfung geändert hat, wird ausgelassen.

#### Stoppen

**Stoppen** beendet die ganze Ausführung: wartende Hosts beginnen nicht mehr, und Shellglow bittet jeden laufenden, sein Skript zu beenden. **Diesen Host stoppen** tut dasselbe nur für den gewählten Host. Stoppen macht nicht rückgängig, was ein Server bereits getan hat. Bestätigt ein Server das Ende des Skripts nicht, wird er als **Hier gestoppt, läuft dort vielleicht noch** angezeigt: Prüfen Sie ihn, bevor Sie das Skript erneut ausführen. Offene Terminals zu diesen Hosts bleiben unberührt.

#### Wenn sie beendet ist

**Fehlgeschlagene wiederholen** und **Diesen Host wiederholen** öffnen dieselbe Prüfung nur für die fehlgeschlagenen Hosts und warnen, wo das Skript schon begonnen hatte. **Ergebnisse kopieren** legt Zustand und Ausgabe jedes Hosts in die Zwischenablage, ohne das Skript und Ihre Antworten. **Ergebnisse schließen** führt zurück zu den Hosts; **Ausführung anzeigen** holt die Ergebnisse wieder.

Hosts, die ein Passwort brauchen, fragen danach wie beim Verbinden. Siehe [Hosts](#hosts).

@index: auf gewählten Hosts ausführen; mehrere Server; viele Hosts; Ausführen auf; Ergebnisse pro Host; Ausführung stoppen; Fehlgeschlagene wiederholen; alle auswählen

## Makros aufzeichnen und abspielen {#snippets-macros}

Ein Makro merkt sich, was Sie in einem Terminal getippt haben, damit Shellglow es später erneut tippen kann.

#### Aufzeichnen

1. Klicken Sie in einem Terminal in der Leiste über dem Terminal auf die Schaltfläche **Makro aufzeichnen**. Sie bleibt hervorgehoben, solange aufgezeichnet wird.
2. Tippen Sie Ihre Befehle wie gewohnt.
3. Klicken Sie erneut auf **Makro aufzeichnen**, um aufzuhören. Eine Meldung zeigt **Makro gespeichert als**, gefolgt von seinem Namen.

Der Name ist der erste Befehl, den Sie getippt haben (gekürzt, wenn er lang ist). Jede Zeile bis zur Eingabetaste wird zu einem Schritt, und Pausen von mehr als einer Sekunde werden als Wartezeiten behalten (höchstens 30 Sekunden je Pause). Nach einer Taste, die ein Programm beenden kann, etwa **Strg+C**, wird auch eine kürzere Pause behalten. Mit der Rücktaste gelöschte Zeichen werden weggelassen.

Passwörter werden nie aufgezeichnet: Alles, was getippt wird, während das Terminal Ihre Eingabe verbirgt, oder was nicht auf dem Bildschirm erschienen ist, wird verworfen.

#### Abspielen

Makros stehen auf der Seite **Snippets** unter **Makros**. Öffnen Sie das Terminal, das Sie verwenden möchten, und klicken Sie dann neben dem Makro auf **Abspielen**. Shellglow wechselt zum Terminal und tippt die Schritte dort ein. Das Schließen des Tabs stoppt es.

#### Ändern

Klicken Sie auf ein Makro, um es umzubenennen oder seine Schritte zu ändern. Beim Bearbeiten wird nichts abgespielt.

- **Tippen** tippt Text. Tasten schreiben Sie als `<Enter>`, `<Tab>`, `<Esc>`, `<Up>` oder `<Ctrl+C>`; beenden Sie einen Befehl mit `<Enter>`. Um ein solches Wort selbst zu tippen, schreiben Sie sein `<` als `<lt>`.
- **Warten** macht eine Pause von so vielen Sekunden.
- **Auf Text warten** wartet, bis der Text im Terminal erscheint. Erscheint er nicht rechtzeitig, endet das Makro dort.
- **Makro abspielen** spielt ein anderes Makro ab und macht dann weiter.

`${HOST}`, `${USER}` und `${DATE}` stehen für die Adresse des Hosts, seinen Benutzer und das heutige Datum. Schreiben Sie `$${HOST}`, um `${HOST}` selbst zu tippen.

Mit den Pfeilen ändern Sie die Reihenfolge der Schritte. Schreiben Sie keine Passwörter in ein Makro: Sie würden so gespeichert und getippt, wie sie sind. Wenn Sie ein Makro mit `--run-macro` starten, verwenden Sie nach dem Umbenennen den neuen Namen.

Ihre Organisation kann Makros ausschalten. Sie können sie dann weiterhin umbenennen, ändern und entfernen, aber nicht aufzeichnen oder abspielen.

Klicken Sie auf **Entfernen**, um ein Makro zu löschen; eine Meldung bietet an, es rückgängig zu machen.

@index: Makros; Makro aufzeichnen; Makro abspielen; Makro bearbeiten; Makro umbenennen; Tastenanschläge aufzeichnen; Eingaben wiederholen
