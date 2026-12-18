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

1. Öffnen Sie auf einer Seite den Ordner, in den kopiert werden soll.
2. Wählen Sie auf der anderen Seite die Dateien oder Ordner aus, die kopiert werden sollen.
3. Klicken Sie auf **Kopieren →** (auf der linken Seite) oder **← Kopieren** (auf der rechten Seite). Sie können auch mit der rechten Maustaste klicken und **Kopieren** wählen.

Sie können auch Dateien von Ihrem Computer (zum Beispiel aus dem Windows-Explorer) auf eine Seite ziehen und dort ablegen: Sie werden in den Ordner kopiert, den diese Seite zeigt, ob Server oder dieser Computer. Unter Windows leuchtet die Seite unter dem Zeiger auf, bevor Sie loslassen. Wo das System nicht sagt, wo der Zeiger ist, fragt Shellglow nach dem Ablegen, auf welche Seite kopiert werden soll. Öffnet diese Seite ihren Ordner noch, oder zeigt sie bis zu Ihrer Wahl einen anderen Ordner, wird nichts kopiert, und Shellglow sagt es.

#### Die Übertragungsliste

Übertragungen erscheinen in einer Liste unter den beiden Seiten. Jede sagt, was sie kopiert, von welchem Ort zu welchem, was sie gerade tut (**Wartet, bis sie an der Reihe ist**, **Wird kopiert**, **Kopie wird geprüft**, **Angehalten**, **Unterbrochen**, **Fertig**, **Übersprungen**, **Fehlgeschlagen** oder **Vor dem Ende gestoppt**), wie viel kopiert ist, wie schnell und wie lange es noch dauert. Mehrere Dateien werden gleichzeitig kopiert (vier, sofern Ihre Einstellungen nichts anderes sagen), und Änderungsdaten bleiben erhalten.

- **Pausieren** und **Fortsetzen** halten eine Übertragung an und setzen sie fort.
- **Als Nächste starten** (der Pfeil bei einer wartenden Übertragung) stellt sie vor die anderen wartenden.
- **Erneut versuchen** startet eine fehlgeschlagene oder gestoppte Übertragung neu. Bereits kopierte Dateien bleiben.
- **Stoppen** (das Kreuz bei einer laufenden Übertragung) stoppt sie und entfernt die halb kopierte Datei. Sie bleibt in der Liste.
- **Aus der Liste entfernen** (das Kreuz bei einer beendeten Übertragung) entfernt genau diese eine Übertragung und keine andere. Ist sie fehlgeschlagen, wird die halb kopierte Datei, die sie hinterlassen hat, mit gelöscht.

Über der Liste wirken **Alle anhalten**, **Alle fortsetzen**, **Alle erneut versuchen** und **Alle stoppen** auf alle Übertragungen auf einmal; vor dem Stoppen aller fragt Shellglow nach. **Abgeschlossene entfernen** entfernt jede Übertragung, die gut geendet hat oder übersprungen wurde. Fehlgeschlagene und gestoppte bleiben, damit Sie sie erneut versuchen können.

Das Entfernen einer Übertragung aus der Liste löscht nie die Dateien, die sie kopiert hat.

