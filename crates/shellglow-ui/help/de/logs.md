# Sitzungsprotokolle {#logs}

Ein Sitzungsprotokoll ist eine Datei mit dem, was in einem Terminal auf dem Bildschirm erschien: die Antworten der Befehle, die Eingabeaufforderungen, die Meldungen. Es ist nützlich, wenn Sie nachsehen müssen, was ein Server gesagt hat, oder jemandem zeigen wollen, was passiert ist.

Was Sie tippen, wird als solches nie aufgezeichnet, sodass Passwörter, die Sie an einer Eingabeaufforderung eingeben, nicht im Protokoll landen. Gespeichert wird nur, was der Server an den Bildschirm zurückschickt.

Die Seite **Protokolle**, oben **Sitzungsprotokolle** genannt, listet jedes Protokoll mit dem Namen seiner Sitzung und dem Datum, an dem sie begann, das neueste zuerst. Klicken Sie auf ein Protokoll, um es im Bereich rechts zu lesen.

Von hier aus können Sie:

- eine Sitzung aufzeichnen: siehe [Eine Sitzung aufzeichnen](#logs-record);
- alle Protokolle auf einmal durchsuchen: siehe [Lesen und finden](#logs-find);
- ein Protokoll vor dem Löschen bewahren: siehe [Ein Protokoll dauerhaft behalten](#logs-keep);
- Protokolle löschen und festlegen, wie lange sie aufbewahrt werden: siehe [Protokolle entfernen](#logs-remove) und [Wie lange Protokolle aufbewahrt werden](#logs-retention).

@index: Sitzungsprotokolle; Protokolle; Logs; Terminalausgabe; Aufzeichnung; Seite Protokolle

## Eine Sitzung aufzeichnen {#logs-record}

Es gibt drei Wege, die Ausgabe eines Terminals aufzuzeichnen.

- **Jetzt, für einen Tab.** Klicken Sie in der Leiste über dem Terminal auf **Ausgabe aufzeichnen**. Eine Meldung sagt **Diese Sitzung wird aufgezeichnet**, und oben rechts im Terminal erscheint eine kleine rote Markierung. Klicken Sie erneut auf die Schaltfläche, um aufzuhören: **Aufzeichnung gestoppt**.
- **Immer, für einen Host.** Schalten Sie in den Einstellungen des Hosts **Ausgabe aufzeichnen** ein. Jede Sitzung mit diesem Host wird von Anfang an aufgezeichnet. Siehe [Einen Host hinzufügen](#hosts-add).
- **Immer, für jedes Terminal.** Schalten Sie in den [Einstellungen](#settings) **Terminalausgabe protokollieren** ein.

Jede Aufzeichnung ist eine neue Datei, benannt nach Datum, Uhrzeit und Sitzung. Protokolle kommen in den Datenordner von Shellglow, es sei denn, Sie wählen unter **Ordner für Terminalprotokolle** einen anderen. Ist **Zeitstempel in Terminalprotokollen** eingeschaltet (anfangs ist es das), beginnt jede Zeile mit der Uhrzeit, zu der sie erschien.

Ist der Platz für Protokolle voll und lässt sich nichts mehr löschen, stoppt die Aufzeichnung von selbst. Siehe [Wie lange Protokolle aufbewahrt werden](#logs-retention).

@index: Ausgabe aufzeichnen; Aufzeichnung starten; mitschneiden; Terminalausgabe protokollieren; Protokollordner; Zeitstempel; rote Markierung

## Lesen und finden {#logs-find}

Klicken Sie in der Liste auf ein Protokoll, um es rechts zu lesen. Farben und andere Bildschirmcodes werden entfernt, sodass Sie reinen Text sehen. Bei einem sehr langen Protokoll wird der letzte Teil gezeigt, da Sie meist diesen suchen.

Um zu suchen, tippen Sie oben auf der Seite in **In allen Protokollen suchen**. Ab zwei Buchstaben durchsucht Shellglow jedes Protokoll und zeigt rechts jede passende Zeile so:

Sitzungsname, Zeilennummer: die Zeile selbst

Die Liste links beschränkt sich auf die Protokolle, die Ihren Text enthalten. Groß- und Kleinschreibung spielen keine Rolle. Bis zu 200 passende Zeilen werden gezeigt; tippen Sie weitere Wörter, um weiter einzugrenzen. Leeren Sie das Suchfeld, um wieder alle Protokolle zu sehen.

Sie können die Protokolldateien auch in jedem Texteditor lesen: Es sind gewöhnliche Textdateien im Protokollordner.

@index: Protokolle durchsuchen; in Protokollen suchen; In allen Protokollen suchen; Protokoll lesen; Protokolltext

## Ein Protokoll dauerhaft behalten {#logs-keep}

Protokolle werden nach einer Weile aufgeräumt (siehe [Wie lange Protokolle aufbewahrt werden](#logs-retention)). Um ein wichtiges zu behalten, klicken Sie auf **Dauerhaft behalten**, den Stern daneben. Der Stern leuchtet auf, und auch das Symbol des Protokolls in der Liste wird zu einem Stern.

Ein so markiertes Protokoll wird nie wegen seines Alters gelöscht und nie, um Platz zu schaffen, wenn der Platz für Protokolle voll ist. Sie können es trotzdem selbst löschen.

Klicken Sie erneut auf den Stern, um die Markierung aufzuheben. Dann gelten wieder die üblichen Regeln.

@index: Dauerhaft behalten; Protokoll markieren; Lesezeichen; Stern; Protokoll schützen

## Protokolle entfernen {#logs-remove}

Um ein Protokoll zu löschen, klicken Sie daneben auf **Entfernen**. Shellglow fragt **… endgültig löschen?** mit dem Namen des Protokolls und erinnert Sie daran, dass dies nicht rückgängig gemacht werden kann. Klicken Sie zur Bestätigung auf **Löschen**: Die Datei wird von der Festplatte gelöscht, und das Protokoll verschwindet aus der Liste.

Ihre Organisation kann verlangen, dass Protokolle eine Mindestzahl von Tagen aufbewahrt werden. Ein jüngeres Protokoll kann nicht gelöscht werden, weder von Ihnen noch von jemand anderem, und Shellglow sagt es Ihnen, wenn Sie es versuchen. Siehe [Regeln Ihrer Organisation](#policies).

@index: Protokoll entfernen; Protokoll löschen; Protokoll kann nicht gelöscht werden; Mindestanzahl Tage

## Wie lange Protokolle aufbewahrt werden {#logs-retention}

Shellglow räumt die Protokolle bei jedem Start auf, nach diesen Einstellungen in den [Einstellungen](#settings):

- **Protokolle löschen nach (Tagen)**: Ältere Protokolle werden entfernt. Anfangs sind es 90 Tage; 0 behält sie für immer.
- **Protokolle mindestens behalten (Tage)**: Jüngere Protokolle werden nie gelöscht, weder von Hand noch wegen ihres Alters noch um Platz zu schaffen. Anfangs ist es 0, das heißt, sie können jederzeit gelöscht werden.
- **Speicherplatz für alle Protokolle (MB)**: wie viel alle Protokolle zusammen belegen dürfen. Anfangs sind es 2048 MB; 0 bedeutet keine Grenze.
- **Wenn der Platz voll ist**: **Älteste Protokolle löschen** (die erste Wahl) schafft Platz, indem die ältesten entfernt werden; **Aufzeichnung stoppen** hört stattdessen auf.

Einige Protokolle werden immer verschont:

- Protokolle mit der Markierung **Dauerhaft behalten**;
- das neueste Protokoll jedes Hosts, das nie wegen seines Alters gelöscht wird.

Lässt sich kein Platz schaffen, stoppt die Aufzeichnung, bis Sie einige Protokolle löschen oder ihnen mehr Platz geben.

@index: Aufbewahrung; Protokolle löschen nach; Protokolle mindestens behalten; Speicherplatz für Protokolle; Protokolle aufräumen; 90 Tage
