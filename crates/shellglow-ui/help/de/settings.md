# Einstellungen {#settings}

In den Einstellungen legen Sie fest, wie Shellglow aussieht und sich verhält. Öffnen Sie sie mit **Einstellungen** unten in der Leiste links, oder drücken Sie **Strg+,** (Strg und Komma).

Die Seite hat zwei Spalten. Links steht die Liste der Einstellungsseiten, in Gruppen; rechts stehen die Einstellungen der gewählten Seite, eine pro Zeile, unter einer Zeile, die sagt, wozu die Seite dient. Eine Zeile zeigt den Namen der Einstellung, eine kurze Erklärung und ihr Bedienelement: einen Schalter, eine Auswahlliste, ein Zahlenfeld mit kleinen Pfeilen oder ein Textfeld.

Die Gruppen und ihre Seiten, der Reihe nach:

- **Allgemein**: **Oberfläche**, **Terminal**, **Tastenkürzel**, **Hervorhebung** und **Dokumente**.
- **Verbindungen**: **Hosts**, **SSH**, **Remotedesktops**, **Dateiübertragung** und **Portweiterleitung**.
- **Werkzeuge**: **Netzwerkwerkzeuge**, **Lokale Server** und **Skripte**.
- **Daten**: **Verlauf** und **Sitzungsprotokolle**.
- **Sicherheit**: **Tresor**, **Passwort-Manager**, **KI-Zugriff** und **KI-Assistent**.
- **Anwendung**: **Updates** und **Über**.