Eine Übertragung, die mit **Übersprungen** endet, hat nichts kopiert, weil die Datei schon da war und Sie sie übersprungen haben. Werden Kopien geprüft (siehe [Einstellungen für die Dateiübertragung](#settings-file-transfer)), sagt eine beendete Übertragung, dass die Kopie geprüft wurde, oder **Größe geprüft**, und eine Kopie, die nicht übereinstimmt, gilt als fehlgeschlagen. Schlägt eine Übertragung fehl, während Sie auf einer anderen Seite sind, sagt Shellglow es Ihnen, mit **Anzeigen**, um hierher zu kommen.

#### Wenn eine Datei schon da ist

Ist am Ziel schon eine Datei mit demselben Namen, fragt Shellglow, bevor sie ersetzt wird. Die Frage nennt den Ordner und die Datei und gibt Größe und Datum beider an: der kopierten und der bereits vorhandenen.

- **Ersetzen** legt die neue Datei an die Stelle der alten.
- **Beide behalten** behält die alte Datei und gibt der neuen einen freien Namen, etwa `name (1)`.
- **Überspringen** lässt diese Datei aus.
- **Stoppen** stoppt die ganze Übertragung. Nichts Vorhandenes wird geändert.

Wird ein Ordner kopiert, antworten **Alle ersetzen**, **Bei allen beide behalten** und **Alle überspringen** auch für seine übrigen Dateien. Ein vorhandener Ordner wird nie durch eine Datei ersetzt: Wählen Sie **Beide behalten** oder **Überspringen**. Damit jedes Mal gefragt wird, lassen Sie **Vor dem Überschreiben bestätigen** in den [Einstellungen](#settings-file-transfer) an.

#### Nach einem Neustart

Nicht beendete Übertragungen bleiben in der Liste, wenn Sie Shellglow schließen. Beim nächsten Öffnen sagt Shellglow, wie viele zurückgekommen sind, und sie warten in der Liste: Klicken Sie auf **Fortsetzen**, um weiterzumachen. Bevor an eine halb kopierte Datei angefügt wird, öffnet Shellglow beide Orte erneut, prüft, dass es derselbe Server und dasselbe Konto sind und dass die Datei und das bisher Kopierte noch gleich sind. Hat sich die Datei geändert, fragt es: **Von vorn beginnen** kopiert die Datei noch einmal von vorn, **Beide behalten** kopiert sie unter einem freien Namen, **Überspringen** lässt sie aus.

Ist ein Server nicht mehr derselbe Server oder dasselbe Konto, sagt die Übertragung das und setzt sich nicht von selbst fort: **Trotzdem fortsetzen…** fragt zuerst. Wird eine zurückgekommene Übertragung gestoppt, öffnet Shellglow ihre Orte, um die unfertige Datei zu entfernen; geht das nicht, fragt Shellglow, bevor es sie stoppt und die Datei liegen lässt.

Übertragungen mit einem nicht gespeicherten Host (mit Schnellverbindung geöffnet) können nach einem Neustart nicht fortgesetzt werden. Schließen Sie Shellglow, während es solche Übertragungen gibt, sagt es das vorher.

Können Änderungen an der Liste nicht gespeichert werden, etwa weil die Festplatte voll ist, bleibt eine Warnung sichtbar, bis sie gespeichert sind. Übertragungen laufen inzwischen weiter. Schließen Sie Shellglow vorher, kann die Liste beim nächsten Start veraltet sein.

#### Übertragungsverlauf

Klicken Sie über der Liste auf **Verlauf**, oder auf **Übertragungsverlauf**, wenn die Liste leer ist, um die abgeschlossenen Übertragungen zu sehen, die Shellglow aufbewahrt: was kopiert wurde, von wo nach wo, wie es endete, die Größe und wann. Tippen Sie in **Filtern**, um eine zu finden. **Verlauf löschen** vergisst sie alle, nach einer Rückfrage. Es löscht keine kopierte Datei und stoppt nichts, was läuft, wartet oder unterbrochen ist. Wie viele Tage abgeschlossene Übertragungen aufbewahrt werden, legen Sie in den [Einstellungen](#settings-file-transfer) fest.

Dateien aus Shellglow auf den Desktop zu ziehen, ist noch nicht möglich: Verwenden Sie stattdessen **Kopieren** auf diesen Computer.

@index: Dateien kopieren; Übertragung; hochladen; herunterladen; Upload; Download; Drag and Drop; Ersetzen; Überspringen; Beide behalten; Übertragungsliste; alle anhalten; alle stoppen; Übertragungsverlauf; Verlauf löschen; unterbrochene Übertragung; fortsetzen; Prüfung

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

Die Spalte **Berechtigungen** zeigt, wer jede Datei lesen, schreiben und ausführen darf, wie unter Linux (zum Beispiel **rw-r--r--**). Sie erscheint nur an Orten, die Berechtigungen haben: SFTP- und FTP-Server und dieser Computer unter Linux. S3, WebDAV, Azure und Google Cloud Storage haben keine, Windows-Ordner auch nicht, daher fehlen dort die Spalte und die Aktion **Berechtigungen**.

Um sie zu ändern, wählen Sie eine oder mehrere Dateien aus, klicken mit der rechten Maustaste, wählen **Berechtigungen** und geben den neuen Wert als drei oder vier Ziffern von 0 bis 7 ein. Das Feld beginnt mit den jetzigen Berechtigungen der Dateien, wenn alle dieselben haben:

- **644**: Der Besitzer darf lesen und schreiben, alle anderen nur lesen.
- **755**: wie 644, und alle dürfen sie auch ausführen (oder den Ordner öffnen).
- **600**: Nur der Besitzer darf sie lesen und schreiben.

Nur die gewählten Dateien ändern sich, nicht der Inhalt eines Ordners, und sonst ändert sich nichts an ihnen: weder der Besitzer noch die Daten. **Abbrechen** ändert nichts. Ihre Organisation kann das Ändern von Berechtigungen auf Servern verbieten.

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
