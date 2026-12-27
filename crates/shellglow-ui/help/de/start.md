# Erste Schritte {#start}

Willkommen bei Shellglow. Dieses Kapitel führt Sie durch das Fenster, erklärt, was beim ersten Öffnen geschieht, und hilft Ihnen, Ihre erste Verbindung herzustellen.

Wenn Sie es eilig haben:

1. Tippen Sie eine Adresse wie **ssh anna@192.168.1.20** in das Feld oben auf der Seite **Hosts**.
2. Drücken Sie die **Eingabetaste**.
3. Beantworten Sie die Fragen, die Shellglow stellt: ob Sie dem Server vertrauen, und Ihr Passwort.

Alles andere in dieser Hilfe kann warten, bis Sie es brauchen. Drücken Sie auf jeder Seite **F1**, um direkt zum Teil der Hilfe über diese Seite zu springen.

@index: erste Schritte; Einstieg; Willkommen; Einführung; Erste Schritte

## Was Shellglow ist {#start-about}

Shellglow ist ein Arbeitsplatz, um andere Computer zu erreichen: Server, Netzwerkgeräte, virtuelle Maschinen und den Computer vor Ihnen. Es hält sie alle in einem Fenster.

Mit Shellglow können Sie:

- eine Liste Ihrer **Hosts** führen, in Gruppen geordnet, mit ihren Anmeldedaten;
- Terminals in Tabs öffnen und einen Tab in mehrere Bereiche teilen;
- Dateien durchsuchen und zwischen Ihrem Computer und einem Server kopieren;
- Tunnel öffnen, um Dienste zu erreichen, die nur von der anderen Seite aus sichtbar sind (**Weiterleitungen**);
- oft verwendete Befehle als **Snippets** aufbewahren und Makros aufzeichnen;
- **Skripte** schreiben, die auf vielen Hosts arbeiten und berichten, was sie gefunden haben;
- SSH-Schlüssel erstellen und verwalten, Protokolle führen, Netzwerkwerkzeuge verwenden und kleine Server auf diesem Computer betreiben;
- sich von KI-Programmen helfen lassen, aber nur mit Ihrer Erlaubnis.

