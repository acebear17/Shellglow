# Tastenkürzel {#shortcuts}

Alles in Shellglow ist mit der Tastatur erreichbar. Dieses Kapitel listet die vorhandenen Tastenkürzel auf, gruppiert danach, wo sie funktionieren, mit ihren Tasten im Auslieferungszustand. Die meisten lassen sich unter [Einstellungen › Tastenkürzel](#settings-keyboard-shortcuts) ändern, entfernen oder mit Tasten belegen; dort werden die Tasten immer so angezeigt, wie sie aktuell sind.

Einiges vorab:

- Solange Shellglow gesperrt ist, funktioniert außer der Hilfe kein Tastenkürzel: Nur der Sperrbildschirm nimmt Tasten an.
- Tastenkürzel mit **Strg+Umschalt** werden in Terminals verwendet, weil Programme auf dem Server die einfachen **Strg**-Tasten selbst verwenden (**Strg+C** stoppt dort einen Befehl).
- Solange ein Terminal die Tastatur hat, gehen Tasten, die seine Programme verwenden (etwa **Strg+K**, **Strg+R**, **Alt+B**, die Pfeiltasten und **F2** bis **F12**), an das Terminal, sofern Sie sie nicht selbst einer Aktion zugewiesen haben. Deshalb öffnet **Strg+K** die Palette überall außer in einem Terminal, bis Sie es für die Palette aufzeichnen.
- Das Kontextmenü eines Terminals, die Befehlspalette und die Tooltips von Schaltflächen zeigen die Tasten jeder Aktion so, wie sie aktuell sind.
- Die Tasten, mit denen Sie sich in einem Dialog oder einer Liste bewegen (**Tab**, die Pfeiltasten, **Eingabe**, **Esc**, **Leertaste**), sind dieselben wie in anderen Programmen und können nicht geändert werden.
- Unter Linux heißt die Windows-Taste **Super**. Kombinationen damit und andere Tasten, die das System für sich behält, können keine Tastenkürzel sein (siehe [Einstellungen › Tastenkürzel](#settings-keyboard-shortcuts)).
- Auf einem Mac tritt **Befehl** (⌘) in Tastenkürzeln an die Stelle von **Strg**, und Tasten werden mit den Symbolen des Mac angezeigt, etwa **⌘K**. Im Terminal gehört **Control** (⌃) weiterhin dem Terminal, und **⌘C** und **⌘V** kopieren und fügen ein, sofern Sie Kopieren oder Einfügen keine anderen Tasten geben. Programme im Terminal bekommen nie ⌘-Tasten, daher öffnet ⌘K die Palette auch dort.
- Auf einem Mac wechselt mit den Standardtasten kein Tastenkürzel den Tab: macOS behält **⌘Tab** und **⇧⌘Tab** für den Programmwechsel, und **Option** (⌥) mit einem Buchstaben oder einer Ziffer tippt ein Zeichen statt ein Tastenkürzel auszulösen, wovon **⌥1** bis **⌥9** (Tabs 1 bis 9), **⌥Z** (Zeilenumbruch) sowie die optionale Wahl **⌥F** zum Übernehmen eines Worts aus dem KI-Assistenten betroffen sind. macOS behält außerdem **⌘Leertaste** (Spotlight) und **⌘H** (Ausblenden). Tastenkürzel aus **⌘** mit einem Buchstaben erfordern eine lateinische Tastaturbelegung; auf kyrillischen, griechischen und ähnlichen Belegungen kopieren und fügen **⌘C** und **⌘V** im Terminal nicht ein (das Menü kopiert und fügt weiterhin ein). Sie können Aktionen unter [Einstellungen › Tastenkürzel](#settings-keyboard-shortcuts) andere Tasten zuweisen (Tasten mit **Control** (⌃) lassen sich noch nicht als Tastenkürzel verwenden).

@index: Tastenkürzel; Hotkeys; Tastenkombinationen; Tasten; Tastatur; Tastenkürzel ändern; Tasten für das Terminal

## Fenster und Seiten {#shortcuts-window}

Diese funktionieren überall im Hauptfenster.

- **F1**: öffnet diese Hilfe bei der Seite über den Ort, an dem Sie sich befinden.
- **Strg+K**: öffnet oder schließt die Befehlspalette (in einem Terminal erst, wenn Sie es für die Palette aufgezeichnet haben).
- **Strg+,** (Komma): öffnet die Einstellungen.
- **Strg+Umschalt+H**: öffnet Hosts.
- **Shellglow sperren**, **Neuer Host** und **Hosts importieren** haben keine Tasten, bis Sie ihnen welche zuweisen.
- **Tab** und **Umschalt+Tab**: wechseln zum nächsten oder vorherigen Bedienelement.
- **Leertaste** oder **Eingabe**: klickt auf die Schaltfläche, die die Tastatur hat, oder öffnet die Seite eines Eintrags der Leiste.
- **Entf**: entfernt einen gespeicherten Arbeitsbereich in der Leiste.

@index: F1; Hilfe; Strg+K; Strg+,; Strg+Umschalt+H; Tab; Tastenkürzel für Einstellungen

## Tabs und Bereiche {#shortcuts-tabs}

- **Strg+T**: ein neuer Tab.
- **Strg+Umschalt+T**: ein neues Terminal auf diesem Computer, mit Ihrer üblichen Shell.
- **Strg+Tab** und **Strg+Umschalt+Tab**: der nächste oder vorherige Tab.
- **Alt+1** bis **Alt+9**: zu Tab 1 bis 9 wechseln.
- **Strg+Umschalt+W**: schließt den Bereich, in dem Sie sich befinden.
- **Strg+Umschalt+D**: teilt den Bereich, mit dem neuen rechts.
- **Strg+Umschalt+E**: teilt den Bereich, mit dem neuen darunter.
- **Alt+Umschalt+Pfeil links**, **Pfeil rechts**, **Pfeil oben** und **Pfeil unten**: wechseln zum Bereich in dieser Richtung.
- **Strg+Alt+Umschalt** mit einer Pfeiltaste (unter Linux **Strg+Umschalt** mit einer Pfeiltaste, auf einem Mac **⇧⌘** mit einer Pfeiltaste): ändert die Größe des Bereichs in dieser Richtung (siehe [Geteilte Bereiche](#terminal-split)).
- **Strg+=** (oder **Strg+Plus**): vergrößert die Terminalschrift.
- **Strg+-**: verkleinert die Terminalschrift (auf der Seite Terminals).
- **Strg** und das Mausrad über einem Terminal: vergrößert oder verkleinert seine Schrift.

Die Tasten zum Teilen, Wechseln und Ändern der Größe funktionieren auf der Seite Terminals. **Strg+Umschalt+W** ebenso, und es schließt auch einen neuen Tab. Die so gewählte Schriftgröße ist die Einstellung **Schriftgröße im Terminal**.

@index: Tabs; Bereiche; teilen; Strg+T; Strg+Tab; Alt+1; Zoom; Schriftgröße; Textgröße

## In einem Terminal {#shortcuts-terminal}

- **Strg+Umschalt+C**: kopiert den markierten Text.
- **Strg+Umschalt+V** oder **Umschalt+Einfg**: fügt ein. Ein Klick mit der mittleren Maustaste fügt ebenfalls ein.
- **Strg+Umschalt+F**: sucht Text in diesem Terminal. Im Suchfeld springt **Eingabe** zum vorherigen Treffer, und **Esc** schließt es.
- **Strg+Umschalt+I**: schaltet den KI-Assistenten für den Host des Terminals, in dem Sie sich befinden, ein oder aus, wie die Roboter-Schaltfläche (siehe [KI-Assistent](#settings-assist)). Solange ein Vorschlag angezeigt wird, übernimmt **Pfeil rechts** ihn und **Strg+Pfeil rechts** ein Wort; **Esc** schließt einen Hinweis und erreicht trotzdem das Terminal.
- **Umschalt+Bild auf** und **Umschalt+Bild ab**: um einen Bildschirm zurück- und vorblättern.
- **Strg+Leertaste**: schlägt Befehle vor, die Sie schon verwendet haben. **Pfeil oben** und **Pfeil unten** bewegen sich durch sie, **Tab** oder **Eingabe** übernimmt einen, **Esc** schließt die Liste.
- **Eingabe**, nachdem eine Sitzung beendet ist: verbindet sich erneut mit dem Host.

Wenn Shellglow vor dem Einfügen nachfragt (mehrere Zeilen oder etwas, das gefährlich aussieht), fügt **Strg+Eingabe** ein und **Esc** bricht ab. Im Textfeld dieses Fensters fügt **Eingabe** eine Zeile hinzu; diese Tasten sind fest, wie die Tasten anderer Dialoge, und stehen nicht in der Liste der Tastenkürzel.

Jede andere Taste, einschließlich der Funktionstasten, geht an das Programm im Terminal. **Arbeitsbereich speichern** und **Dateien auf diesem Host** haben keine Tasten, bis Sie ihnen welche zuweisen.

@index: kopieren; einfügen; Strg+Umschalt+C; Strg+Umschalt+V; im Terminal suchen; Verlauf; Verlaufszeilen; Befehlsvorschläge; erneut verbinden

## In einem Dokument {#shortcuts-documents}

Diese funktionieren in einer Datei, die in einem Tab geöffnet ist (siehe [Dateien bearbeiten](#files-edit)). Sie stehen unter **Dokumente** in [Einstellungen › Tastenkürzel](#settings-keyboard-shortcuts).

- **Strg+S**: speichert das Dokument dort, wo seine Datei liegt.
- **Strg+Umschalt+S**: speichert es unter einem anderen Namen.
- **Strg+F**: sucht Text im Dokument. **Strg+H** sucht und ersetzt.
- **Strg+G**: geht zu einer Zeile anhand ihrer Nummer.
- **Alt+Z**: bricht Zeilen um, die breiter als der Bereich sind, oder hebt den Umbruch auf.
- **Strg+W**: schließt das Dokument. Bei nicht gespeicherten Änderungen wird vorher gefragt.
- **F5**: führt das Skript im Tab aus, so wie es gerade im Editor steht. **Umschalt+F5** stoppt es. In jedem anderen Dokument tun sie nichts (siehe [Ein Skript ausführen](#scripts-run)).
- **Neu einlesen** und **Mit gespeicherter Fassung vergleichen** haben keine Tasten, bis Sie ihnen welche zuweisen.

Die Tasten zum Bewegen im Text, Markieren, Kopieren, Einfügen und Rückgängigmachen sind die üblichen und können nicht geändert werden. Die Tasten für Tabs und Bereiche funktionieren weiter, während Sie in einem Dokument tippen.

In einem Vergleich geht **F8** oder **Alt+Pfeil unten** zur nächsten Änderung und **Umschalt+F8** oder **Alt+Pfeil oben** zur vorherigen (siehe [Dateien nebeneinander vergleichen](#files-compare)).

@index: Tasten für Dokumente; Strg+S; speichern; Strg+F; suchen; ersetzen; gehe zu Zeile; Zeilenumbruch; Strg+W; F5; Skript ausführen; Umschalt+F5; Skript stoppen; F8; nächste Änderung

## In einem Remotedesktop {#shortcuts-desktops}

Solange ein Remotedesktop die Tastatur hat, gehen alle anderen Tasten an den entfernten Computer.

- **Strg+Alt+Pos1**: gibt die Tastatur an Shellglow zurück. Ein Klick auf den Desktop übergibt sie ihm wieder.
- **Strg+Alt+Eingabe**: Vollbild, und zurück.
- **Strg+Alt+Ende**: sendet Strg+Alt+Entf an den entfernten Computer.

Weitere Tastenkombinationen, die Ihr eigener Computer für sich behält, stehen unter **Sondertasten senden** in der Symbolleiste des Desktops (siehe [Remotedesktops](#hosts-desktops)).

@index: Tasten im Remotedesktop; Strg+Alt+Pos1; Strg+Alt+Eingabe; Strg+Alt+Ende; Tastatur zurückgeben

## Befehlspalette {#shortcuts-palette}

Die Palette findet Hosts, Seiten, Snippets, Skripte, Werkzeuge und Aktionen und verbindet sich mit einer Adresse, die Sie eingeben, etwa ssh user@host.

- **Strg+K**: öffnet und schließt sie. Die Schaltfläche der Palette in der Titelleiste zeigt ihre Tasten so, wie sie aktuell sind.
- Tippen Sie, um zu suchen; Aktionen zeigen ihre Tasten daneben; **Pfeil oben** und **Pfeil unten** bewegen sich durch die Treffer.
- **Eingabe**: führt den hervorgehobenen aus.
- **Esc**: schließt sie.

@index: Befehlspalette; Strg+K; Schnellverbindung; Hosts suchen

## Dialoge, Listen und der Sperrbildschirm {#shortcuts-dialogs}

In Dialogen und Fragen:

- **Eingabe**: bestätigt (wie die Hauptschaltfläche).
- **Esc**: bricht ab und schließt. Im Host-Editor schließt es ihn, ohne zu speichern.
- **Tab** und **Umschalt+Tab**: wechseln zwischen den Bedienelementen des Dialogs; die Tastatur bleibt darin, bis er sich schließt.

In Listen und Bedienelementen:

- In einer Auswahlliste wählen **Pfeil oben** und **Pfeil unten** die vorherige oder nächste Möglichkeit.
- In einem Zahlenfeld gehen **Pfeil oben** und **Pfeil unten** einen Schritt nach oben oder unten.
- In einem Menü bewegen **Pfeil oben** und **Pfeil unten**, **Eingabe** wählt aus, **Esc** schließt.

Auf dem Sperrbildschirm:

- **Eingabe**: entsperrt mit dem, was Sie eingegeben haben.
- **Tab**: wechselt nur zwischen den Bedienelementen des Sperrbildschirms selbst.
- **Esc**, wenn nach einer PIN gefragt wird: stattdessen das Master-Passwort verwenden.
- In einem anderen Fenster von Shellglow (etwa einem entfernten Bildschirm) holen **Eingabe** oder **Leertaste** das Hauptfenster hervor, in dem Sie entsperren.

Siehe [Der Sperrbildschirm](#vault-lock).

@index: Dialoge; Esc; Eingabe; Sperrbildschirm; entsperren; Tab

## Das Hilfefenster {#shortcuts-help}

- **F1**, in jedem Fenster von Shellglow und auf dem Sperrbildschirm: öffnet die Hilfe bei der Seite über den Ort, an dem Sie sich befinden: den geöffneten Dialog, das angezeigte Werkzeug oder den Server, die Einstellungsseite oder die Seite des Fensters. Shellglow behält F1 dafür, sodass ein Programm in einem Terminal es nicht erhält.
- **Tab**: wechselt zwischen den Teilen des Hilfefensters (den Tabs Inhalt, Index und Suchen, der Liste, den Schaltflächen Zurück und Vorwärts, der Seite und den unter **Siehe auch** aufgeführten Seiten).
- **Alt+Pfeil links** und **Alt+Pfeil rechts**: zurück und vorwärts durch die Seiten, die Sie gesehen haben. Auch ihre Tasten können geändert werden; die Tooltips der Schaltflächen Zurück und Vorwärts zeigen sie.
- **Esc**: schließt das Hilfefenster, von überall darin, auch wenn in einem Feld Wörter eingegeben sind. Was Sie in Index und Suchen eingegeben haben, ist beim nächsten Öffnen noch da.

Auf den Tabs **Inhalt**, **Index** und **Suchen** öffnet **Eingabe** oder **Leertaste** den Tab.

Im Inhaltsbaum:

- **Pfeil oben** und **Pfeil unten**: die vorherige oder nächste Seite; **Pos1** und **Ende**: die erste oder letzte.
- **Pfeil rechts**: öffnet ein Kapitel (oder geht hinein, wenn es geöffnet ist); **Pfeil links**: schließt es oder geht zu seinem Kapitel hinauf.
- **Eingabe** oder **Leertaste**: öffnet oder schließt ein Kapitel.

Tippen Sie in den Tabs Index und Suchen in das Feld und drücken Sie dann **Pfeil unten**, um zur Liste zu gelangen. Dort bewegen **Pfeil oben**, **Pfeil unten**, **Pos1** und **Ende**, und **Eingabe** oder **Leertaste** öffnet die Seite.

Auf der Seite selbst scrollen **Pfeil oben** und **Pfeil unten** ein wenig, **Bild auf**, **Bild ab** und **Leertaste** einen Bildschirm, und **Pos1** und **Ende** gehen zum Anfang oder Ende.

@index: Hilfefenster; F1; Inhalt; Index; Hilfe durchsuchen; Alt+Pfeil links; zurück; Hilfe schließen; Esc
