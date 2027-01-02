# Terminals {#terminal}

Die Seite **Terminals** zeigt das Terminal des Tabs, in dem Sie sich befinden. Ist nichts geöffnet, zeigt sie **Kein Terminal geöffnet** und bietet **Hosts** und **Lokales Terminal** an.

Die Symbolleiste über dem Terminal enthält von links nach rechts: **Rechts teilen**, **Unten teilen**, **Vier Bereiche**, **Auf einen Bereich fokussieren**, **In alle Bereiche eingeben**, **Ausgabe aufzeichnen**, **Makro aufzeichnen** und **Suchen**, und rechts **Arbeitsbereich speichern** und **Dateien auf diesem Host**.

#### Tasten für jeden Tag

- **Strg+Umschalt+C** kopiert den markierten Text, und **Strg+Umschalt+V** oder **Umschalt+Einfg** fügt ein.
- Markieren Sie Text mit der Maus; ein Doppelklick markiert ein Wort. Ein Klick mit der mittleren Maustaste fügt ein.
- Ein Rechtsklick öffnet ein Menü: **Kopieren**, **Einfügen**, **Alles auswählen**, **Suchen**, **Rechts teilen**, **Unten teilen**, **Dateien auf diesem Host**, **Hervorhebung…**, **Schreibgeschützt**, **Verlauf löschen**, **Terminal zurücksetzen** und **Text in Datei speichern**.
- **Umschalt+Bild auf** und **Umschalt+Bild ab** blättern durch frühere Ausgaben zurück. Wenn Sie nach oben geblättert haben, erscheint **Zum Ende** in der Symbolleiste und bringt Sie nach unten; Tippen tut das ebenfalls.
- **Strg+=** und **Strg+-** machen den Text größer oder kleiner.
- **Strg+Leertaste** schlägt Befehle vor, die Sie früher eingegeben haben.

Wenn das Terminal schmaler oder breiter wird, zum Beispiel wenn Sie den Dateibereich daneben öffnen, wird bereits angezeigter Text an die neue Breite umbrochen, wie in anderen Terminals: Das Ende einer langen Zeile rutscht in die nächste Zeile und beginnt an deren linkem Rand. Etwas, das der Server für die alte Breite gezeichnet hat, etwa ein Anmeldebanner, kann zerstückelt aussehen, bis es erneut ausgegeben wird. Der Server erfährt die neue Größe, sobald Sie mit dem Ändern der Größe aufhören.

Links in der Ausgabe lassen sich anklicken. Verbirgt der Text eines Links, wohin er wirklich führt, fragt Shellglow zuerst **Diesen Link öffnen?**. **Schreibgeschützt** verhindert, dass Ihre Eingaben die Sitzung erreichen; das ist nützlich, wenn Sie nur zusehen möchten.

