# Skripte {#scripts}

Ein Skript ist ein kleines Programm, in Lua geschrieben, das Shellglow für Sie ausführt. Es kann Ihre Hosts ansehen, sich mit den von Ihnen gewählten verbinden, dort Befehle ausführen, Dateien lesen und kopieren und das Gefundene in eine Tabelle schreiben. Lua ist in Shellglow enthalten: Sie müssen nichts installieren. Skripte befinden sich auf der Seite **Skripte**, die Sie in der Leiste links öffnen.

Drei Dinge in Shellglow sehen ähnlich aus, und jedes ist für etwas anderes da:

- Ein [Snippet](#snippets) ist ein Befehl oder einige wenige, gespeichert, damit Shellglow sie für Sie tippt oder ausführt.
- Ein [Makro](#snippets-macros) ist eine Aufzeichnung dessen, was Sie in einem Terminal getippt haben, erneut getippt.
- Ein Skript entscheidet selbst, was es als Nächstes tut. Es kann Antworten vergleichen, viele Hosts durchgehen, Sie nach Werten fragen und einen Bericht erstellen.

Die Liste zeigt zuerst **Ihre Skripte**, dann **Erste Schritte** und **Beispiele**, die mit Shellglow geliefert wurden. Unter jedem Namen steht, was das Skript über sich selbst sagt. Tippen Sie in **Suchen**, um die Liste einzugrenzen. Klicken Sie auf ein Skript, um es in einem Tab zu öffnen. Das Öffnen zeigt ein Skript nur an: Nichts läuft, bevor Sie auf **Ausführen** klicken.

Jedes Skript hat rechts Schaltflächen:

- **Ausführen** öffnet das Skript in seinem Tab und führt es dort aus.
- **Umbenennen** gibt ihm einen anderen Namen. Seine Datei wird ebenfalls umbenannt.
- **Duplizieren** erstellt eine Kopie, die Ihnen gehört. Bei einem Skript, das mit Shellglow geliefert wurde, heißt die Schaltfläche **Als eigenes Skript speichern**.
- **Exportieren** speichert eine Kopie in einer Datei.
- **Entfernen** löscht es, nach einer Rückfrage.

Oben auf der Seite beginnt **Neues Skript** ein Skript, **Importieren** fügt eines aus einer Datei hinzu, **Anleitung** öffnet diese Seite, und **Alle stoppen** erscheint, solange ein Skript läuft.

Die [Befehlspalette](#start-palette) bietet dasselbe an: **Neues Skript**, **Skript importieren**, **Anleitung für Skripte**, **Skriptordner öffnen** und jedes aufgeführte Skript unter seinem Namen.

@index: Skripte; Lua; Seite Skripte; Automatisierung; Skriptbibliothek; Skripte für erste Schritte; Beispielskripte; Unterschied zwischen Snippets, Makros und Skripten

## Ein Skript schreiben {#scripts-write}

Klicken Sie auf **Neues Skript**, geben Sie ihm einen Namen und wählen Sie unter Vorlage, womit Sie beginnen: **Ein leeres Skript** oder **Einen Befehl auf den gewählten Hosts ausführen**. Klicken Sie auf **Erstellen**. Das Skript öffnet sich in einem Tab, im selben Editor wie jede andere Datei: siehe [Dateien bearbeiten](#files-edit). Strg+S speichert es.

Während Sie tippen, liest Shellglow das Skript, ohne es auszuführen. Ein Fehler wird unterstrichen und unter **Probleme** aufgeführt, unterhalb des Textes. Wenn Sie shellglow. tippen, schlägt der Editor vor, was als Nächstes kommt, und sagt, wofür jede Funktion da ist.

Die ersten Zeilen eines Skripts sind Kommentare, die sagen, was es ist. Die am häufigsten verwendeten:

- -- @name: wie das Skript in der Liste heißt.
- -- @description: die Zeile, die unter seinem Namen steht.
- -- @permission: etwas, das dem Skript erlaubt werden muss, etwa sessions.execute, um Befehle auszuführen. Eine Zeile für jede Berechtigung.
- -- @parameter: ein Wert, nach dem Shellglow fragt, bevor das Skript läuft: Text, eine Zahl, Ja oder Nein oder eine Möglichkeit aus einer Liste.

Die Skripte unter **Erste Schritte** zeigen jedes davon in wenigen Zeilen, und keines verbindet sich mit irgendetwas. Sie lassen sich nicht ändern: Klicken Sie auf **Als eigenes Skript speichern**, um eine Kopie zu erhalten, die Sie ändern können. Strg+Umschalt+S tut dasselbe für jedes Skript, mit dem, was im Editor steht.

Jedes Ihrer Skripte ist eine einfache .lua-Datei im Skriptordner von Shellglow. **Skriptordner öffnen** in der Befehlspalette zeigt, wo er liegt. Eine .lua-Datei, die Sie selbst dort ablegen, erscheint in der Liste als **Im Skriptordner gefunden** und wird wie ein importiertes Skript behandelt. Ist eine Lua-Datei von anderswo in einem Tab geöffnet, importiert **Zu meinen Skripten hinzufügen** in der Befehlspalette sie.

Schreiben Sie keine Passwörter in ein Skript. Die Anmeldung eines Hosts bleibt beim Host: Ein Skript verbindet sich damit und bekommt sie nie zu sehen.

@index: neues Skript; Skript schreiben; Lua-Editor; Skriptkopf; Name; Beschreibung; Berechtigung; Parameter; Probleme; Skriptordner; Lua-Datei; Als eigenes Skript speichern; Zu meinen Skripten hinzufügen

## Ein Skript ausführen {#scripts-run}

Wenn der Tab des Skripts vorn ist, klicken Sie in der Leiste über dem Text auf **Skript ausführen** oder drücken Sie F5. Ausgeführt wird, was in diesem Moment im Editor steht, gespeichert oder nicht. Enthält das Skript einen Fehler, wird die Zeile gezeigt, und nichts läuft.

Bevor es startet, fragt Shellglow nach dem, was das Skript braucht:

- **Seine Werte**, wenn das Skript Parameter hat. Ein Wert, der nicht passt, etwa eine Zahl außerhalb des Bereichs, wird dort abgelehnt, mit dem Grund daneben. Die nächste Ausführung beginnt mit dem, was Sie zuletzt angegeben haben.
- **Seine Hosts**, wenn das Skript auf Hosts arbeitet. Haken Sie sie an wie auf der Seite Snippets. Das Skript erreicht nur die Hosts, die für diese Ausführung angehakt sind.

Muss dem Skript dann etwas erlaubt werden, fragt Shellglow. Siehe [Was ein Skript darf](#scripts-allow).

Was das Skript schreibt, erscheint unter **Ausgabe**, unterhalb des Textes, wobei Warnungen und Fehler gekennzeichnet sind. Die Zeile darüber sagt, wie die Ausführung steht: **Läuft**, wie weit sie ist, wenn das Skript es angibt, und am Ende **Fertig**, **Fehlgeschlagen** oder **Gestoppt**, mit der Dauer. Was das Skript zurückgibt, wird als **Ergebnis** gezeigt. Eine Tabelle zeigt ihre ersten 200 Zeilen; **Tabelle als CSV speichern** in der Befehlspalette speichert sie ganz.

Schlägt eine Ausführung fehl, sagt die Ausgabe, welche Art von Fehler es war: ein Fehler im Skript, ein Wert, der nicht stimmt, etwas, das es nicht tun durfte, etwas, das hier ausgeschaltet ist, eine Grenze, die es erreicht hat, oder dass es gestoppt wurde. Wo das Skript selbst falsch lag, ist seine Zeile markiert.

#### Stoppen

Klicken Sie auf **Skript stoppen** oder drücken Sie Umschalt+F5. Das Skript endet dort, wo es gerade ist. Stoppen macht nicht rückgängig, was ein Server bereits getan hat. Das Schließen des Tabs eines laufenden Skripts fragt zuerst und stoppt es dann, ebenso das Schließen von Shellglow. **Alle stoppen** auf der Seite Skripte stoppt jedes Skript.

Ein Skript läuft immer nur einmal gleichzeitig. Mehrere Skripte können zusammen laufen, höchstens acht; die anderen warten, bis sie an der Reihe sind. Ein Skript stoppt von selbst, wenn es länger läuft, mehr Speicher belegt oder mehr schreibt, als die Einstellungen erlauben: siehe [Einstellungen für Skripte](#settings-scripting).

Ist Shellglow gesperrt, wird das, was ein Skript fragt, ohne Antwort geschlossen, und kein Skript startet, bis Sie entsperren.

@index: Skript ausführen; Skript starten; F5; Skript stoppen; Umschalt+F5; Alle stoppen; Skriptausgabe; Ausgabe; Ergebnis; Skript fehlgeschlagen; Parameter; Hosts für ein Skript wählen; Tabelle speichern; CSV

## Was ein Skript darf {#scripts-allow}

Ein Skript, das nur etwas ausrechnet, braucht keine Berechtigung. Eines, das sich mit Hosts verbindet, Befehle ausführt oder Dateien liest und schreibt, sagt das in seinen ersten Zeilen, und Shellglow fragt Sie, bevor irgendetwas davon läuft. Die Frage heißt **… ausführen lassen?** und führt alles auf, was das Skript tun möchte, die Hosts und die Ordner auf diesem Computer. Was einen zweiten Blick verdient, etwa das Ausführen von Befehlen, ist hervorgehoben.

- **Einmal erlauben** lässt diese Ausführung tun, was aufgeführt ist.
- **Diese Version immer erlauben** tut dasselbe und fragt nicht mehr, solange das Skript genau so bleibt, wie es ist. Ändern Sie einen Buchstaben, und es wird wieder gefragt.
- **Nicht erlauben** führt nichts aus.

Shellglow lässt das Skript nur tun, was Sie erlaubt haben. Greift ein laufendes Skript nach einem Host oder einem Ordner, der nicht dazugehörte, hält Shellglow dort an und fragt: **Für diese Ausführung erlauben**, **Dieses eine Mal erlauben** oder **Nicht erlauben**.

Ein Skript kann Sie auch etwas fragen, während es läuft: einen Wert, eine Auswahl, eine Datei. Diese Frage wird von Shellglow gezeigt, und ihr Titel nennt das Skript. Geben Sie dort keine Passwörter ein: Das Skript liest, was Sie antworten.

Was immer Sie erlauben, ein Skript bekommt nie Passwörter, Schlüssel oder anderes aus dem Tresor zu sehen. Es kann keine Programme auf diesem Computer starten, erreicht die eigenen Ordner von Shellglow nicht und erreicht das Netzwerk nur über Ihre Hosts.

Bei einem importierten oder im Skriptordner gefundenen Skript wird auf dieselbe Weise gefragt, und es läuft nur in einem eigenen Prozess, den das System vom Rest dieses Computers fernhält. Wo Shellglow diesen Prozess hat, laufen auch Ihre eigenen Skripte darin. Auf einem System, auf dem Shellglow keinen solchen Prozess hat, läuft ein importiertes Skript nicht und sagt das.

@index: Berechtigungen für Skripte; Skript erlauben; Einmal erlauben; Diese Version immer erlauben; Nicht erlauben; was Skripte dürfen; Fragen eines Skripts; Sicherheit von Skripten; importiertes Skript; Passwörter und Skripte

## Importieren und Exportieren {#scripts-share}

Klicken Sie auf **Importieren** und wählen Sie eine .lua-Datei. Shellglow kopiert sie zu Ihren Skripten, kennzeichnet sie als **Importiert** und öffnet sie, damit Sie sie lesen können. Nichts davon läuft. Haben Sie schon ein Skript mit diesem Namen, fragt Shellglow; **Beide behalten** gibt dem neuen einen anderen Namen.

**Exportieren** speichert eine Kopie eines Skripts, wo Sie möchten. Die Kopie ist der Text des Skripts und sonst nichts: keine Antworten, keine Genehmigungen, keine Ausgabe.

Ein Skript ist Text, bis zu 1 MiB. Eine Datei, die kein Text ist, wird abgelehnt.

@index: Skript importieren; Skript exportieren; Skript weitergeben; Beide behalten; Importiert

## Einstellungen und Ihre Organisation {#scripts-rules}

Unter **Einstellungen**, **Skripte** legen Sie fest, wie lange ein Skript laufen darf, wie viel es verbrauchen darf und was von beendeten Ausführungen aufbewahrt wird. Siehe [Einstellungen für Skripte](#settings-scripting).

Ihre Organisation kann Skripte ausschalten oder Teile davon: das Schreiben neuer Skripte, das Ändern, Importieren, Exportieren, das Ausführen von Befehlen auf Servern, den Zugriff auf Dateien. Sie kann auch verlangen, dass Skripte signiert sind. Was ausgeschaltet ist, sagt das dort, wo Sie es verwenden würden. Siehe [Richtlinien der Organisation](#policies).

@index: Einstellungen für Skripte; Skripte ausgeschaltet; signierte Skripte; Grenzen für Skripte
