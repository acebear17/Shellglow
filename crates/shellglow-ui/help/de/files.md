# Dateien {#files}

Die Seite **Dateien** ist ein Dateibrowser mit zwei Seiten, sodass Sie Dateien zwischen Ihrem Computer und einem Server oder zwischen zwei Servern kopieren können.

Jede Seite kann diesen Computer oder einen Ihrer Hosts zeigen, die Dateien anbieten: SSH-, SFTP-, FTP-, S3-, WebDAV-, Azure-Blob-Storage- und Google-Cloud-Storage-Hosts. Um die Dateien eines Hosts sofort zu öffnen, wählen Sie **Dateien auf diesem Host** im Menü des Hosts auf der Seite **Hosts**; der Host öffnet sich auf der rechten Seite.

Sie können die Dateien eines Servers auch neben seinem Terminal sehen (siehe [Dateien neben einem Terminal](#terminal-files)).

Ihre Organisation kann den Dateibrowser ausschalten.

@index: Dateien; Dateibrowser; SFTP; FTP; S3; WebDAV; Azure; Google Cloud Storage; Dateimanager; Dateiübertragung

## Die beiden Seiten {#files-sides}

Oben auf jeder Seite steht eine Liste von Orten: **Dieser Computer** und Ihre Hosts. Wählen Sie einen, um seine Dateien anzuzeigen. Fragt der Host nach einem Passwort oder einem Serverschlüssel, fragt Shellglow Sie, wie bei einem Terminal.

Unter der Liste:

- **Nach oben** wechselt in den übergeordneten Ordner, und **Aktualisieren** liest den Ordner neu ein.
- **Versteckte Dateien anzeigen** blendet versteckte Dateien ein oder aus (siehe [Versteckte Dateien, Filter und Sortierung](#files-hidden)).
- Das Feld **Ordner** zeigt, wo Sie sich befinden. Geben Sie einen anderen Ordner ein und drücken Sie die **Eingabetaste**, um dorthin zu wechseln.
- Das Feld **Filtern** zeigt nur Namen, die das Eingegebene enthalten.

Doppelklicken Sie auf einen Ordner, um ihn zu öffnen, und auf eine Datei, um sie zu bearbeiten (siehe [Dateien bearbeiten](#files-edit)). Verknüpfungen führen zu ihrem Ziel.

Klicken Sie auf eine Datei, um sie auszuwählen. Halten Sie **Strg** gedrückt und klicken Sie, um mehrere auszuwählen, oder **Umschalt**, um eine zusammenhängende Reihe auszuwählen. Unten auf der Seite steht, wie viele Elemente es gibt oder wie viele ausgewählt sind.

Mit der Tastatur drücken Sie **Tab**, bis eine Liste die Tastatur hat. Die Pfeiltasten, **Pos1**, **Ende**, **Bild auf** und **Bild ab** bewegen sich darin und wählen die Datei aus, auf der Sie stehen. Halten Sie **Umschalt** gedrückt, um eine zusammenhängende Reihe auszuwählen, oder **Strg**, um sich ohne Auswahl zu bewegen, und drücken Sie **Leertaste**, um eine Datei hinzuzufügen. **Eingabe** öffnet, **Entf** löscht (Shellglow fragt vorher) und die **Menü**-Taste oder **Umschalt+F10** öffnet das Menü. Auch die Spaltenüberschriften erreichen Sie mit **Tab**.

Kann ein Ordner nicht gelesen werden, zeigt die Seite **Dieser Ordner konnte nicht geöffnet werden**, mit dem Grund und **Erneut versuchen**.

@index: zwei Seiten; Orte; Dieser Computer; Nach oben; Aktualisieren; Ordner; Dateien auswählen

## Kopieren und Übertragungen {#files-transfers}

So kopieren Sie Dateien von einer Seite auf die andere:

1. Öffnen Sie auf einer Seite den Ordner, in den Sie kopieren möchten.
2. Wählen Sie auf der anderen Seite die zu kopierenden Dateien oder Ordner aus.
3. Klicken Sie auf **Kopieren →** (auf der linken Seite) oder **← Kopieren** (auf der rechten Seite). Sie können auch mit der rechten Maustaste klicken und **Kopieren** wählen.

Sie können auch Dateien von Ihrem Computer (zum Beispiel aus dem Windows-Explorer) ziehen und auf dem Fenster ablegen: Sie werden auf die Seite kopiert, die einen Server zeigt. Zeigt keine Seite einen, weist Shellglow Sie darauf hin, zuerst auf einer Seite einen Server zu öffnen.

#### Die Übertragungsliste

Übertragungen erscheinen in einer Liste unter den beiden Seiten, jede mit einem Fortschrittsbalken. Mehrere Dateien werden gleichzeitig kopiert (vier, sofern Ihre Einstellungen nichts anderes sagen), und die Änderungsdaten bleiben erhalten.

- **Pausieren** und **Fortsetzen** halten eine Übertragung an und setzen sie fort.
- **Erneut versuchen** startet eine fehlgeschlagene neu.
- **Stoppen** (das Kreuz bei einer Übertragung, die noch läuft) hält sie an. Sie bleibt in der Liste.
- **Aus der Liste entfernen** (das Kreuz bei einer abgeschlossenen Übertragung) entfernt genau diese eine Übertragung und keine andere. Ist sie fehlgeschlagen, wird die halb kopierte Datei, die sie hinterlassen hat, mit ihr gelöscht.
- **Abgeschlossene entfernen** oben in der Liste entfernt alle Übertragungen, die erfolgreich beendet wurden. Fehlgeschlagene und gestoppte Übertragungen bleiben, damit Sie sie erneut versuchen können.

Wenn Sie eine Übertragung aus der Liste entfernen, werden die kopierten Dateien nie gelöscht.

Nicht abgeschlossene Übertragungen bleiben in der Liste, wenn Sie Shellglow schließen. Beim nächsten Öffnen sind sie pausiert: Klicken Sie auf **Fortsetzen**, um weiterzumachen. Bevor Shellglow eine halb kopierte Datei ergänzt, prüft es, ob die Datei und der Server noch dieselben sind. Wenn nicht, fragt es: **Von vorn beginnen** kopiert die Datei noch einmal von Anfang an, **Überspringen** lässt sie aus.

Wenn Änderungen an der Liste nicht gespeichert werden können, etwa weil der Datenträger voll ist, bleibt eine Warnung sichtbar, bis sie gespeichert sind. Übertragungen laufen inzwischen weiter. Wenn Sie Shellglow vorher schließen, ist die Liste beim nächsten Start möglicherweise veraltet.

Ist eine Datei mit demselben Namen bereits vorhanden, fragt Shellglow: **Ersetzen**, **Beide behalten** (die neue heißt dann `Name (1)`) oder **Überspringen**. Werden mehrere Dateien kopiert, gelten **Alle ersetzen** und **Alle überspringen** auch für die übrigen.

Shellglow fragt auch, wenn ein Ordner den Namen einer vorhandenen Datei hat oder umgekehrt. Ein vorhandener Ordner wird nie durch eine Datei ersetzt: Wählen Sie **Beide behalten** oder **Überspringen**.

Dateien aus Shellglow auf Ihren Desktop zu ziehen, ist noch nicht möglich: Verwenden Sie stattdessen **Kopieren** auf diesen Computer.

@index: Dateien kopieren; Übertragung; hochladen; herunterladen; Upload; Download; Drag and Drop; Ersetzen; Überspringen; Übertragungsliste

## Dateien bearbeiten {#files-edit}

Um eine Datei auf einem Server zu bearbeiten, doppelklicken Sie darauf, oder wählen Sie sie aus und klicken Sie auf **Bearbeiten** (die Stift-Schaltfläche).

Shellglow holt eine Kopie und öffnet sie in einem Programm auf Ihrem Computer. Jedes Mal, wenn Sie sie dort speichern, sendet Shellglow Ihre Änderungen über die Übertragungsliste zurück an den Server und meldet **Ihre Änderungen wurden an** die Datei **gesendet**.

Aktive Bearbeitungen erscheinen im Bereich **Offene Bearbeitungen** auf der Seite **Dateien** sowie im Dateibereich des Terminals mit Host, Ordner und Status jeder Datei. Dort können Sie die Datei erneut im Editor öffnen, ausstehende oder fehlgeschlagene Änderungen erneut senden, eine Kopie auf diesem Computer speichern oder die Bearbeitung schließen.

Hat jemand die Datei auf dem Server geändert oder entfernt, während Sie sie bearbeitet haben, wird Ihr Speichern nicht gesendet, damit keine der beiden Versionen verloren geht. Wählen Sie **Lösen…**, um zu entscheiden, ob Sie **Serverdatei ersetzen** (oder **Auf Server neu anlegen**), **Serverversion behalten und neu laden**, **Als neue Datei auf dem Server speichern**, **Kopie auf diesem Computer speichern** oder **Später entscheiden** möchten.

Die Kopie wird entfernt, wenn Sie die Bearbeitung schließen. Wird Shellglow geschlossen, während Änderungen den Server noch nicht erreicht haben, fragt es vorher nach; ungesendete Kopien bleiben im Ordner **editing** im [Datenordner von Shellglow](#trouble-data) erhalten und erscheinen beim nächsten Start wieder unter **Offene Bearbeitungen**, sodass Sie sie erneut öffnen, senden, als Kopie speichern oder verwerfen können.

#### Welches Programm sie öffnet

- Gewöhnliche Dateien öffnen sich in dem Programm, das Ihr System für sie verwendet.
- Skripte und andere Dateien, die beim Öffnen ausgeführt würden (etwa .bat, .ps1, .sh oder Webseiten), öffnen sich stattdessen in einem einfachen Texteditor: unter Windows im Editor (Notepad).
- Programme werden nie geöffnet: Shellglow meldet, dass die Datei ein Programm ist und deshalb hier nicht geöffnet wird.

Dateien auf diesem Computer öffnen sich direkt, auf dieselbe Weise.

@index: Datei bearbeiten; entfernt bearbeiten; Notepad; Editor; Texteditor; auf dem Server speichern; Datei öffnen

## Berechtigungen, umbenennen und löschen {#files-permissions}

Ein Rechtsklick auf eine Datei oder einen Ordner öffnet ein Menü: **Öffnen**, **Bearbeiten**, **Kopieren**, **Umbenennen**, **Berechtigungen**, **Neuer Ordner** und **Löschen**.

#### Berechtigungen

Die Spalte **Berechtigungen** zeigt, wer jede Datei lesen, schreiben und ausführen darf, wie unter Linux (zum Beispiel **rw-r--r--**). Um sie zu ändern, wählen Sie die Datei aus, klicken Sie mit der rechten Maustaste, wählen Sie **Berechtigungen** und geben Sie den neuen Wert als drei Ziffern ein:

- **644**: Der Eigentümer darf lesen und schreiben; alle anderen dürfen nur lesen.
- **755**: wie 644, und alle dürfen sie außerdem ausführen (bzw. den Ordner öffnen).
- **600**: Nur der Eigentümer darf sie lesen und schreiben.

#### Umbenennen und neue Ordner

**Umbenennen** fragt nach dem neuen Namen. **Neuer Ordner** (auch eine Schaltfläche unten auf jeder Seite) fragt nach dem Namen des anzulegenden Ordners.

#### Löschen

Wählen Sie die Dateien aus und klicken Sie auf **Löschen** (die Papierkorb-Schaltfläche), oder wählen Sie **Löschen** im Menü. Shellglow fragt, ob sie endgültig gelöscht werden sollen, denn **Das kann nicht rückgängig gemacht werden.**

@index: Berechtigungen; Rechte; chmod; 644; 755; umbenennen; neuer Ordner; Dateien löschen

## Versteckte Dateien, Filter und Sortierung {#files-hidden}

#### Versteckte Dateien

Unter Linux und ähnlichen Systemen sind Dateien versteckt, deren Namen mit einem Punkt beginnen (etwa **.bashrc**). Klicken Sie auf **Versteckte Dateien anzeigen** (die Augen-Schaltfläche), um sie anzuzeigen; sie erscheinen etwas blasser. Klicken Sie erneut, um sie auszublenden. Jede Seite merkt sich ihre eigene Wahl. Ob versteckte Dateien anfangs angezeigt werden, legen Sie in den [Einstellungen](#settings) fest.

#### Filtern

Geben Sie einen Teil eines Namens in das Feld **Filtern** ein, um nur die Dateien anzuzeigen, deren Namen ihn enthalten. Leeren Sie das Feld, um wieder alles zu sehen.

#### Sortieren

Klicken Sie auf eine Spaltenüberschrift, **Name**, **Geändert** oder **Größe**, um danach zu sortieren. Klicken Sie erneut auf dieselbe Überschrift, um die Reihenfolge umzukehren. Ein Pfeil neben der Überschrift zeigt, wie die Liste sortiert ist.

In einem schmalen Fenster werden die Spalten **Geändert** und **Berechtigungen** ausgelassen, um Platz für die Namen zu schaffen.

@index: versteckte Dateien; Punktdateien; Filter; filtern; sortieren; Spalten; Versteckte Dateien anzeigen