Shellglow spricht SSH sowie Telnet, serielle Schnittstellen, VNC und mehrere andere Verbindungsarten (siehe [Verbindungsarten](#hosts-protocols)). Passwörter werden in einem verschlüsselten Tresor auf Ihrem Computer aufbewahrt (siehe [Der Tresor](#vault)) oder aus Ihrem Passwort-Manager gelesen.

Ihre Organisation hat vielleicht einiges für Sie festgelegt. Wo sie das getan hat, wird die Einstellung als verwaltet angezeigt und kann nicht geändert werden (siehe [Richtlinien des Unternehmens](#policies)).

@index: Shellglow; was es tut; Funktionen; SSH-Client; Terminalprogramm

## Das Fenster {#start-window}

Das Fenster von Shellglow hat drei Teile.

#### Die Leiste

An der linken Seite verläuft die Leiste, mit einem Eintrag für jede Seite: **Hosts**, **Terminals**, **Dateien**, **Weiterleitungen**, **Snippets**, **Skripte**, **Schlüssel**, **Protokolle**, **Werkzeuge** und **Lokale Server**. Unten befinden sich **KI-Zugriff** und **Einstellungen**. Die Zahl neben **Terminals** gibt an, wie viele Terminals geöffnet sind.

Klicken Sie oben auf das Shellglow-Logo, um die Leiste auf ihre Symbole einzuklappen, und klicken Sie erneut, um die Beschriftungen zurückzuholen. Bei einem schmalen Fenster klappt die Leiste von selbst ein. Ausgeklappt listet sie auch Ihre gespeicherten **Arbeitsbereiche** auf (siehe [Arbeitsbereiche](#start-workspaces)).

#### Die Titelleiste

Oben stehen Ihre Tabs, mit einer Schaltfläche **+** (**Neuer Tab**) nach dem letzten. Rechts befinden sich das Feld **Gehe zu oder ausführen…**, die Hilfe-Schaltfläche und die Fensterschaltflächen **Minimieren**, **Maximieren** und **Fenster schließen**. Ziehen Sie an einer leeren Stelle der Titelleiste, um das Fenster zu verschieben, und doppelklicken Sie darauf, damit das Fenster den Bildschirm füllt.

Wenn eine neue Version von Shellglow bereitsteht, erscheint in der Titelleiste eine Schaltfläche wie **Auf 1.4 aktualisieren** (siehe [Updates](#updates)).

#### Die Seite

Der Rest des Fensters zeigt die Seite, die Sie in der Leiste gewählt haben. Kleine Meldungen erscheinen für einige Sekunden unten rechts; manche haben eine Schaltfläche wie **Rückgängig**.

@index: Fenster; Leiste; Seitenleiste; Titelleiste; Seiten; Aufbau

### Die Befehlspalette {#start-palette}

Die Befehlspalette ist der schnellste Weg, in Shellglow irgendwohin zu gelangen. Öffnen Sie sie mit **Strg+K**, oder klicken Sie in der Titelleiste auf das Feld **Gehe zu oder ausführen…**.

Beginnen Sie zu tippen, und die Palette listet auf, was passt:

- Ihre Hosts, sodass Sie sich sofort mit einem verbinden können;
- Seiten von Shellglow, etwa **Einstellungen** oder **Schlüssel**;
- Ihre Snippets;
- Ihre Skripte, sobald die Seite Skripte sie aufgelistet hat;
- die Werkzeuge, nach Namen, etwa **Portscan** oder **Dateien vergleichen**;
- Aktionen, etwa das Öffnen eines neuen Tabs, **In alle Bereiche eingeben**, **Ausgabe aufzeichnen**, das Exportieren von Hosts oder das Öffnen dieser Hilfe.

Was Ihre Organisation ausgeschaltet hat, steht trotzdem in der Liste, mit einem Hinweis darauf.

Sie müssen keine ganzen Wörter tippen: Die Anfangsbuchstaben jedes Wortes, in der richtigen Reihenfolge, genügen. Wählen Sie mit den Tasten **Pfeil oben** und **Pfeil unten** und führen Sie das Gewählte mit der **Eingabetaste** aus. **Esc** schließt die Palette.

Sie können auch direkt eine Verbindung eingeben, zum Beispiel **ssh admin@10.0.0.5**. Passt nichts, sagt die Palette das und erinnert Sie daran, dass Sie **ssh user@host** eingeben können, um sich zu verbinden.

@index: Befehlspalette; Strg+K; Gehe zu oder ausführen; Schnellsuche; Tastatur

### Hilfe in der App {#start-help}

Diese Hilfe ist in Shellglow eingebaut und funktioniert daher ohne Internetverbindung.

- Drücken Sie **F1**, um die Hilfe beim Teil über die Seite zu öffnen, auf der Sie sich befinden.
- Oder klicken Sie auf die runde Schaltfläche **?** (**Hilfe**), direkt links neben dem Feld **Gehe zu oder ausführen…** in der Titelleiste.

Die Hilfe hat ein Inhaltsverzeichnis, einen Index der Begriffe und ein Suchfeld. Links im Text führen Sie zu anderen Teilen der Hilfe.

@index: Hilfe; F1; Handbuch; Benutzerhandbuch; Fragezeichen-Schaltfläche

## Der erste Start {#start-first}

Beim ersten Öffnen geht Shellglow direkt zur Seite **Hosts**. Ihre Liste ist leer, daher steht auf der Seite **Noch keine Hosts**, und sie bietet **Neuer Host** und **Importieren** an.

Hat Ihre Organisation einen Hinweis für Sie, wird er zuerst angezeigt: Lesen Sie ihn und wählen Sie **Akzeptieren**. Muss er akzeptiert werden, schließt **Ablehnen und beenden** Shellglow.

#### Den Tresor einrichten

Shellglow verlangt nicht, dass Sie zum Einstieg etwas erstellen. Um aber Passwörter auf diesem Computer aufzubewahren, braucht es seinen verschlüsselten Tresor. Solange es keinen gibt, fragt Shellglow einfach bei jeder Verbindung nach einem Passwort.

Um den Tresor zu erstellen, öffnen Sie **Einstellungen**, suchen **Tresor** und wählen neben **Noch kein Tresor** die Schaltfläche **Einrichten**. Sie werden:

1. ein Master-Passwort wählen und es zweimal eingeben, dann **Tresor erstellen** wählen;
2. einmal **Ihr Wiederherstellungscode** sehen: Schreiben Sie ihn auf oder bewahren Sie ihn in einem Passwort-Manager auf, und wählen Sie dann **Ich habe ihn gespeichert**;
3. eine PIN angeboten bekommen, damit Sie schnell zurückkehren können, nachdem Shellglow sich selbst gesperrt hat.

Das Kapitel [Der Tresor](#vault) erklärt all das ausführlich, einschließlich [der PIN](#vault-pin) und [des Wiederherstellungscodes](#vault-recovery).

@index: erster Start; Tresor; Master-Passwort; einrichten; Wiederherstellungscode; leere Host-Liste

## Die erste Verbindung {#start-quick}

Sie müssen einen Host nicht speichern, bevor Sie sich mit ihm verbinden. Auf der Seite **Hosts** steht im Feld oben **Host suchen oder ssh user@host eingeben**. Tippen Sie, wohin Sie möchten, und drücken Sie die **Eingabetaste** oder wählen Sie **Verbinden**.

Shellglow versteht, was Sie in einem Terminal tippen würden, zum Beispiel:

- **anna@server.example.com** oder **server.example.com**
- **ssh anna@server.example.com -p 2222**
- **anna@server.example.com:2222**
- **telnet 192.168.1.1**, **mosh**, **sftp**, **ftp**, **ftps**, **vnc**, **rdp** gefolgt von einer Adresse
- **serial COM3 115200**
- Links wie **sftp://anna@server.example.com**

Passt das Getippte genau zu einem gespeicherten Host, verbindet sich Shellglow stattdessen mit diesem Host. Ein in die Adresse getipptes Passwort wird weggelassen, und Sie werden ordnungsgemäß danach gefragt.

Wenn Sie einen Server zum ersten Mal erreichen, fragt Shellglow, ob Sie seinem Schlüssel vertrauen (siehe [Serverschlüssel](#terminal-server-keys)). Dann fragt es nach Benutzername und Passwort, sofern Sie nicht ein Schlüssel oder der SSH-Agent anmeldet (siehe [Anmelden](#hosts-sign-in)).

Die Sitzung öffnet sich in einem neuen Tab. Um sie für das nächste Mal zu behalten, klicken Sie mit der rechten Maustaste auf den Tab und wählen **Sitzung speichern** (siehe [Verlauf der Sitzungen](#hosts-history)).

@index: Schnellverbindung; verbinden; ssh user@host; erste Verbindung; Adresse; Port

## Arbeitsbereiche {#start-workspaces}

Ein Arbeitsbereich merkt sich eine Reihe von Tabs mit ihren geteilten Bereichen, damit Sie sie alle auf einmal wieder öffnen können. Das ist praktisch für Arbeit, zu der Sie zurückkehren, etwa „Webserver“ oder „das Labor“.

#### Einen Arbeitsbereich speichern

1. Öffnen Sie die Tabs und Bereiche, die Sie behalten möchten.
2. Klicken Sie auf der Seite **Terminals** in der Symbolleiste auf **Arbeitsbereich speichern** (das Diskettensymbol), oder suchen Sie es in der Befehlspalette.
3. Geben Sie unter **Name des Arbeitsbereichs** einen Namen ein und bestätigen Sie.

#### Einen Arbeitsbereich öffnen

Gespeicherte Arbeitsbereiche stehen in der Leiste unter **Arbeitsbereiche** (klappen Sie die Leiste aus, wenn Sie nur Symbole sehen). Klicken Sie auf einen, um seine Tabs und Bereiche wieder zu öffnen: Jeder Bereich verbindet sich mit seinem Host oder öffnet seine lokale Shell. Eine Schnellverbindung, die nie als Host gespeichert wurde, kann nicht wieder geöffnet werden und wird daher ausgelassen. Jede lokale Shell öffnet sich mit der Shell, die Sie dafür gewählt haben, in ihrem Ordner. Lässt sich ein Bereich nicht öffnen, etwa weil sein Host gelöscht wurde oder seine Shell nicht mehr installiert ist, öffnen sich die anderen Bereiche trotzdem, und eine Meldung nennt den Tab, in dem er war. Ein Arbeitsbereich aus einer älteren Version gibt nicht an, welche Shell ein lokaler Bereich hatte: Öffnen Sie diese Shells erneut und speichern Sie den Arbeitsbereich.

Um einen Arbeitsbereich zu entfernen, zeigen Sie darauf und klicken auf das erscheinende **×**, oder wählen Sie ihn mit der Tastatur aus und drücken Sie **Entf**.

#### Die letzte Sitzung zurückholen

Wenn Sie Shellglow starten und in Ihrer letzten Sitzung Tabs geöffnet waren, steht auf der Seite **Hosts** **In Ihrer letzten Sitzung waren Tabs geöffnet.** Wählen Sie **Wiederherstellen**, um sie wieder zu öffnen.

@index: Arbeitsbereiche; Arbeitsbereich speichern; Tabs wiederherstellen; Wiederherstellen; Gruppen von Tabs

## Infobereich und Schließen {#start-tray}

Shellglow legt ein Symbol in den Infobereich neben der Uhr. Klicken Sie darauf, um das Fenster zurückzuholen. Klicken Sie mit der rechten Maustaste darauf, um ein Menü zu öffnen:

- **Shellglow anzeigen**
- **Neues Terminal**
- **Gehe zu oder ausführen…**
- **Sperren**
- **KI-Zugriff stoppen** (siehe [Der KI-Notschalter](#ai-kill))
- **Shellglow beenden**

#### Das Fenster schließen

Wenn Sie das Hauptfenster zum ersten Mal schließen, fragt Shellglow **Shellglow im Infobereich weiterlaufen lassen?** Wählen Sie **Im Infobereich lassen**, damit Verbindungen, Weiterleitungen und lokale Server im Hintergrund weiterlaufen, oder **Beenden**, um alles zu schließen. Sie können Ihre Antwort später in den [Einstellungen](#settings) ändern.

Wenn durch das Schließen etwas enden würde, fragt Shellglow **Shellglow schließen?** und nennt, was enden würde, mit der Anzahl: verbundene Terminals, verbundene Remote-Desktops, laufende oder wartende Übertragungen, Übertragungen, die nach einem Neustart nicht fortgesetzt werden können, Dateien, die Sie in einem anderen Programm bearbeitet haben und die noch nicht an ihren Server zurückgesendet wurden, Hosts, auf denen noch ein Snippet läuft, und Skripte, die noch laufen. Nach Dokumenten mit ungespeicherten Änderungen wird vorher gefragt: siehe [Dateien bearbeiten](#files-edit). Wählen Sie **Schließen**, um zu beenden, oder **Abbrechen**, um wie bisher weiterzuarbeiten. Übertragungen, die nach einem Neustart fortgesetzt werden können, warten beim nächsten Start von Shellglow in der Liste (siehe [Kopieren und Übertragungen](#files-transfers)), und bearbeitete Dateien, die nicht zurückgesendet wurden, bleiben auf diesem Computer. Wird erneut gefragt, während die Frage offen ist, öffnet sich keine zweite. Dieselbe Frage kommt von der Schließen-Schaltfläche und von **Shellglow beenden** im Infobereich, außer wenn Shellglow gesperrt ist: siehe [Der Sperrbildschirm](#vault-lock).

Wenn nur noch Übertragungen laufen, die nach einem Neustart fortgesetzt werden können, hält **Schließen, wenn die Übertragungen fertig sind** Shellglow offen, bis sie fertig sind, und schließt es dann; **Geöffnet lassen** in der Meldung, die erscheint, nimmt das zurück.

Ob nach Terminals und Remote-Desktops gefragt wird, richtet sich nach **Vor dem Schließen einer laufenden Sitzung bestätigen** und **Vor dem Schließen eines verbundenen Desktops fragen** in den [Einstellungen](#settings). Nach allem anderen, was die Frage nennt, wird immer gefragt.

Unter Linux muss der Desktop einen Infobereich haben. KDE Plasma, Cinnamon, Xfce und Ubuntu haben einen; auf anderen GNOME-Desktops installieren und aktivieren Sie die Erweiterung **AppIndicator and KStatusNotifierItem Support**. Ohne Infobereich beendet das Schließen des Fensters Shellglow.

Unter macOS ist der Infobereich die Menüleiste oben am Bildschirm, und die Fragen und Einstellungen von Shellglow sagen **Menüleiste**, wo sie sonst Infobereich sagen würden. Klicken Sie dort auf das Symbol von Shellglow, um dasselbe Menü zu öffnen; **Shellglow anzeigen** holt das Fenster zurück. Ein Klick auf Shellglow im Dock oder das erneute Öffnen holt es ebenfalls zurück, auch wenn das Symbol in der Menüleiste nicht zu sehen ist, etwa hinter dem Kamerabereich.

Wenn etwas enden würde, fragt ⌘Q **Shellglow schließen?**, wie auch **Shellglow beenden** im Menü des Shellglow-Symbols, **Beenden** im Dock, das Abmelden, der Neustart und das Ausschalten. Fragt Shellglow, bricht der Mac das Abmelden, den Neustart oder das Ausschalten ab: Antworten Sie, und versuchen Sie es dann erneut. Ist Shellglow gesperrt und läuft noch etwas oder ist ein Dokument nicht gespeichert, beenden Sie Shellglow stattdessen ein zweites Mal; erst dann endet, was läuft, und Ungespeichertes geht verloren. Unter macOS noch nicht verfügbar: importierte Skripte (Ihre eigenen Lua-Skripte laufen), die Werkzeuge, die Systemangaben lesen (Hardware, belegte Ports, Netzwerkscan), Option als Meta im Terminal und eigene Standard-Tastenkürzel für den Mac (einige Standardtasten behält macOS für sich oder sie tippen Zeichen, einschließlich des Tab-Wechsels; siehe [Tastenkürzel](#shortcuts)).

@index: Infobereich; Taskleiste; Symbol im Infobereich; Menüleiste; schließen; beenden; im Hintergrund weiterlaufen; in den Infobereich minimieren; Dock; abmelden; ausschalten