Die Gruppennamen sind nur Überschriften: **Tab** springt von Seite zu Seite und überspringt sie. Jede Seite hat ihre eigene Seite in dieser Hilfe. Snippets und SSH-Schlüssel haben keine eigene Einstellungsseite: Snippets folgen den Einstellungen unter **Terminal**, und Schlüssel werden im Tresor aufbewahrt (siehe [Schlüssel](#keys)).

Manche Zeilen erscheinen nur, wenn sie eine Bedeutung haben: **Beim Schließen des Fensters** gibt es nur mit Infobereich, und **Wenn der Platz voll ist** erscheint nur, solange **Speicherplatz für alle Protokolle (MB)** nicht 0 ist.

#### Wie Änderungen wirksam werden

Es gibt keine Schaltfläche zum Speichern. Eine Änderung wird gespeichert, sobald Sie sie vornehmen.

- Schalter und Listen wirken sofort.
- Klicken Sie in einem Zahlenfeld auf die Pfeile (oder drücken Sie **Pfeil oben** und **Pfeil unten**), um einen Schritt nach oben oder unten zu gehen, oder geben Sie eine Zahl ein und drücken Sie die **Eingabetaste**. Große Zahlen ändern sich in größeren Schritten. Eine Zahl außerhalb des erlaubten Bereichs wird nicht angenommen.
- Ein Textfeld wird gespeichert, wenn Sie die **Eingabetaste** drücken oder zu einem anderen Bedienelement wechseln. Wo ein Feld eine Liste enthält, trennen Sie die Einträge durch Kommas.
- Änderungen an Terminal und Farben erreichen die bereits offenen Terminals sofort. SSH-Einstellungen gelten ab der nächsten Verbindung.

Kann ein Wert nicht verwendet werden, sagt eine kurze Meldung, warum, und der alte Wert bleibt.

#### Einstellungen, die Ihre Organisation verwaltet

Ihre Organisation kann Einstellungen per Richtlinie für alle festlegen. Eine so festgelegte Zeile zeigt statt ihrer Erklärung **Von Ihrer Organisation verwaltet** mit einem Schloss, und ihr Bedienelement ist ausgegraut und lässt sich nicht ändern. Eine so festgelegte Akzentfarbe wird als einzige angezeigt. **Über**, dann **Richtlinien**, listet jeden Wert, den eine Richtlinie festgelegt hat, und woher er kommt. Siehe [Richtlinien der Organisation](#policies).

Die Einstellungen unter **KI-Zugriff** funktionieren anders: Eine Richtlinie kann sie nur strenger machen, sodass Sie sie innerhalb der verbleibenden Grenzen weiterhin ändern können.

#### Einstellungen und Hosts

Viele SSH- und Terminaleinstellungen sind der Ausgangspunkt für jeden Host. Ein Host kann in seinem eigenen Editor anders wählen (siehe [Einen Host hinzufügen und bearbeiten](#hosts-add)), zum Beispiel um für ein einzelnes altes Gerät alte Algorithmen zu erlauben. Verwaltet Ihre Organisation eine Einstellung, gilt ihr Wert für jeden Host.

@index: Einstellungen; Optionen; Präferenzen; Strg+,; Von Ihrer Organisation verwaltet; durch Richtlinie gesperrte Einstellung; Einstellungen speichern

## Oberfläche {#settings-interface}

Wie das Fenster aussieht.

- **Anzeigesprache**: die Sprache des Fensters. **Automatisch** (der Standard) folgt dem System; Sie können auch **Englisch (UK)**, **Portugiesisch (Portugal)**, **Deutsch**, **Französisch** oder **Spanisch** wählen. Die Änderung erscheint sofort.
- **Farbschema**: die Farben des Fensters. **Automatisch** (der Standard) folgt dem hellen oder dunklen Modus des Systems; Sie können auch **Dunkel**, **Hell** oder **Hoher Kontrast** wählen.
- **Akzentfarbe**: die Farbe von Schaltflächen, Auswahl und anderen Hervorhebungen. Wählen Sie eine der Farben oder geben Sie eine als **#RRGGBB** ein. Die erste, **Die des Farbschemas**, ist der Standard, ebenso ein leeres Feld. Eine schlecht lesbare Farbe wird heller oder dunkler gemacht. Hat Ihre Organisation eine gewählt, lässt sie sich nicht ändern.
- **Bewegung reduzieren**: schaltet Animationen der Oberfläche aus. Standardmäßig aus. Verlangt Ihr System weniger Bewegung, tut Shellglow das ohnehin, und die Einstellung sagt es: unter Windows, wenn **Animationseffekte** aus ist, unter Linux, wenn Ihr Desktop weniger Bewegung verlangt oder seine Animationen aus sind (GNOME, KDE Plasma und andere, die es Programmen mitteilen). Eine Änderung im System wird bemerkt, wenn Sie zu Shellglow zurückkehren.
- **Transparenz reduzieren**: ersetzt durchscheinende Flächen durch deckende. Standardmäßig aus. Unter Windows gilt es auch, solange **Transparenzeffekte** aus ist. Linux-Desktops haben keine solche Einstellung, der Shellglow folgen könnte.
- **Beim Schließen des Fensters** (mit Infobereich): was die Schließen-Schaltfläche tut. Beim ersten Schließen fragt Shellglow und merkt sich Ihre Antwort. **Fragen** fragt jedes Mal; **Im Infobereich weiterlaufen** hält Shellglow im Infobereich, sodass Verbindungen, Weiterleitungen und Server weiterlaufen; **Beenden** schließt Shellglow. Unter macOS ist der Infobereich die Menüleiste, und die Wahl heißt dort **In der Menüleiste weiterlaufen**.
- **Textgröße**: die Größe des Oberflächentexts. **Klein** (100 %), **Mittel** (110 %, die Vorgabe), **Groß** (125 %) oder **Sehr groß** (150 %). Legt Ihre Organisation eine andere Größe fest, wird sie als Prozentwert angezeigt.

Die Größe des Texts in Terminals wird stattdessen auf der Seite [Terminal](#settings-terminal) festgelegt.

@index: Sprache; Anzeigesprache; Farbschema; Akzentfarbe; Design; dunkler Modus; Dunkelmodus; hoher Kontrast; Animationen; Infobereich; Textgröße; Schriftgröße

## Terminal {#settings-terminal}

Wie Terminals aussehen und wie sich Kopieren und Einfügen verhalten. Siehe auch [Terminals](#terminal).

- **Terminalschrift**: die Schriftart der Terminals. **JetBrains Mono** (der Standard), **Cascadia Mono**, **Fira Code**, **Hack** und **Source Code Pro** werden immer mit Shellglow geliefert; die Liste bietet außerdem bekannte Festbreitenschriften an, die auf diesem Computer installiert sind.
- **Schriftgröße im Terminal**: in Punkt, von 6 bis 72. Der Standard ist 13. **Größere Schrift** und **Kleinere Schrift** (**Strg+=** und **Strg+-**, sofern Sie sie nicht geändert haben) ändern sie ebenfalls.
- **Verlaufszeilen**: wie viele Zeilen jedes Terminal behält, nachdem sie oben hinausgerollt sind. Der Standard ist 100000.
- **Speicher für den Verlauf**: wie viel Speicher der Verlauf aller Terminals zusammen belegen darf, in MB, von 128 bis 65536. Der Standard ist 1024. Kurz davor behält Shellglow ältere Zeilen in kompakter Form; Sie können weiterhin in ihnen blättern, suchen und kopieren. Erst wenn das nicht reicht, werden die ältesten Zeilen verworfen, und das Terminal sagt es, wenn Sie bis zur ältesten Zeile blättern.
- **Cursorform**: **Block** (der Standard), **Balken** oder **Unterstrich**.
- **Blinkender Cursor**: lässt den Cursor blinken. Standardmäßig aus.
- **Terminal-Farbschema**: **Automatisch** (der Standard) passt zum Farbschema der Oberfläche; die Liste enthält außerdem eingebaute Schemata wie Yard Night, Yard Day, Nord, Dracula und Solarized.
- **Beim Markieren kopieren**: kopiert Text, sobald Sie ihn markieren. Standardmäßig aus.
- **Mit Rechtsklick einfügen**: Ein Rechtsklick fügt ein, statt das Menü zu öffnen. Standardmäßig aus.
- **Vor dem Einfügen mehrerer Zeilen warnen**: fragt nach, bevor Text mit mehr als einer Zeile eingefügt wird. Standardmäßig an.
- **Vor gefährlichem Einfügen warnen**: fragt nach, bevor Text eingefügt wird, der wie ein zerstörerischer Befehl aussieht oder Steuerzeichen verbirgt. Standardmäßig an.
- **Pause zwischen eingefügten Zeilen (ms)**: eine Pause nach jeder eingefügten Zeile, für langsame serielle Geräte. Der Standard ist 0.
- **Bracketed Paste**: kennzeichnet eingefügten Text, damit Programme, die das verstehen, ihn nicht so ausführen, als wäre er getippt. Standardmäßig an.
- **Worttrennzeichen**: die Zeichen, die ein Wort beenden, wenn Sie zum Markieren doppelklicken. Standardmäßig: Leerzeichen, Tabulator, Klammern, Anführungszeichen, Komma, Semikolon und der senkrechte Strich.
- **Fetten Text in hellen Farben anzeigen**: standardmäßig aus.
- **Zwischenablage-Zugriff durch entfernte Programme**: ob Programme in einem Terminal Text in Ihre Zwischenablage legen dürfen. **Aus** oder **Nur kopieren** (der Standard). Lesen können sie sie nie: **Kopieren und einfügen** wirkt wie **Nur kopieren**. Remotedesktops haben eine eigene Einstellung für die Zwischenablage.
- **Anklickbare Links**: macht Links in der Ausgabe anklickbar. Standardmäßig an.
- **Tabs mit neuer Ausgabe markieren**: setzt eine Markierung auf Hintergrund-Tabs mit neuer Ausgabe. Standardmäßig an.
- **Vor dem Schließen einer laufenden Sitzung bestätigen**: fragt nach, bevor ein Tab oder Bereich geschlossen wird, dessen Terminal noch verbunden ist. Standardmäßig an.

@index: Schrift; Schriftart; Schriftgröße; Verlauf; Verlaufszeilen; Scrollback; Cursor; Farbschema; Kopieren und Einfügen; gefährliches Einfügen; Zwischenablage

## Tastenkürzel {#settings-keyboard-shortcuts}

Jede Aktion, die eine Taste auslösen kann, nach Bereich gruppiert (**Anwendung**, **Hosts**, **Tabs**, **Bereiche**, **Terminal**, **Dateien**, **KI-Assistent**, **Remotedesktops**, **Dokumente** und **Hilfefenster**), mit ihren aktuellen Tasten. Die Liste der Tasten steht unter [Tastenkürzel](#shortcuts).

- **Aktion oder Tasten suchen**: Geben Sie einen Teil des Namens einer Aktion, ihrer Wirkung oder ihrer Tasten ein, etwa **Strg+Umschalt**.
- **Ändern**: Ein kleines Fenster fragt nach den neuen Tasten. Drücken Sie sie: Sie erscheinen, während Sie sie drücken, und die Zeile darunter sagt, was sie bedeuten. **Speichern** übernimmt sie. Hat eine andere Aktion diese Tasten, wird sie genannt, und die Schaltfläche heißt **Ersetzen**, womit diese Aktion keine Tasten mehr hat; **Abbrechen** lässt alles, wie es war. **Esc** bricht ebenfalls ab, und **Erneut versuchen** wartet auf andere Tasten. Nichts ändert sich, bevor Sie speichern, und die Tastatur kehrt danach zur Zeile der Aktion zurück.
- **Entfernen**: Die Aktion behält keine Tasten; sie lässt sich weiterhin über die [Befehlspalette](#start-palette) oder ihre Schaltfläche ausführen.
- **Zurücksetzen**: gibt der Aktion ihre Standardtasten zurück. Hat inzwischen eine andere Aktion diese Tasten, fragt Shellglow, bevor jene ohne Tasten bleibt.
- **Alle zurücksetzen**: Nach Ihrer Bestätigung erhält jede Aktion ihre Standardtasten zurück.

Eine geänderte Zeile zeigt **Geändert** und was ihre Standardtasten sind. Gespeichert werden nur Ihre Änderungen, in Ihren eigenen Einstellungen, sodass neue Standardtasten einer späteren Version weiterhin die Aktionen erreichen, die Sie nicht angefasst haben. Änderungen, die Shellglow nicht verwenden kann (eine Aktion, die es nicht mehr gibt, Tasten, die es nicht lesen kann), werden übersprungen und im Protokoll vermerkt.

Manche Tasten lassen sich nicht verwenden. Eine Taste, die ein Zeichen tippt, etwa ein Buchstabe oder die **Leertaste**, braucht **Strg** oder **Alt** dazu. Tasten, die das System oder der Desktop zuerst abfängt, werden mit Begründung abgelehnt: alles mit der **Win**- oder **Super**-Taste, **Strg+Alt+Entf**, **Druck**, **Alt+Tab**, **Alt+F4**, **Alt+Leertaste** und **Alt+Esc**; unter Windows außerdem **Strg+Esc**; unter Linux außerdem **Strg+Alt+F1** bis **F12**, **Strg+Alt+Rücktaste**, **Strg+Alt+L**, **Strg+Alt+T**, **Strg+Alt** mit einer Pfeiltaste, **Alt+F1**, **Alt+F2**, **Alt+F7**, **Alt+F8** und **Alt+F10**. Gibt eine gespeicherte Liste einer Aktion eine Taste, die allein ein Zeichen tippt, wird diese Zeile übersprungen und im Protokoll vermerkt. Auf einem Mac gilt die Linux-Liste, mit ⌘ anstelle von Strg, und Tasten mit Control (⌃) können noch nicht verwendet werden.

Auf Tastaturen, bei denen **AltGr** wie **Strg+Alt** wirkt, wird eine **Strg+Alt**-Taste, die AltGr in ein anderes Zeichen verwandelt (etwa **@**, **€** oder **{**), als dieses Zeichen erkannt, sodass ein Tastenkürzel sie nicht über ihren Buchstaben verwenden kann.

Programme in einem Terminal verwenden selbst viele Tasten (**Strg+A**, **Strg+R** oder **Alt+B** einer Shell, **F2** bis **F12** eines Editors, die Pfeiltasten). Wenn Sie eine davon einer Aktion geben, warnt Sie das Fenster, dass das Terminal sie nicht mehr erhält. Solche Tasten gehören dem Terminal, solange es die Tastatur hat, es sei denn, Sie haben sie selbst einer Aktion gegeben: **Strg+K** öffnet die Befehlspalette von überall sonst, erreicht in einem Terminal aber die Shell, bis Sie es für die Palette aufzeichnen.

Die Tasten unter **KI-Assistent** (einen Vorschlag oder ein Wort übernehmen, einen Hinweis schließen) wirken nur, solange ein Vorschlag oder Hinweis angezeigt wird. Legt Ihre Organisation Tasten fest, zeigen deren Zeilen **Von Ihrer Organisation verwaltet** und lassen sich nicht ändern; verwaltet sie die ganze Liste, sagt die Seite das.

@index: Tastenkürzel; Tastenkombination; Shortcut; Tastenkürzel ändern; Tasten neu belegen; Tastenkürzel zurücksetzen; Tastenkürzel entfernen; reservierte Tasten; Tastenkonflikt

## Hervorhebung {#settings-highlighting}

Die Wörter, die Terminals einfärben. Nur die Anzeige ändert sich: Was Sie kopieren, suchen oder aufzeichnen, bleibt genau so, wie das Programm es geschrieben hat, und Vollbildprogramme behalten ihre eigenen Farben. Siehe auch [Terminals](#terminal).

- **Schlüsselwörter hervorheben**: schaltet die Hervorhebung ein oder aus. Standardmäßig eingeschaltet. Ausgeschaltet verwendet ein Host oder eine Sitzung mit eigenem Profil dieses weiterhin: Wählen Sie dort **Keine**, um nichts einzufärben.
- **Profil für Terminals**: die Regeln, die Terminals verwenden. Standardmäßig **Standard**.

Ein Profil ist eine Liste von Regeln. Shellglow enthält Profile für Shells, Protokolle, SQL und viele Systeme und Werkzeuge, etwa Cisco IOS, MikroTik RouterOS, Proxmox, Docker, Kubernetes und Terraform.

#### Welches Profil ein Terminal verwendet

1. Das für diese Sitzung gewählte: Klicken Sie mit der rechten Maustaste auf das Terminal (mit Strg, solange **Mit Rechtsklick einfügen** eingeschaltet ist) und wählen Sie **Hervorhebung…**. Es gilt, bis die Sitzung geschlossen wird.
2. Das für den Host gewählte, im Editor des Hosts unter **Terminal**.
3. Das unter **Profil für Terminals**, solange **Schlüsselwörter hervorheben** eingeschaltet ist.

Legt Ihre Organisation das Profil fest, verwenden alle Terminals dieses.

#### Ein Profil anpassen

- **Profil ansehen oder ändern** zeigt die Regeln eines Profils. Änderungen werden sofort gespeichert, und offene Terminals übernehmen sie.
- **Neu** beginnt ein leeres Profil; **Duplizieren** geht vom angezeigten aus.
- Auch die in Shellglow enthaltenen Profile lassen sich ändern. **Standard wiederherstellen** bringt ihre eigenen Regeln zurück.
- **Löschen** entfernt ein eigenes Profil. Terminals, die es verwendet haben, nehmen die nächste Wahl aus der Liste oben.

#### Regeln

Passen zwei Regeln auf denselben Text, färbt ihn die obere ein: Mit den Pfeilen verschieben Sie eine Regel. Der Schalter schaltet eine Regel aus, ohne sie zu verlieren. Klicken Sie auf den Stift, um sie zu ändern:

- **Suchen nach**: was gefunden werden soll. Ein **Regulärer Ausdruck** beschreibt es; **Genauer Text** findet die Zeichen so, wie Sie sie eingeben. Kann das Muster nicht verwendet werden, steht der Grund darunter, und die anderen Regeln funktionieren weiter.
- **Einzufärbende Gruppe**: färbt nur diesen Teil eines regulären Ausdrucks ein. In **user=(\w+)** ist Gruppe 1 nur der Name. Leer wird alles eingefärbt.
- **Nur ganze Wörter** und **Groß-/Kleinschreibung beachten** grenzen ein, was gefunden wird.
- **Textfarbe** und **Hintergrund**: eine der sechzehn Farben des Farbschemas des Terminals, eine Zahl bis 255 oder eine genaue Farbe wie #ff8800.
- **Farben von Programmen behalten**: Text, den ein Programm selbst eingefärbt hat, bleibt, wie er ist.

Die **Vorschau** zeigt die Regeln bei der Arbeit, gezeichnet wie in einem Terminal. Fügen Sie eigene Ausgaben in das Feld darüber ein, um sie auszuprobieren.

#### Profile weitergeben

**Exportieren** speichert das angezeigte Profil in einer Datei. **Importieren** liest eine Datei und zeigt, was darin steht, bevor sich etwas ändert: Gibt es bereits ein Profil mit diesem Namen, wählen Sie **Ersetzen**, **Beide behalten** oder **Überspringen**. Diese Dateien enthalten nur Regeln, nie etwas, das ausgeführt wird.

@index: Hervorhebung; Schlüsselwörter hervorheben; Profile; Regeln; regulärer Ausdruck; Farben in der Ausgabe; Profile importieren; Profile exportieren

## Dokumente {#settings-documents}

In einem Tab geöffnete Dateien: wo sie geöffnet werden, Zeilenumbruch, Zeilennummern und Einrückung. Siehe [Dateien bearbeiten](#files-edit).

- **Dateien in Shellglow öffnen**: Eine Datei, auf die Sie auf der Seite **Dateien** doppelklicken, öffnet sich in einem Tab in Shellglow. Standardmäßig an. Ausgeschaltet öffnet sie sich in dem Programm, das Ihr System dafür vorsieht. **Bearbeiten** und **In anderem Programm öffnen** bleiben in jedem Fall im Menü der Datei.
- **Lange Zeilen umbrechen**: bricht Zeilen um, die breiter als der Bereich sind, wenn ein Dokument geöffnet wird. Standardmäßig aus. Jedes Dokument lässt sich über seine Symbolleiste oder mit **Alt+Z** umstellen.
- **Zeilennummern anzeigen**: nummeriert die Zeilen eines Dokuments. Standardmäßig an. Offene Dokumente folgen sofort.
- **Tabulatorbreite**: wie viele Spalten ein Tabulator in einem Dokument einnimmt, von 1 bis 16. Der Standard ist 4.
- **Mit Leerzeichen einrücken**: Die Taste **Tab** fügt in einem neuen Dokument Leerzeichen ein. Standardmäßig an. Ausgeschaltet fügt sie einen Tabulator ein. Eine Datei, die bereits eine eigene Einrückung hat, behält sie.

Abgesehen von den Zeilennummern gilt eine Änderung für die Dokumente, die Sie von da an öffnen.

Die Tasten für Dokumente stehen unter [Tastenkürzel](#settings-keyboard-shortcuts), unter **Dokumente**.

@index: Dokumente; Texteditor; Zeilenumbruch; Zeilennummern; Tabulatorbreite; Einrückung; Leerzeichen oder Tabulatoren; Dateien in Shellglow öffnen

## Hosts {#settings-hosts}

- **Anzeigen, welche Hosts nicht erreichbar sind**: Ab und zu öffnet Shellglow eine Verbindung zum Port jedes gespeicherten Hosts, um zu sehen, ob er antwortet, ohne sich anzumelden, und graut Hosts aus, die wiederholt nicht antworten. Standardmäßig an. Siehe [Nicht erreichbare Hosts](#hosts-offline).
- **Hosts importieren**: Wählen Sie **Importieren**, um Hosts aus einem anderen Programm oder einer Datei zu übernehmen. Siehe [Importieren und exportieren](#hosts-import).
- **Hosts exportieren**: Wählen Sie **Exportieren**, um Ihre Hosts und Gruppen in einer Datei zu speichern, ohne die Angabe, wo ihre Passwörter aufbewahrt werden.

@index: nicht erreichbare Hosts; Erreichbarkeit; Hostprüfung; Hosts importieren; Hosts exportieren

## SSH {#settings-ssh}

Wie SSH-Verbindungen hergestellt werden. Die meisten davon sind der Ausgangspunkt für jeden Host, und ein Host kann in seinem Editor anders wählen. Sie gelten ab der nächsten Verbindung.

- **Keep-Alive-Intervall (Sekunden)**: wie oft eine kleine Nachricht prüft, ob der Server noch da ist. Der Standard ist 60; 0 schaltet es aus.
- **Automatisch neu verbinden**: verbindet erneut, wenn eine Verbindung abbricht. Standardmäßig an.
- **Längste Wartezeit zwischen Verbindungsversuchen (Sekunden)**: Die Wartezeiten wachsen nach jedem gescheiterten Versuch, bis zu diesem Wert. Der Standard ist 60.
- **Post-Quanten-Schlüsselaustausch**: bevorzugt einen Schlüsselaustausch, der künftigen Quantencomputern standhält. Standardmäßig an.
- **Veraltete Algorithmen erlauben**: bietet alte, schwächere Algorithmen an. Standardmäßig aus. Für ein einzelnes altes Gerät schalten Sie stattdessen im Editor dieses Hosts **Alte Algorithmen erlauben** ein.
- **Unbekannte Host-Schlüssel**: was mit einem noch nie gesehenen Server geschieht. **Jedes Mal fragen** (der Standard), **Neuen Servern vertrauen** oder **Nur bekannte Server**. Ein geänderter Schlüssel wird nie ohne Nachfrage akzeptiert (siehe [Der Schlüssel des Servers hat sich geändert](#trouble-host-key)).
- **SSH-Agent**: **System-Agent** (der Standard) verwendet den SSH-Agent Ihres Systems für Schlüssel; **Aus** nicht.
- **SSH-Agent weiterleiten**: lässt den entfernten Host die Schlüssel Ihres lokalen Agents verwenden. Standardmäßig aus.
- **X11-Weiterleitung**: zeigt entfernte grafische Programme auf einem X-Server an, der auf diesem Computer installiert ist. Standardmäßig aus.
- **Nicht vertrauenswürdige X11-Weiterleitung**: Der X-Server schränkt weitergeleitete Programme ein, sodass sie andere Fenster, Tastatureingaben oder die Zwischenablage Ihrer anderen (vertrauenswürdigen) Programme auf diesem Computer nicht lesen können, wobei weitergeleitete nicht vertrauenswürdige Programme einander weiter sehen können; manche Programme funktionieren dann nicht. Dafür sind das Programm xauth und ein X-Server mit der Erweiterung SECURITY nötig (unter Windows wird xauth in den Standardordnern von VcXsrv und Xming unter Programme und im PATH gesucht; bei einer anderen Installation fügen Sie den Ordner mit xauth dem PATH hinzu). Lässt sich das auf diesem Computer nicht einrichten, wird nichts weitergeleitet und eine Meldung nennt den Grund. Auch die Ablehnung durch einen Server wird gemeldet. Wirkt nur, wenn auch **X11-Weiterleitung** eingeschaltet ist (beim Host **X11 weiterleiten**). Standardmäßig aus; ein Host kann es in seinem Editor mit **Nicht vertrauenswürdige X11-Weiterleitung** für sich einschalten.
- **Komprimierung**: komprimiert den Datenverkehr, was bei langsamen Leitungen hilft. Standardmäßig aus.
- **Fernüberwachung**: zeigt die Prozessor-, Arbeitsspeicher-, Festplatten- und Netzwerkauslastung des verbundenen Hosts. Standardmäßig an.
- **Überwachungsintervall (Sekunden)**: Bleibt es unverändert, werden die Werte etwas öfter als einmal pro Sekunde aktualisiert; sobald Sie eine Zahl festlegen, alle so viele Sekunden.

@index: SSH; Keep-Alive; neu verbinden; Wiederverbindung; Post-Quanten; veraltete Algorithmen; Host-Schlüssel; SSH-Agent; X11; Komprimierung

## Remotedesktops {#settings-remote-desktops}

Wie RDP- und VNC-Hosts geöffnet und angezeigt werden. Die meisten davon sind der Ausgangspunkt für jeden Host, und ein Host kann in seinem Editor anders wählen. Sie gelten ab der nächsten Verbindung. Siehe auch [Remotedesktops](#hosts-desktops).

- **RDP und VNC öffnen in**: **In einem Shellglow-Tab** (der Standard) verwendet Shellglows eigenen Client; **Dem Programm des Systems** startet die Remotedesktopverbindung, FreeRDP oder einen auf diesem Computer installierten VNC-Viewer.
- **Verschlüsselung verlangen**: lehnt einen Remotedesktop ab, der weder verschlüsselt ist noch über SSH erreicht wird. RDP ist immer verschlüsselt, es geht also um VNC. Standardmäßig aus: Ein unverschlüsselter VNC-Bildschirm wird erst angezeigt, nachdem Sie eine Warnung bestätigt haben. Shellglow hat sich dann aber schon angemeldet, sodass jemand im Netzwerk das Passwort ermitteln könnte, wenn der Server eines verlangt.
- **Anmeldung vor der Sitzung verlangen (NLA)**: lehnt RDP-Server ab, die erst auf ihrem eigenen Bildschirm anmelden, nachdem die Sitzung begonnen hat. Standardmäßig aus.
- **Nur Zertifikate, denen dieser Computer vertraut**: lehnt einen RDP-Server ab, dessen Zertifikat das System nicht als vertrauenswürdig einstuft, statt zu fragen, ob es angenommen werden soll. Standardmäßig aus. Ein geändertes Zertifikat wird nie ohne Nachfrage angenommen.
- **Zwischenablage mit Remotedesktops**: in welche Richtung kopierter Text gehen darf. **Aus** (der Standard), **Zum entfernten Computer**, **Vom entfernten Computer** oder **In beide Richtungen**. Es wird nur Text geteilt, nie Dateien oder Bilder.
- **Entfernten Bildschirm anzeigen**: was geschieht, wenn der entfernte Bildschirm nicht so groß ist wie sein Bereich. **An den Bereich anpassen** (der Standard), **Tatsächliche Größe** oder **Zum Füllen strecken**.
- **Größe des entfernten Bildschirms**: `window` (der Standard) gibt dem entfernten Bildschirm die Größe seines Bereichs und folgt ihr; oder eine feste Größe wie `1920x1080`.
- **Remotedesktops automatisch erneut verbinden**: verbindet erneut, wenn die Verbindung abbricht, und wartet nach jedem Versuch länger. Standardmäßig an.
- **Zeitlimit für Remotedesktop-Verbindungen**: wie viele Sekunden jeder Schritt des Verbindens dauern darf. Der Standard ist 20.
- **Vor dem Schließen eines verbundenen Desktops fragen**: fragt, bevor ein Tab oder Bereich mit einem verbundenen Remotedesktop geschlossen wird. Standardmäßig an.
- **Windows-Taste auf diesem Computer behalten**: Die Windows-Taste (oder Super-Taste) wirkt auf diesem Computer, statt an den Remotedesktop gesendet zu werden. Standardmäßig aus. Unter macOS wird ⌘ als Windows-Taste gesendet und Control als Strg.
- **RDP-Farben**: **32 Bit** (der Standard), **24 Bit** oder **16 Bit**. Weniger Farben beanspruchen das Netzwerk weniger.
- **RDP-Qualität**: **Beste**, **Ausgewogen** (der Standard) oder **Geringe Bandbreite**, bei der der Server Hintergrundbild, Animationen und Schriftglättung weglässt.
- **VNC-Farben**: **Millionen Farben** (der Standard), **Tausende Farben** oder **256 Farben**.
- **VNC-Kodierung**: die Bildkodierung, die zuerst angefragt wird. **Automatisch** (der Standard) bevorzugt die beste Komprimierung; **Raw** macht in einem schnellen lokalen Netzwerk am wenigsten Arbeit.

@index: Remotedesktops; RDP; VNC; NLA; Zertifikat; Zwischenablage; Größe des entfernten Bildschirms; Skalierung; Windows-Taste

## Dateiübertragung {#settings-file-transfer}

Wie sich der Dateibrowser und Übertragungen verhalten. Siehe auch [Dateien](#files).

- **Parallele Übertragungen**: wie viele Dateien gleichzeitig gesendet werden, von 1 bis 32. Der Standard ist 4.
- **Dateidaten beibehalten**: behält die Änderungsdaten übertragener Dateien bei. Standardmäßig an.
- **Vor dem Überschreiben bestätigen**: fragt nach, bevor eine bereits vorhandene Datei ersetzt wird. Standardmäßig an.
- **Versteckte Dateien anzeigen**: zeigt versteckte Dateien im Dateibrowser. Standardmäßig aus.
- **Dem Terminalordner folgen**: bewegt den Dateibrowser in den Ordner, in dem sich das Terminal befindet. Standardmäßig an.
- **Übertragungen über Neustarts hinweg behalten**: behält unfertige Übertragungen, damit sie beim nächsten Start von Shellglow fortgesetzt werden können. Standardmäßig an. Passwörter werden nie gespeichert.
- **Tage, die der Übertragungsverlauf aufbewahrt wird**: wie lange abgeschlossene Übertragungen im [Übertragungsverlauf](#files-transfers) bleiben, von 0 bis 3650. Der Standard ist 30; 0 behält keine.
- **Gleichzeitige Übertragungen pro Server**: wie viele Dateien gleichzeitig mit einem Server gesendet werden. 0, der Standard, bedeutet, dass nur **Parallele Übertragungen** sie begrenzt.
- **Geschwindigkeitsgrenze für alle Übertragungen**, **für Uploads**, **für Downloads** und **pro Server**, in KiB pro Sekunde: das Höchste, das diese Übertragungen zusammen nutzen dürfen. 0, der Standard, bedeutet keine Grenze.
- **Kopierte Dateien prüfen**: wie jede kopierte Datei geprüft wird. **Nur auf Anfrage** prüft von sich aus nichts. **Wenn der Server es erlaubt** liest jede Kopie zurück und vergleicht sie, wo der Ort das kann. **Immer** tut das bei jeder Datei, und eine Datei, die nicht geprüft werden kann, gilt als fehlgeschlagen.
- **Automatische Wiederholungen**: wie oft eine wegen der Verbindung fehlgeschlagene Übertragung von selbst erneut versucht wird, mit jeweils längerer Wartezeit, von 0 bis 20. Der Standard ist 3.

Änderungen gelten sofort für Wartendes und Laufendes: Grenzen ab dem nächsten Stück, die Prüfung ab der nächsten Datei und Wiederholungen ab dem nächsten Fehler. Eine Übertragung, die gerade eine Datei kopiert, beendet diese Datei so, wie sie sie begonnen hat. Ein Wert, den Ihre Organisation festlegt, wird gesperrt angezeigt.

@index: Dateiübertragung; parallele Übertragungen; überschreiben; versteckte Dateien; SFTP; Übertragungen behalten; Übertragungsverlauf; Geschwindigkeitsgrenze; Bandbreite; Prüfung; Wiederholungen

## Portweiterleitung {#settings-port-forwarding}

Siehe auch [Portweiterleitung](#forwards).

- **Aus dem Netzwerk erreichbare Weiterleitungen erlauben**: lässt einen weitergeleiteten Port an einer Adresse lauschen, die andere Computer erreichen können. Standardmäßig aus, sodass Weiterleitungen nur an der eigenen Adresse dieses Computers lauschen.
- **Gespeicherte Weiterleitungen automatisch starten**: startet die gespeicherten Weiterleitungen, die zum Start mit Shellglow markiert sind. Standardmäßig an.

@index: Portweiterleitung; Tunnel; Lauschadresse; Weiterleitungen automatisch starten

## Netzwerkwerkzeuge {#settings-network-tools}

Welche Netzwerkwerkzeuge verwendet werden dürfen. Siehe auch [Netzwerkwerkzeuge](#tools).

- **Portscanner erlauben**: erlaubt es, einen Host nach offenen Ports abzusuchen. Standardmäßig an.
- **Netzwerkscanner erlauben**: erlaubt es, ein Netzwerk nach Hosts abzusuchen. Standardmäßig an.
- **Wake-on-LAN erlauben**: erlaubt das Senden von Wake-on-LAN-Paketen. Standardmäßig an.

@index: Netzwerkwerkzeuge; Portscanner; Portscan; Netzwerkscanner; Netzwerkscan; Wake-on-LAN

## Lokale Server {#settings-local-servers}

Kleine Server, die diesen Computer zu einem Server machen. Nichts läuft, bis Sie es auf der Seite **Lokale Server** starten. Siehe auch [Lokale Server](#servers).

- **Lokale Server aktivieren**: erlaubt lokale Server überhaupt. Standardmäßig aus.
- **Andere Computer verbinden lassen**: Ist dies aus (der Standard), können nur Programme auf diesem Computer Ihre Server erreichen. Beim Ausschalten werden Server gestoppt, die für andere Computer gelauscht haben.

Dann folgt ein Schalter pro Server, alle standardmäßig aus. Ein Server lässt sich nur starten, solange sowohl **Lokale Server aktivieren** als auch sein eigener Schalter an sind; wenn Sie einen auf der Seite **Lokale Server** einschalten, werden beide eingeschaltet.

- **HTTP-Server aktivieren**: gibt einen Ordner als Webseite frei.
- **TFTP-Server aktivieren**: sendet Dateien an Netzwerkgeräte.
- **FTP-Server aktivieren**: gibt einen Ordner über FTP frei.
- **SSH-Server aktivieren**: gibt einen Ordner über SFTP frei.
- **Telnet-Server aktivieren**: öffnet ein Terminal auf diesem Computer, unverschlüsselt.
- **Zeitplaner aktivieren**: führt Befehle zu festgelegten Zeiten aus.
- **DHCP-Server aktivieren**: vergibt Adressen an Geräte in Ihrem Netzwerk.
- **DNS-Server aktivieren**: beantwortet Namen aus einer Liste.
- **Server für Geschwindigkeitstest aktivieren**: Ein anderes Shellglow kann damit das Netzwerk messen.
- **NTP-Server aktivieren**: teilt Geräten die Uhrzeit dieses Computers mit.
- **Syslog-Server aktivieren**: Geräte senden ihm ihre Protokollzeilen, die in einer Datei aufbewahrt werden.

@index: lokale Server; HTTP-Server; FTP-Server; TFTP; DHCP; DNS; NTP; Syslog; Zeitplaner

## Skripte {#settings-scripting}

Wie Lua-Skripte laufen und was von ihren Ausführungen aufbewahrt wird. Die vier Grenzen beginnen beim Höchsten, das Shellglow zulässt: Sie können sie senken, nicht erhöhen. Siehe auch [Skripte](#scripts).

- **Dauerhafte Genehmigungen erlauben**: lässt Sie genau eine Version eines Skripts dauerhaft genehmigen, mit **Diese Version immer erlauben**. Ist dies aus, fragt jede Ausführung nach, die eine Berechtigung braucht. Standardmäßig an.
- **Skripte in einem eigenen Prozess ausführen**: Wo Shellglow seinen Skriptprozess hat (neben Shellglow installiert), läuft schon jedes Skript in einem eigenen, vom System abgeschirmten Prozess, den Shellglow jederzeit beenden kann; wo das System ihn nicht abschirmen kann, laufen Skripte nicht. Eingeschaltet laufen Skripte nicht, wo es keinen solchen Prozess gibt; ausgeschaltet laufen Ihre eigenen Skripte und die mit Shellglow gelieferten dann in Shellglow selbst. Importierte Skripte laufen nur in diesem Prozess. Standardmäßig aus.
- **Längste Laufzeit eines Skripts**: wie lange ein Skript laufen darf, in Sekunden, bevor es gestoppt wird. Der Standard ist 600, das sind zehn Minuten.
- **Speichergrenze für ein Skript**: wie viel Speicher ein Skript belegen darf, in Megabyte. Der Standard ist 64.
- **Höchstzahl der Hosts für ein Skript**: wie viele Hosts eine Ausführung erreichen darf. Der Standard ist 100.
- **Ausgabegrenze für ein Skript**: wie viel ein Skript in seine Ausgabe schreiben darf, in Kilobyte, bevor es gestoppt wird. Der Standard ist 1024.
- **Skriptverlauf aufbewahren**: wie viele Tage die Liste der beendeten Ausführungen auf diesem Computer aufbewahrt wird. Sie enthält, wann jedes Skript lief und wie es endete, nie seine Ausgabe. Der Standard ist 30; 0 behält keine.

@index: Einstellungen für Skripte; dauerhafte Genehmigungen; eigener Prozess; Grenzen für Skripte; längste Laufzeit eines Skripts; Speicher für Skripte; Skriptverlauf

## Verlauf {#settings-history}

- **Verbindungs- und Befehlsverlauf speichern**: führt einen lokalen Verlauf Ihrer Verbindungen und der Befehle, die Sie tippen, den Shellglow verwendet, um sie erneut vorzuschlagen. Standardmäßig an. Der Verlauf verlässt diesen Computer nie.
- **Verlauf löschen**: Wählen Sie **Löschen**, um die geöffneten Sitzungen und die getippten Befehle zu vergessen.

@index: Verlauf; Befehlsverlauf; Verbindungsverlauf

## Sitzungsprotokolle {#settings-logs}

Was Shellglow von Ihren Sitzungen festhält und wie lange es dies aufbewahrt. Siehe auch [Sitzungsprotokolle](#logs).

- **Terminalausgabe protokollieren**: speichert die Ausgabe jedes Terminals in einer Datei. Standardmäßig aus; Sie können trotzdem einzelne Terminals aufzeichnen.
- **Ordner für Terminalprotokolle**: wohin diese Dateien kommen. Leer (der Standard) verwendet den Protokollordner im Datenordner von Shellglow.
- **Zeitstempel in Terminalprotokollen**: fügt jeder protokollierten Zeile die Uhrzeit hinzu. Standardmäßig an.
- **Sitzungsverlauf speichern**: führt eine lokale Liste der Sitzungen, die Sie geöffnet haben. Standardmäßig an.
- **Protokolle löschen nach (Tagen)**: Ältere Protokolle werden entfernt. Der Standard ist 90; 0 behält sie für immer.
- **Protokolle mindestens behalten (Tage)**: Jüngere Protokolle können überhaupt nicht gelöscht werden. Der Standard ist 0, womit jederzeit gelöscht werden kann. Der Wert darf nicht größer sein als **Protokolle löschen nach (Tagen)**.
- **Speicherplatz für alle Protokolle (MB)**: wie viel alle Protokolle zusammen belegen dürfen. Der Standard ist 2048; 0 bedeutet keine Grenze.
- **Wenn der Platz voll ist**: **Älteste Protokolle löschen** (der Standard) oder **Aufzeichnung stoppen**. Protokolle, die jünger als die Aufbewahrungsdauer sind, und markierte Protokolle werden nie gelöscht, um Platz zu schaffen.

@index: Terminalausgabe protokollieren; Protokollordner; Zeitstempel; Protokolle behalten; Protokolle löschen; Speicherplatz für Protokolle

## Tresor {#settings-vault}

Der Tresor bewahrt Ihre Passwörter und Schlüssel verschlüsselt auf diesem Computer auf. Siehe auch [Der Tresor](#vault).

Die Seite beginnt mit den Zeilen des Tresors selbst, die von seinem Zustand abhängen:

- **Master-Passwort**, mit **Ändern**: das Passwort, das den Tresor öffnet.
- **Wiederherstellungscode**, mit **Neuer Code**: erzeugt einen neuen Wiederherstellungscode; der alte funktioniert dann nicht mehr. Nur sichtbar, wenn Ihre Organisation Wiederherstellungscodes erlaubt.
- **PIN**, mit **Einschalten**, oder **Ändern** und **PIN ausschalten**: eine kurze PIN aus mindestens 4 Zeichen, die Shellglow statt des Master-Passworts entsperrt. Die PIN selbst wird nie gespeichert. Siehe [PIN](#vault-pin).
- **Noch kein Tresor**, mit **Einrichten**: wird angezeigt, wenn es keinen Tresor gibt; Sie wählen ein Master-Passwort.
- Kann der Tresor hier nicht verwendet werden (er gehört zu einem anderen Konto, seine Datei lässt sich nicht lesen oder er ist nicht an Ihr Konto gebunden), sagt eine Zeile das, mit **Auswählen**, um einen neuen anzulegen oder ihn mit seinem Wiederherstellungscode zurückzuholen. Siehe [Wiederherstellung](#vault-recovery).

Solange Shellglow gesperrt ist, werden diese Zeilen nicht angezeigt. Dann folgen die Einstellungen:

- **Tresor sperren nach (Minuten)**: sperrt nach so langer Zeit ohne Nutzung. Der Standard ist 15. 0 oder die Eingabe **Nie** bedeutet, dass er sich nie von selbst sperrt.
- **Erneut nach dem Master-Passwort fragen nach (Stunden)**: Ist so viel Zeit vergangen, seit das Master-Passwort eingegeben wurde, entsperrt nur noch das Master-Passwort. Der Standard ist 12. **Nie ablaufen** lässt die PIN weiter gelten und graut die Stunden aus.
- **Beim ersten Öffnen von Shellglow nach dem Master-Passwort fragen**: anfangs an. Ist es aus, öffnet auch die PIN Shellglow beim Start.
- **Passwörter aus Passwort-Managern behalten**: Sekunden, die ein aus einem Passwort-Manager gelesenes Passwort im Speicher bleibt, damit nicht erneut danach gefragt wird. Der Standard ist 0, womit jedes Mal gefragt wird. Es wird gelöscht, wenn sich Shellglow sperrt oder schließt.
- **Passwörter speichern**: ob Passwörter, die Sie beim Verbinden eingeben, im Tresor gespeichert werden. **Jedes Mal fragen** (der Standard), **Immer** oder **Nie**.

@index: Tresor; Master-Passwort; Wiederherstellungscode; PIN; automatisch sperren; Sperre; Passwörter speichern

## Passwort-Manager {#settings-password-managers}

Shellglow kann Sie mit Logins aus Ihren Passwort-Managern bei Ihren Hosts anmelden: Passende Logins werden beim Verbinden angeboten, und ein Host kann mit einem verknüpft werden. Passwörter werden nur bei Bedarf gelesen und nie angezeigt. Siehe [Passwort-Manager](#managers).

Die Seite hat eine Zeile pro Passwort-Manager, jede mit einem Schalter: **1Password**, **Proton Pass**, **Passbolt** und **Bitwarden**. Unter dem Namen zeigt die Zeile, in welchem Zustand er ist, zum Beispiel:

- **Benötigt sein Kommandozeilenprogramm**: 1Password braucht **op**, Proton Pass **pass-cli** und Bitwarden **bw**. Passbolt braucht kein Programm.
- **Nicht installiert**: Das Programm wurde auf diesem Computer nicht gefunden.
- **Installiert, aber nicht angemeldet**: Melden Sie sich an, wie die Zeile es erklärt, und kommen Sie dann zurück.
- **Noch nicht verbunden**: Klicken Sie bei Passbolt und Bitwarden auf **Verbinden** und geben Sie Ihr Konto an.
- **Bereit**: Seine Logins werden angeboten, wenn Sie sich mit einem Host verbinden, für den sie gelten. Proton Pass kann seine Logins nicht auflisten; geben Sie einem Host stattdessen seine Referenz.
- **Wird geprüft…**: erscheint nur beim ersten Mal, wenn ein Manager nach seinem Zustand gefragt wird. Bei jedem Öffnen der Seite fragt Shellglow im Hintergrund erneut, während die Zeile den zuletzt bekannten Zustand weiter anzeigt; das Ein- oder Ausschalten eines Managers fragt nur diesen.

Passbolt und Bitwarden haben eine Schaltfläche **Verbinden** (**Konto wechseln**, sobald sie bereit sind), die erscheint, sobald ihr Zustand bekannt ist. Das Ausschalten eines Managers vergisst auch, was für die Anmeldung bei ihm aufbewahrt wurde. Verwaltet Ihre Organisation, welche eingeschaltet sind, lassen sich die Schalter nicht ändern, aber Sie können trotzdem ein Konto verbinden.

Siehe auch [Passbolt](#managers-passbolt), [Bitwarden](#managers-bitwarden), [1Password](#managers-1password) und [Proton Pass](#managers-protonpass).

@index: Passwort-Manager; Passwortmanager; 1Password; Proton Pass; Passbolt; Bitwarden; Logins

## KI-Zugriff {#settings-ai-access}

Was KI-Programme mit Shellglow tun dürfen. Siehe auch [KI-Zugriff](#ai). Eine Richtlinie kann diese Einstellungen nur strenger machen, daher sind manche Auswahlmöglichkeiten unter Umständen eingeschränkt.

- **KI-Zugriff erlauben**: lässt KI-Werkzeuge Shellglow über MCP verwenden. Standardmäßig aus.
- **Wie viel KI-Programme selbstständig tun**: das Profil, das festlegt, wie oft Sie innerhalb Ihrer Regeln gefragt werden: **Assistiert** (der Standard), **Teilautonom** oder **Vollautonom**. Es erlaubt nie mehr als die Regeln. Siehe [Profile](#ai-profile).
- **Umgang mit KI-Sitzungen** (**Wo sollen KI-Agenten arbeiten?**): was Sie sehen, wenn ein KI-Programm einen Befehl ausführt: **Im Hintergrund** (kein Tab), **Eigenes Terminal** (ein Tab, in dem Sie zusehen können; der Standard) oder **Mich fragen**. Siehe [Wo KI-Programme arbeiten](#ai-where).
- **Zu einem neuen KI-Terminal wechseln, wenn es sich öffnet**: standardmäßig aus, sodass sich ein neuer Tab für ein KI-Programm neben Ihren öffnet und Sie bleiben, wo Sie sind.
- **Dasselbe KI-Terminal wiederverwenden**: Ein KI-Programm behält einen Tab je Host, statt jedes Mal einen neuen zu öffnen. Standardmäßig an.
- **KI-Ansichten danach geöffnet lassen**: standardmäßig an. Ist es aus, schließt sich eine Ansicht der Befehle eines KI-Programms fünf Minuten nach dem Ende des letzten. Ein Terminal schließt Shellglow nie von sich aus.
- **Anzeigen, wenn ein KI-Programm arbeitet**: ein Zeichen auf dem Tab, während ein Programm dort etwas tut. Standardmäßig an. Auf welches Programm ein Terminal hört, wird immer angezeigt.
- **Meine Terminals mit KI-Programmen teilen lassen**: Sie teilen ein Terminal über das Menü seines Tabs und bestätigen es jedes Mal. Standardmäßig an. Ist es aus, tippen KI-Programme nur in Terminals, die sie selbst geöffnet haben. Siehe [Auf wen ein Terminal hört](#ai-share).
- **Zeit, die ein KI-Programm selbstständig arbeiten darf (Minuten)**: gezählt ab seiner ersten Änderung, zu der Sie nicht gefragt wurden; danach ist es pausiert, bis Sie es fortsetzen. Der Standard ist 15. Siehe [Grenzen und Pausieren](#ai-limits).
- **Änderungen, die ein KI-Programm in dieser Zeit vornehmen darf**: Es zählen nur Änderungen, zu denen Sie nicht gefragt wurden. An der Grenze wird das Programm pausiert. Der Standard ist 50.
- **Änderungen, die ein KI-Programm in einer Minute vornehmen darf**: Weitere werden abgelehnt, bis in der Minute wieder Platz ist. Der Standard ist 20.
- **Fehlgeschlagene Änderungen in Folge, bevor ein KI-Programm pausiert wird**: Eine Änderung, die sich nicht ausführen ließ, zählt; ein Befehl, der lief und einen Fehler meldete, zählt nicht. Der Standard ist 3.
- **Hosts, die ein KI-Programm gleichzeitig ändern darf**: Solange es auf so vielen Hosts etwas ändert, werden Änderungen auf einem weiteren abgelehnt. Der Standard ist 1.
- **Profil höchstens anheben für (Minuten)**: die längste Zeit, für die ein KI-Programm auf einem Host ein höheres Profil erhalten kann, von 5 bis 60. Der Standard ist 15.
- **Höchste KI-Berechtigung**: das Höchste, was einem KI-Werkzeug je gewährt werden darf: **Aus**, **Nur ansehen**, **Jedes Mal fragen** (der Standard), **Einmal pro Sitzung fragen** oder **Erlauben**. Siehe [Freigaben](#ai-approvals).
- **Erlaubte KI-Werkzeuge**: welche Werkzeuge die KI verwenden darf. Ein Sternchen (der Standard) bedeutet alle; leer bedeutet keine.
- **Erlaubte KI-Programme**: welche KI-Programme Shellglow verwenden dürfen. **Andere Programme** sind solche, die von Hand mit dem Befehl eingerichtet wurden. Standardmäßig alle; Assistenten im Web haben unten eine eigene Einstellung.
- **Erlaubte Arten von KI-Werkzeugen**: Wählen Sie die Liste und kreuzen Sie beliebige an von **Lesen** (Werkzeuge, die nur ansehen), **Handeln** (Befehle ausführen, in Sitzungen tippen, Sitzungen öffnen und schließen, Weiterleitungen starten und stoppen) und **Übertragen** (Dateien schreiben, senden, holen oder löschen). Die Schaltfläche zeigt, was angekreuzt ist. Standardmäßig alle drei.
- **Ordner auf diesem Computer, aus denen die KI senden und in die sie holen darf**: Uploads müssen aus einem dieser Ordner kommen, und Downloads gehen in einen davon. Leer (der Standard) bedeutet keiner.
- **Hosts, die die KI erreichen darf**: Ein Sternchen (der Standard) bedeutet jeden Host; leer bedeutet keinen.
- **Befehle, die die KI nie ausführen darf**: Ein Sternchen passt auf beliebigen Text. Standardmäßig leer.
- **KI-Zugriff ausschalten nach (Minuten)**: Der KI-Zugriff bleibt an, bis Sie ihn ausschalten; eine kleinere Zahl schaltet ihn nach dieser Zeit von selbst aus. Der Standard, 525600, ist ein Jahr.
- **Benachrichtigen, wenn ein KI-Programm wartet**: eine Systembenachrichtigung, wenn ein KI-Programm um etwas bittet und Shellglow nicht im Vordergrund ist. Standardmäßig an.
- **Assistenten im Web erlauben**: lässt Assistenten im Web über einen Tunnel, den Sie öffnen, eine Verbindung herstellen. Standardmäßig aus.
- **Port für Assistenten im Web**: wo Shellglow auf diesem Computer auf Ihren Tunnel lauscht. Der Standard ist 47821.

@index: KI-Zugriff; KI; MCP; KI-Berechtigung; KI-Werkzeuge; erlaubte Hosts; verbotene Befehle; Assistenten im Web; KI-Profil; KI-Grenzen; KI-Terminals; Terminals mit KI teilen

## KI-Assistent {#settings-assist}

Der KI-Assistent schlägt vor, wie Sie zu Ende führen können, was Sie in einem Terminal tippen, in hellerem Text hinter dem Cursor, und fügt unter der Zeile einen kurzen Hinweis hinzu, wenn ein Befehl falsch aussieht oder fehlgeschlagen ist. Er fragt eine KI-App, die Sie bereits auf diesem Computer haben, angemeldet mit Ihrem eigenen Konto. Er macht nur Vorschläge: Nichts wird ausgeführt, solange Sie nicht die Eingabetaste drücken. Er ist aus, bis Sie ihn einschalten, mit der Roboter-Schaltfläche in der Symbolleiste des Terminals (zwischen **Arbeitsbereich speichern** und **Dateien auf diesem Host**) oder mit ihrem Tastenkürzel, standardmäßig **Strg+Umschalt+I**.

Die Roboter-Schaltfläche wirkt auf den Host des Terminals, in dem Sie sich befinden. Eingeschaltet kreuzt sie diesen Host unter **Hosts mit KI-Assistent** an (und schaltet den KI-Assistenten ein, falls er aus war); ausgeschaltet entfernt sie das Kreuz, und der KI-Assistent bleibt für die anderen angekreuzten Hosts an. Mit dieser Schaltfläche wählen Sie den Host, Sie müssen ihn hier also nicht zuerst ankreuzen. Vor dem Einschalten wird die gewählte KI-App geprüft. Ist keine gewählt, oder ist die gewählte nicht vorhanden, nicht angemeldet oder ohne gewähltes Modell, sagt eine Meldung, was fehlt, mit einer Schaltfläche zu dieser Seite; der KI-Assistent bleibt aus. Programme auf der Seite **KI-Zugriff**, etwa Claude Desktop, zählen nicht: Sie verwenden Shellglow, und der KI-Assistent kann sie nicht fragen. Hat Ihre Organisation den KI-Assistenten ausgeschaltet oder erlaubt sie die gewählte App nicht, ändert ein Klick nichts, und ihr Tooltip sagt, warum.

- **KI-App**: **Keine** (der Standard), **Claude Code**, **Codex**, **Gemini CLI**, **Ollama auf diesem Computer** oder **Ollama-Cloud-Modelle**. Der Hinweis darunter sagt, ob die App gefunden wurde und angemeldet ist, und was andernfalls zu tun ist. Apps werden so gefunden, wie **KI-Zugriff** sie findet: im PATH, dort, wo npm und Ihre eigenen Installationen Programme ablegen, oder (Codex) in der Codex-App aus dem Microsoft Store. Eine App, die vorhanden, aber nicht angemeldet ist, zeigt **Gefunden, aber nicht angemeldet**, mit dem Befehl, den Sie in einem Terminal ausführen (**codex login** für Codex, **claude auth login** für Claude Code). Shellglow installiert nie eine App und meldet Sie nie für Sie an. **Erneut prüfen** fragt noch einmal.
- **Modell**: aus der eigenen Liste der App gewählt, wo sie die Modelle auflisten kann (Ollama); andernfalls eingegeben oder leer gelassen für die eigene Wahl der App. **Testen** sendet eine kurze, erfundene Zeile, nie den Text Ihres Terminals, um zu sehen, ob das Modell antwortet.
- **Denkaufwand**: nur sichtbar, wenn App und Modell eine Wahl zulassen. Niedriger antwortet schneller.
- **Das Modell zu schnellen Antworten zwingen**: sagt dem Modell, dass es ohne vorheriges Nachdenken antworten soll. Standardmäßig aus und nicht empfohlen: Es kann den KI-Assistenten viel schlechter machen, sodass er Fehler und riskante Befehle übersieht oder falsche vorschlägt. Eine Meldung sagt das, bevor es eingeschaltet wird. Versuchen Sie zuerst einen niedrigeren **Denkaufwand**.
- **KI-Assistent im Terminal**: an oder aus für jeden Host. Standardmäßig aus.
- **Vorschläge beim Tippen** und **Hinweise unter der Zeile**: Beides lässt sich einzeln ausschalten. Standardmäßig an.
- **Mit einer Anfrage gesendete Ausgabezeilen**: wie viel von dem, was über der Eingabeaufforderung steht, mit einer Anfrage mitgeht. Standardmäßig 10; 0 sendet nur die Zeile, die Sie tippen.
- **Nur auf Hosts, die ich wähle** und **Hosts mit KI-Assistent**: Der KI-Assistent arbeitet nur auf den Hosts, die Sie hier oder mit der Roboter-Schaltfläche ankreuzen, das lokale Terminal eingeschlossen. Standardmäßig an, ohne angekreuzten Host.
- **Gesendetes im KI-Protokoll behalten**: standardmäßig aus; dann behält das Protokoll nur Größen.
- Die Tasten des KI-Assistenten stehen unter [Tastenkürzel](#settings-keyboard-shortcuts), unter **KI-Assistent**: **Vorschlag übernehmen** (standardmäßig **Pfeil rechts**), **Ein Wort übernehmen** (**Strg+Pfeil rechts**), **Hinweis schließen** (**Esc**) und **KI-Assistent ein- oder ausschalten** (**Strg+Umschalt+I**, wie die Roboter-Schaltfläche). Die ersten drei wirken nur, solange ein Vorschlag oder Hinweis angezeigt wird; sonst gehen die Tasten wie gewohnt an das Terminal.

Ein Vorschlag wird über das Terminal gezeichnet und ist nie Teil seines Texts: Er wird nicht kopiert, markiert, durchsucht oder in ein Sitzungsprotokoll geschrieben. Wenn Sie ihn übernehmen, wird nur der Text getippt, nie die Eingabetaste. Ein Hinweis steht in einer eigenen Zeile unter der, die Sie tippen, schließt sich mit **Esc** oder einem Klick und verschwindet, wenn sich die Zeile ändert oder ein Befehl ausgeführt wird; Bildschirmleser lesen beides als Beschreibung des Terminals vor. Solange Hinweise eingeschaltet sind, bleibt die letzte Zeile des Terminals dafür frei, damit sich nichts verschiebt, wenn einer erscheint. **Esc** erreicht nach dem Schließen eines Hinweises weiterhin das Terminal, sodass eine Shell oder ein Editor, die es verwenden, nichts verlieren. Solange Tastatureingaben an mehrere Bereiche gleichzeitig gehen, schweigt der KI-Assistent und meldet sich zurück, wenn das endet.

Hat die KI-App nichts vorzuschlagen, wird nichts angezeigt. Eine Antwort, die erklärt, statt den Befehl zu vervollständigen, oder die länger als 80 Zeichen ist, wird ebenfalls weggelassen. Ein Vorschlag erscheint nur, wenn er auf den Rest der Zeile passt, bis zum rechten Rand des Terminals; er wird nie abgeschnitten, sodass beim Übernehmen immer genau das getippt wird, was Sie sehen. Sagt ein Hinweis, dass die Zeile einen Fehler hat (**//ERROR:**), erhält diese Zeile keinen Vorschlag.

Der KI-Assistent startet die KI-App mit ausgeschalteten Werkzeugen: Codex ohne Ihre eigenen Codex-Einstellungen und ohne MCP-Server; Gemini CLI ohne Erweiterungen, ohne MCP-Server und ohne Werkzeuge, festgelegt in einer Einstellungsdatei im eigenen Ordner von Shellglow, die Gemini über Ihre eigenen Einstellungen stellt (Ihre eigenen Einstellungsdateien werden nie geändert). Dieser Ordner enthält nur diese Datei: Erscheint darin etwas anderes, fragt der KI-Assistent nichts, und Einstellungen › KI-Assistent sagt das. Kann das Protokoll der KI-Nutzung nicht geschrieben werden, fragt der KI-Assistent nichts. Kann Windows eine KI-App nicht mit den Programmen zusammenhalten, die sie startet, wird die App nicht ausgeführt.

Bevor etwas gesendet wird, werden Geheimnisse entfernt, ebenso Ihre entsperrten Passwörter sowie die Namen Ihrer Hosts, Adressen und Ihres Benutzers. Nichts wird gesendet, solange das Terminal nicht zeigt, was Sie tippen (eine Passwortabfrage), solange ein Vollbildprogramm läuft oder auf einem Host, den Sie nicht angekreuzt haben. Jede Anfrage ist eine Zeile im KI-Protokoll. Der rote Stopp in der Titelleiste beendet auch den KI-Assistenten: Jede laufende oder wartende Anfrage stoppt sofort, mit der KI-App und dem, was sie gestartet hat. Eine Richtlinie kann ihn ausschalten, die Apps und Modelle begrenzen oder verlangen, dass Hosts gewählt werden; verlangt sie das, wählen Sie einen Host weiterhin mit der Roboter-Schaltfläche. Ist die Roboter-Schaltfläche ausgegraut, sagt ihr Tooltip, warum.

@index: KI-Assistent; Assistent; Vorschläge; Autovervollständigung; Hinweise; Roboter-Schaltfläche; Claude Code; Codex; Gemini CLI; Ollama; Geistertext

## Updates {#settings-updates}

- **Nach Updates suchen**: sucht einmal am Tag auf der GitHub-Seite des Projekts nach einer neuen Version und bietet sie in der Titelleiste an. Standardmäßig an.

Aktualisiert Ihre Organisation Ihre Kopie für Sie, zeigt die Zeile **Updates werden von Ihrer Organisation verwaltet** und lässt sich nicht ändern. Sie können auch von Hand über [Über](#settings-about) prüfen. Siehe [Updates](#updates).

@index: Updates; Aktualisierung; Nach Updates suchen; neue Version

## Über {#settings-about}

Die letzte Seite informiert Sie über diese Kopie von Shellglow:

- das Logo (oder das Ihrer Organisation), der Name und die Version, mit der Lizenz: freie Software unter der GNU General Public License, Version 3. **Basiert auf Shellglow** wird immer angezeigt.
- **GitHub**, das die Seite des Projekts öffnet.
- **Richtlinien**, wenn Ihre Organisation welche festgelegt hat: jeder Wert, den eine Richtlinie festgelegt hat, woher er kommt (**Für diesen Computer verwaltet**, **Für Sie verwaltet**, **Für diesen Computer empfohlen** oder **Für Sie empfohlen**) und ob er **Wirksam** ist, **Nicht wirksam**, weil eine stärkere Richtlinie entscheidet, oder **Ignoriert** mit dem Grund. **Zurück** kehrt zu Über zurück.
- **Nach Updates suchen**, oder **Auf … aktualisieren**, wenn eine neue Version gefunden wurde, es sei denn, Updates werden von Ihrer Organisation verwaltet.
- Was Ihre Organisation hinzufügt, wenn sie es festlegt: eine Willkommensnachricht, einen Abschnitt **Hilfe** mit Name, Telefonnummer, E-Mail-Adresse und **Helpdesk-Website** des Helpdesks sowie Links zu ihrer eigenen Dokumentation.

@index: Über; Info; Version; Lizenz; wirksame Richtlinien; Helpdesk; Support