Schriftart, Farben, Cursor und Verlauf können Sie in den [Einstellungen](#settings) ändern. Alle Tastenkürzel stehen unter [Tastenkürzel](#shortcuts).

@index: Terminal; kopieren; einfügen; Verlauf; Strg+Umschalt+C; Strg+Umschalt+V; Zoom; Schriftgröße; Schreibgeschützt; Kontextmenü; Rechtsklickmenü; Zeilenumbruch; Größe ändern; Zum Ende

## Tabs {#terminal-tabs}

Jede Sitzung öffnet sich in einem Tab in der Titelleiste. Ein Punkt auf dem Tab zeigt seinen Zustand: grün, wenn verbunden, gelb, während die Verbindung aufgebaut oder erneut versucht wird, rot, wenn sie beendet ist. Ein Tab mit neuer Ausgabe, die Sie noch nicht gesehen haben, erscheint fett, mit einem kleinen Punkt.

Das Zeichen eines Tabs unterscheidet sich in Form und Farbe: ein voller Punkt bei bestehender Verbindung, ein Ring beim Verbinden oder erneuten Versuch und ein Kreuz, wenn die Sitzung beendet ist. Mit der Tastatur erreicht **Tab** den vorderen Tab; **Links** und **Rechts** wechseln zwischen den Tabs, **Eingabe** öffnet einen, **F2** benennt ihn um, **Entf** schließt ihn und **Umschalt+F10** öffnet sein Menü. In einem Terminal, das diese Tasten selbst braucht, finden Sie **Tab umbenennen** und **Tab-Menü** mit **Strg+K**, oder Sie geben ihnen unter [Tastenkombinationen](#shortcuts) eigene Tasten.

#### Öffnen und schließen

- **Strg+T** oder die Schaltfläche **+** (**Neuer Tab**) öffnet einen neuen Tab mit Ihren Hosts, in dem Sie einen auswählen oder eine Adresse eingeben können.
- **Strg+Umschalt+T** öffnet ein Terminal auf diesem Computer.
- Schließen Sie einen Tab mit seinem **×** (**Tab schließen**), einem Klick mit der mittleren Maustaste oder **Schließen** in seinem Menü. Ist noch etwas verbunden, fragt Shellglow zuerst **Diesen Tab schließen?**.
- **Strg+Umschalt+W** schließt den Bereich, in dem Sie sich befinden, auf der Seite Terminals und in einem neuen Tab.
- Ein Terminal auf diesem Computer gilt als verbunden, bis seine Shell endet; eine Ansicht der Befehle eines KI-Programms zählt nicht. Um ohne Nachfrage zu schließen, schalten Sie **Vor dem Schließen einer laufenden Sitzung bestätigen** in [Einstellungen › Terminal](#settings-terminal) aus.

#### Zwischen Tabs wechseln

**Strg+Tab** wechselt zum nächsten Tab und **Strg+Umschalt+Tab** zum vorherigen. **Alt+1** bis **Alt+9** springen direkt zu einem Tab.

#### Neu anordnen

- Ziehen Sie einen Tab entlang der Leiste, um seine Position zu ändern.
- Ziehen Sie einen Tab aus dem Fenster heraus, um ihm ein eigenes Fenster zu geben. Tabs in diesem Fenster funktionieren genauso.
- Um ihn zurückzuholen, klicken Sie mit der rechten Maustaste darauf und wählen Sie **Zurück zum Hauptfenster**. **In eigenem Fenster öffnen** im selben Menü bewirkt das Gegenteil.
- Ziehen Sie einen Tab nach unten über das Terminal, und wenn **Loslassen, um es daneben anzuzeigen** erscheint, lassen Sie los: Er wird zu einem Bereich neben den anderen.
- Halten Sie einen gezogenen Tab einen Moment über einen anderen Tab, um diesen in den Vordergrund zu holen.

Doppelklicken Sie auf einen Tab oder wählen Sie **Umbenennen** in seinem Menü, um ihm einen anderen Namen zu geben. **Tab-Farbe** im Host-Editor färbt die Tabs eines Hosts.

#### Tabs von KI-Programmen

Arbeitet ein KI-Programm in einem Tab, steht auf dem Tab, welches Programm es ist. Was Sie in ein Terminal tippen, das ein Programm hat, wird nicht gesendet und auch nicht für später aufbewahrt; übernehmen Sie das Terminal, um dort zu tippen. Damit ein KI-Programm in ein Terminal tippen kann, das Sie geöffnet haben, wählen Sie im Menü des Tabs **Mit KI-Agent teilen…**. Siehe [Auf wen ein Terminal hört](#ai-share).

@index: Tabs; neuer Tab; Tab schließen; Strg+T; Strg+Tab; Tab ziehen; eigenes Fenster; Tab umbenennen; KI-Terminal; Mit KI-Agent teilen

## Geteilte Bereiche {#terminal-split}

Ein Tab kann bis zu 16 Terminals nebeneinander zeigen, Bereiche genannt.

- **Rechts teilen** (**Strg+Umschalt+D**) fügt neben dem aktuellen Bereich einen Bereich hinzu.
- **Unten teilen** (**Strg+Umschalt+E**) fügt darunter einen Bereich hinzu.
- **Vier Bereiche** füllt den Tab mit einem Raster aus vier.

Ein neuer Bereich öffnet eine weitere Sitzung zum selben Host oder eine weitere Shell auf diesem Computer.

Ziehen Sie die Lücke zwischen zwei Bereichen, um ihre Größe zu ändern. Klicken Sie auf einen Bereich, oder verwenden Sie **Alt+Umschalt** mit einer Pfeiltaste, um zwischen Bereichen zu wechseln. Der aktuelle Bereich hat einen farbigen Rand.

#### Die Größe mit der Tastatur ändern

**Strg+Alt+Umschalt** mit einer Pfeiltaste (unter Linux **Strg+Umschalt** mit einer Pfeiltaste, auf einem Mac **⇧⌘** mit einer Pfeiltaste) verschiebt einen Rand des aktuellen Bereichs schrittweise in diese Richtung: den rechten oder unteren Rand, wenn dahinter ein Bereich liegt, sonst den linken oder oberen. Kein Bereich wird zu klein zum Arbeiten, und die Tastatur bleibt, wo sie war. Bei nur einem Bereich gehen diese Tasten an das Programm im Terminal. Auf einem Mac bewirken sie dann nichts.

**Bereich vergrößern**, **Bereich verkleinern** und **Bereiche gleich groß** stehen im Menü der rechten Maustaste und in der Befehlspalette, die auch die vier Richtungen enthält. Keine der drei hat Tasten, bis Sie ihr unter [Einstellungen › Tastenkürzel](#settings-keyboard-shortcuts) welche geben.

Die Linie zwischen zwei Bereichen erreichen Sie auch mit **Tab** von der Symbolleiste aus: die Pfeiltasten verschieben sie, **Pos1** macht die Bereiche gleich groß und **Esc** kehrt zum Bereich zurück. Die Größen werden mit dem Tab gespeichert, sodass ein Arbeitsbereich sie wiederherstellt.

#### Einen Bereich verschieben

Jeder Bereich hat eine Titelleiste. Ziehen Sie sie:

- auf einen anderen Bereich, um die beiden zu tauschen (**Plätze tauschen**);
- auf die Tabs, um daraus einen eigenen Tab zu machen (**Eigener Tab**);
- aus dem Fenster heraus, um ihm ein eigenes Fenster zu geben (**Eigenes Fenster**).

Schließen Sie einen Bereich mit dem **×** in seiner Titelleiste. Ist sein Terminal noch verbunden, fragt Shellglow zuerst **Diesen Bereich schließen?**. Enthält ein Tab nur einen Bereich, ist die Titelleiste ausgeblendet.

@index: geteilte Bereiche; Bereiche teilen; Rechts teilen; Unten teilen; vier Bereiche; Raster; Strg+Umschalt+D; Strg+Umschalt+E; Bereich verschieben; Split

## Fokusmodus {#terminal-focus}

Hat ein Tab mehrere Bereiche, zeigt **Auf einen Bereich fokussieren** (die Schaltfläche in der Symbolleiste) nur den aktuellen Bereich, über den ganzen Tab. Die anderen Bereiche laufen unsichtbar weiter.

Klicken Sie erneut auf die Schaltfläche, um wieder alle Bereiche zu sehen. Auch das Teilen des Tabs holt sie alle zurück.

Der Fokusmodus gehört zum Tab: Andere Tabs behalten ihre eigene Anordnung.

@index: Fokusmodus; ein Bereich; volle Größe; Bereich vergrößern

## In mehrere Bereiche eingeben {#terminal-broadcast}

Manchmal möchten Sie dasselbe auf mehreren Servern gleichzeitig eingeben, zum Beispiel um auf jedem eine Einstellung zu prüfen.

1. Öffnen Sie die Server als Bereiche eines Tabs (siehe [Geteilte Bereiche](#terminal-split)).
2. Klicken Sie in der Symbolleiste auf **In alle Bereiche eingeben**.
3. Die Titelleiste jedes Bereichs hat nun eine Schaltfläche **Auch hier eingeben**. Schalten Sie sie für jeden Bereich ein, der Ihre Eingaben erhalten soll.

Was Sie im aktuellen Bereich eingeben, wird dann auch an jeden gewählten Bereich gesendet. Klicken Sie erneut auf **In alle Bereiche eingeben**, um aufzuhören.

Vorsicht: Ein so eingegebener Befehl läuft auf allen gewählten Servern gleichzeitig. Um einen gespeicherten Befehl an viele Hosts zu senden, ist ein Snippet oft übersichtlicher (siehe [Snippets](#snippets)).

@index: Broadcast; in alle Bereiche eingeben; Auch hier eingeben; mehrere Server; an alle senden

## Ausgabe und Makros aufzeichnen {#terminal-record}

#### Ausgabe aufzeichnen

Klicken Sie in der Symbolleiste auf **Ausgabe aufzeichnen**, um alles, was das Terminal zeigt, in einer Protokolldatei zu speichern. Shellglow meldet **Diese Sitzung wird aufgezeichnet**, und im Bereich erscheint ein roter Punkt. Klicken Sie erneut, um aufzuhören (**Aufzeichnung gestoppt**).

Um einen Host jedes Mal aufzuzeichnen, schalten Sie **Ausgabe aufzeichnen** im Abschnitt **Terminal** des Host-Editors ein. Ihre Protokolle finden Sie auf der Seite [Protokolle](#logs).

#### Ein Makro aufzeichnen

Ein Makro merkt sich, was Sie eingeben, sodass Sie es später abspielen können.

1. Klicken Sie auf **Makro aufzeichnen**.
2. Tippen Sie wie gewohnt.
3. Klicken Sie erneut auf die Schaltfläche, um aufzuhören. Shellglow meldet **Makro gespeichert als**, gefolgt von seinem Namen.

Ihre Makros werden bei Ihren Snippets aufbewahrt, wo Sie sie umbenennen, bearbeiten und abspielen können (siehe [Makros](#snippets-macros)).

Ihre Organisation kann Makros ausschalten.

@index: Ausgabe aufzeichnen; Sitzungsprotokoll; Aufzeichnung; Makro; Makro aufzeichnen; abspielen

## Text suchen {#terminal-find}

So suchen Sie Text in einem Terminal, auch in dem, was oben hinausgerollt ist:

1. Drücken Sie **Strg+Umschalt+F**, klicken Sie in der Symbolleiste auf **Suchen**, oder wählen Sie **Suchen** im Kontextmenü.
2. Tippen Sie in das Feld **In diesem Terminal suchen**. Treffer werden beim Tippen markiert, und das Feld zeigt, wie viele es gibt.
3. Drücken Sie die **Eingabetaste** oder klicken Sie auf **Vorheriges**, um zum Treffer darüber zu gelangen, und auf **Nächstes** für den darunter.
4. Drücken Sie **Esc** oder klicken Sie auf **Schließen**, wenn Sie fertig sind.

Wie weit zurück Sie suchen können, hängt davon ab, wie viele Zeilen das Terminal behält; das können Sie in den [Einstellungen](#settings) ändern.

@index: suchen; im Terminal suchen; Strg+Umschalt+F; im Verlauf suchen

## Sicher kopieren und einfügen {#terminal-paste}

Einfügen in ein Terminal führt Befehle aus, daher prüft Shellglow zuerst, was Sie einfügen. Hat es mehrere Zeilen oder sieht es gefährlich aus, zeigt Shellglow es in einem Fenster **Das einfügen?**, statt es sofort einzufügen.

Das Fenster sagt, was es gefunden hat, zum Beispiel, dass der Text:

- mehrere Zeilen hat, von denen jede sofort laufen kann;
- etwas herunterlädt und sofort ausführt;
- eine Startdatei Ihrer Shell ändert;
- Dateien über das ganze System entpackt oder viel löschen oder überschreiben kann;
- unsichtbare Zeichen, Steuerzeichen oder Buchstaben enthält, die nur normal aussehen;
- mit einem Zeilenende aufhört und daher sofort läuft.

Riskante Wörter sind im Text markiert: rot für **Evtl. nicht umkehrbar**, gelb für **Ändert das System**. **Sie können den Text vorher ändern.** Wählen Sie dann **Einfügen** (oder **Strg+Eingabe**) oder **Abbrechen** (oder **Esc**).

Shellglow markiert eingefügten Text außerdem so, dass Programme, die das unterstützen, ihn nicht so ausführen, als hätten Sie ihn getippt. Sie können diese Prüfungen ausschalten und für langsame serielle Geräte eine Pause nach jeder Zeile einfügen, in den [Einstellungen](#settings).

@index: Einfügeschutz; Das einfügen?; gefährliches Einfügen; mehrzeiliges Einfügen; Bracketed Paste; Zwischenablage

## Lokale Shells {#terminal-local}

Shellglow öffnet auch Terminals auf dem Computer vor Ihnen.

Die gefundenen Shells stehen unter **Dieser Computer** auf der Seite **Hosts**. Unter Windows können das PowerShell 7, PowerShell, die Eingabeaufforderung, Git Bash und jede installierte WSL-Distribution sein. Unter Linux und macOS sind es Ihre eigene Shell und die anderen installierten, etwa bash und zsh. Klicken Sie auf eine, um sie zu öffnen. Im Flatpak sind es die Shells Ihres Computers, außerhalb der Sandbox ausgeführt, nicht die darin.

**Strg+Umschalt+T**, die Schaltfläche **Lokales Terminal** und **Neues Terminal** im Menü des Infobereichs öffnen die erste Shell der Liste.

Um eine bestimmte Shell mit eigenen Einstellungen zu behalten, fügen Sie einen Host hinzu und wählen Sie den Typ lokale Shell (mit einem **Programm**) oder **WSL** (mit einer **Distribution**). Siehe [Arten von Verbindungen](#hosts-protocols).

Wenn Sie eine Datei von Ihrem Computer auf ein lokales Terminal ziehen, wird ihr Name eingetippt, bereit für einen Befehl.

Ihre Organisation kann lokale Shells ausschalten.

@index: lokale Shell; PowerShell; Eingabeaufforderung; Command Prompt; cmd; Git Bash; WSL; bash; lokales Terminal; Strg+Umschalt+T

## Dateien neben einem Terminal {#terminal-files}

Während Sie in einem SSH-Terminal arbeiten, können Sie die Dateien des Servers daneben sehen. Neben einer Shell auf diesem Computer zeigt der Bereich die Dateien dieses Computers. Klicken Sie in der Symbolleiste auf **Dateien auf diesem Host** (bei einer lokalen Shell **Dateien dieses Computers**), oder wählen Sie es im Kontextmenü. Rechts öffnet sich ein Dateibereich; ziehen Sie seinen linken Rand, um ihn breiter oder schmaler zu machen, und klicken Sie auf **Dateien ausblenden**, um ihn zu schließen.

Ist **Dem Terminalordner folgen** eingeschaltet, wechselt der Dateibereich jedes Mal in den Ordner, in dem sich das Terminal befindet, wenn Sie den Ordner wechseln. Das funktioniert mit PowerShell, der Eingabeaufforderung und Git Bash unter Windows sowie mit Shells unter Linux. Anderen lokalen Shells folgt der Bereich, wenn sie Shellglow mitteilen, wo sie sind. Wenn Sie dies einschalten, während eine lokale Shell geöffnet ist, öffnen Sie einen neuen Tab, damit es funktioniert. Im Flatpak folgt der Bereich einer lokalen Shell nur, wenn sie Shellglow mitteilt, wo sie ist.

Im Dateibereich können Sie:

- Ordner öffnen und Dateien bearbeiten, wie auf der Seite [Dateien](#files);
- Dateien auswählen und auf **Herunterladen** klicken, um sie in Ihren Download-Ordner zu kopieren;
- Dateien von Ihrem Computer darauf ziehen (**Zum Kopieren hier ablegen**), um sie in den angezeigten Ordner zu kopieren.

Neben einer lokalen Shell gibt es nichts herunterzuladen, und der Name einer abgelegten Datei wird in das Terminal geschrieben.

Um das Terminal in einen Ordner zu bringen, klicken Sie im Dateibereich mit der rechten Maustaste auf den Ordner und wählen **Im Terminal hierher wechseln**. Shellglow tippt den Befehl zum Ordnerwechsel in dieses Terminal, und nur in dieses, auch wenn Sie gerade in mehrere Bereiche zugleich tippen; die Shell behält alles andere, etwa ihren Verlauf und ihre Variablen. Danach geht die Tastatur zurück an das Terminal. Angeboten wird es für einen einzelnen Ordner, solange das Terminal verbunden und nicht schreibgeschützt ist.

Shellglow führt den Befehl nur in der Shell aus, mit der das Terminal geöffnet wurde, und nur, während sie mit einer leeren Eingabezeile wartet: nie über etwas schon Getipptes, nie in ein Programm oder eine Passwortabfrage und nie, während ein KI-Programm das Terminal benutzt. Erkennen lässt sich das bei Shells auf diesem Computer (außer im Flatpak) und auf Linux-Servern, wenn die Shell ihre übliche Eingabeaufforderung zeigt, eine, die auf $, #, %, > oder ❯ und ein Leerzeichen endet, oder eine, deren Anfang und Ende sie markiert (OSC 133, oft Shell-Integration genannt; Fish tut das ab Version 4.3). In PowerShell, in der Eingabeaufforderung von Windows, in Ksh, in Nushell und in Fish vor Version 4 muss eine selbst angepasste markiert sein, in den anderen eine, in der so ein Zeichen mit Leerzeichen schon weiter vorn steht, etwa in einem Ordner namens C# Projekte. Eine Eingabeaufforderung, die nur aus > besteht, gilt als Frage nach dem Rest eines Befehls, außer in tcsh, wo sie die übliche ist. In einer Shell ohne Zeileneditor, etwa dash, zählt nur die übliche Eingabeaufforderung. Manche Fragen sehen genauso aus wie eine Eingabeaufforderung, etwa die von **read -e** in Bash: Beantworten Sie sie zuerst, sonst gilt der Befehl als Antwort. Auch die Eingabeaufforderung für weitere Zeilen eines Befehls kann so aussehen, wenn Sie oder ein Theme für Ihre Shell sie geändert haben (**PS2**): Schließen Sie diesen Befehl zuerst ab oder drücken Sie Strg+C, sonst wird der von Shellglow ein Teil davon.

Wird der Befehl nicht ausgeführt, sagt eine Meldung, warum. Ist dort nichts getippt und sieht die Zeile trotzdem nach einer leeren Eingabeaufforderung aus, etwa nach **sudo -i** oder solange ein Programm läuft, das Ihre Startdateien in den Hintergrund gestellt haben, bietet die Meldung **Eintippen** an: Das schreibt den Befehl dorthin, ohne ihn auszuführen, sodass Sie ihn ansehen und selbst die Eingabetaste drücken können. In den meisten anderen Fällen bietet sie **Befehl kopieren** an. Was Sie tippen, gilt als getippt, bis Sie die Eingabetaste oder Strg+C drücken, auch eine Taste wie q, die ein Programm entgegengenommen hat.

Ein Buchstabe wie é und manche Zeichen können im Befehl als Zahlen erscheinen, damit die Shell sie richtig liest. Fish vor Version 3.4 liest sie nach **Eintippen** oder **Befehl kopieren** womöglich nicht. Ein Pfad, der sich nicht sicher tippen lässt, wird abgelehnt. Shells von Windows-Servern und Netzwerkordner ohne Laufwerksbuchstaben werden nicht unterstützt.

Übertragungen erscheinen unten im Bereich. Gibt es keine Dateien anzuzeigen, sagt der Bereich, warum: **Keine Dateien anzuzeigen**, wenn der Tab weder eine SSH-Verbindung noch eine Shell auf diesem Computer ist (WSL hat eigene Dateien), mit **Host auswählen** und **Dateien dieses Computers**; **Verbinde…**, während das Terminal sich verbindet; und **Nicht verbunden**, sobald seine Verbindung beendet ist, mit **Erneut verbinden** für einen gespeicherten Host. Die Dateien erscheinen von selbst, sobald das Terminal verbunden ist, auch nach einer erneuten Verbindung, und der Bereich zeigt nie Dateien einer beendeten Verbindung.

@index: Dateibereich; Dateien neben dem Terminal; Dem Terminalordner folgen; Im Terminal hierher wechseln; cd; herunterladen; hochladen; Drag and Drop; ziehen und ablegen

## Erneut verbinden {#terminal-reconnect}

Wenn eine Verbindung nicht einfach funktioniert, sagt ein Hinweis unten im Bereich, was gerade geschieht, etwa **Verbinde…**, oder warum die Sitzung endete. Nach dem erneuten Verbinden beginnt die neue Sitzung in einer eigenen Zeile unter dem, was das Terminal zeigt. Bei einem seriellen Port geht der Text dort weiter, wo er aufgehört hat.

#### Wenn die Leitung abbricht

Geht eine Verbindung verloren, versucht Shellglow es von selbst erneut und meldet **Verbindung verloren. Neuer Versuch in** so und so vielen Sekunden. Die Wartezeit wächst nach jedem Versuch, bis zu einer Grenze (60 Sekunden, sofern in den [Einstellungen](#settings) nicht geändert).

Sie können das für einen Host mit **Bei Verbindungsabbruch neu verbinden** im Host-Editor ausschalten, oder für alle Hosts in den Einstellungen.

#### Wenn die Sitzung beendet ist

Endet die Sitzung, zum Beispiel weil Sie sich abgemeldet haben oder der Server die Verbindung geschlossen hat, sagt der Hinweis, warum. Wählen Sie **Erneut verbinden**, oder drücken Sie die **Eingabetaste** im Bereich, um sie neu zu starten. **Schließen** schließt den Bereich.

Wenn eine Verbindung immer wieder fehlschlägt, siehe [Verbindungsfehler](#trouble-connect) und [Wenn eine Sitzung endet](#trouble-ended).

@index: erneut verbinden; neu verbinden; Verbindung verloren; Erneut verbinden; abgebrochene Verbindung; Sitzung beendet

## Serverschlüssel {#terminal-server-keys}

Jeder SSH-Server hat einen Schlüssel, der beweist, dass er der Server ist, den Sie meinen. Shellglow merkt sich den Schlüssel jedes Servers und prüft ihn bei jeder Verbindung.

#### Ein neuer Server

Wenn Sie sich zum ersten Mal mit einem Server verbinden, fragt Shellglow, ob Sie ihm vertrauen, und zeigt seinen Fingerabdruck. **Sie haben sich noch nie mit diesem Server verbunden. Prüfen Sie, ob sein Fingerabdruck der erwartete ist.** Wählen Sie:

- **Vertrauen**, um zu verbinden und sich den Schlüssel zu merken;
- **Nur dieses Mal**, um zu verbinden, ohne ihn sich zu merken;
- **Abbrechen**, um aufzuhören.

#### Ein geänderter Schlüssel

Unterscheidet sich der Schlüssel eines Servers von dem, den Shellglow sich gemerkt hat, warnt es Sie, dass sich der Schlüssel des Servers geändert hat (**Der Schlüssel von**, gefolgt vom Namen des Servers, **hat sich geändert**), und zeigt beide Schlüssel (**Vorher:** und **Jetzt:**). **Jemand gibt sich vielleicht als dieser Server aus, oder er wurde neu installiert. Fahren Sie nur fort, wenn Sie den Grund kennen.** Wenn Sie unsicher sind, wählen Sie **Abbrechen** und fragen Sie die Person, die den Server betreut.

Die Einstellung **Unbekannte Host-Schlüssel** kann neue Server ohne Nachfrage akzeptieren oder jeden Server ablehnen, der nicht schon bekannt ist. Ein geänderter Schlüssel wird nie stillschweigend akzeptiert.

@index: Serverschlüssel; Host-Schlüssel; Fingerabdruck; Vertrauen; Nur dieses Mal; geänderter Schlüssel; bekannte Hosts; known_hosts
