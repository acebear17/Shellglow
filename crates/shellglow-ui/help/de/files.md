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

Um eine Datei zu bearbeiten, doppelklicken Sie darauf, oder wählen Sie sie aus und klicken Sie auf **Bearbeiten** (die Stift-Schaltfläche). Sie öffnet sich in einem Tab neben Ihren Terminals, ob sie auf diesem Computer oder auf einem Server liegt.

Der Tab trägt den Namen der Datei, bei einer Datei auf einem Server zusammen mit ihrem Host, sodass zwei gleichnamige Dateien auf verschiedenen Servern unterscheidbar bleiben. Derselbe Name steht rechts in der Symbolleiste des Dokuments. Eine bereits geöffnete Datei wird dort gezeigt, wo sie ist, und nicht zweimal geöffnet. Ein Punkt vor dem Namen kennzeichnet nicht gespeicherte Änderungen.

Ein Dokument ist reiner Text. Sie können tippen, markieren, kopieren und einfügen, rückgängig machen und wiederholen, suchen (**Strg+F**), ersetzen (**Strg+H**) und zu einer Zeile gehen (**Strg+G**). Seine Symbolleiste enthält dieselben Aktionen, und die Zeile ganz unten zeigt, wo der Cursor steht, die Kodierung der Datei und ihre Zeilenenden. Shellglow behält die Kodierung und die Zeilenenden bei, die die Datei hatte, sodass ein Speichern nur ändert, was Sie geändert haben.

Ein Rechtsklick auf eine Datei zeigt die anderen Möglichkeiten, sie zu öffnen:

- **Bearbeiten**: in einem Tab, um sie zu ändern.
- **Als Text anzeigen**: in einem Tab, nur zum Lesen.
- **Als Bytes anzeigen**: was die Datei enthält, Byte für Byte, für Dateien, die kein Text sind. Dort lässt sich nichts ändern.
- **In anderem Programm öffnen**: in einem Programm auf Ihrem Computer (siehe unten).

Eine Datei, die nicht nach Text aussieht, sagt das und bietet **Bytes anzeigen** an. Das Öffnen einer Datei führt sie nie aus.

Um ein leeres Dokument zu beginnen oder eine Datei dieses Computers ohne die Seite **Dateien** zu öffnen, öffnen Sie die Befehlspalette und wählen Sie **Neues Dokument** oder **Datei zum Bearbeiten öffnen**. Von einer Befehlszeile aus öffnet **shellglow --edit** mit einer Datei sie auf dieselbe Weise.

Soll ein Doppelklick Dateien lieber in Ihren eigenen Programmen öffnen, schalten Sie **Dateien in Shellglow öffnen** unter [Einstellungen › Dokumente](#settings-documents) aus. Auch **shellglow --edit** öffnet die Datei dann in ihrem Programm.

#### Speichern

**Strg+S** speichert das Dokument dort, wo seine Datei liegt: Die Datei eines Servers geht zurück an ihren Server. **Strg+Umschalt+S** speichert es unter einem anderen Namen auf diesem Computer, und der Tab gehört dann zu dieser Datei. Ein neues Dokument fragt beim ersten Mal, wo gespeichert werden soll. Eine Datei, die in einem anderen Tab zum Bearbeiten geöffnet ist, kann von diesem aus nicht überschrieben werden.

Gelingt ein Speichern nicht, sagt eine Zeile über dem Text, warum, und Ihre Änderungen bleiben im Tab. Wählen Sie **Erneut versuchen**, oder **Speichern unter**, um sie auf diesem Computer zu behalten.

#### Wenn die Datei an anderer Stelle geändert wurde

Vor dem Speichern prüft Shellglow, ob die Datei noch die ist, die es gelesen hat. Findet es eine Änderung, speichert es nicht: Eine Zeile über dem Text sagt das und bietet an:

- **Überschreiben**: speichert Ihren Text über die Datei, wie sie jetzt ist.
- **Neu einlesen**: übernimmt die Datei, wie sie jetzt ist. Ihre Änderungen hier gehen verloren.
- **Vergleichen**: zeigt die gespeicherte Datei neben Ihrem Text, in einem weiteren Tab, damit Sie nachsehen können, bevor Sie wählen (siehe [Dateien nebeneinander vergleichen](#files-compare)).
- **Speichern unter**: behält Ihren Text in einer anderen Datei auf diesem Computer.

Das Kreuz schließt die Zeile und lässt alles, wie es ist. Ist die Datei nicht mehr da, bietet die Zeile **Speichern** und **Speichern unter** an.

Diese Prüfung kann eine Änderung übersehen. Und eine Änderung, die jemand anderes danach vornimmt, während Ihr Text gespeichert wird, kann ohne Warnung überschrieben werden. Das gilt für jeden Server, auch für WebDAV, Azure Blob Storage und Google Cloud Storage.

#### Schließen mit nicht gespeicherten Änderungen

Beim Schließen eines Tabs, eines Fensters oder von Shellglow wird zuerst gefragt: **Änderungen an** dem Dokument **speichern?** Zur Wahl stehen **Speichern**, **Nicht speichern** oder **Abbrechen**. Bei mehreren Dokumenten wird einmal gefragt, für alle zusammen: **Alle speichern**, **Nicht speichern** oder **Abbrechen**. Gelingt ein Speichern nicht, wird nichts geschlossen.

Nicht gespeicherter Text steht nur in seinem Tab, nie in einer eigenen Datei, und lässt sich daher nicht zurückholen, wenn Shellglow unerwartet beendet wird. Ein gespeicherter Arbeitsbereich merkt sich, welche Dateien offen waren, nicht, was in sie getippt wurde. Eine Datei auf einem nicht gespeicherten Host (mit Schnellverbindung geöffnet) merkt er sich nicht.

Solange Shellglow gesperrt ist, sind Dokumente ausgeblendet, und nichts wird geöffnet, gespeichert oder geschlossen. Wer Shellglow dann beendet, verwirft, was nicht gespeichert ist: siehe [Der Sperrbildschirm](#vault-lock).

#### Was Ihre Organisation festlegt

Das Öffnen der Datei eines Servers liest sie, und das Speichern sendet sie zurück. Wo Ihre Organisation Downloads, Uploads oder das Ändern von Dateien auf Servern ausgeschaltet hat, wird die Datei nicht geöffnet oder nicht gespeichert, und eine Meldung sagt das. Wo eine Aufzeichnung der Übertragungen geführt wird, steht jedes Lesen und jedes Speichern der Datei eines Servers darin.

#### In anderem Programm öffnen

**In anderem Programm öffnen** holt eine Kopie der Datei eines Servers und öffnet sie in einem Programm auf Ihrem Computer. Jedes Mal, wenn Sie sie dort speichern, sendet Shellglow Ihre Änderungen über die Übertragungsliste zurück an den Server und meldet **Ihre Änderungen wurden an** die Datei **gesendet**.

Aktive Bearbeitungen erscheinen im Bereich **Offene Bearbeitungen** auf der Seite **Dateien** sowie im Dateibereich des Terminals mit Host, Ordner und Status jeder Datei. Dort können Sie die Datei erneut im Editor öffnen, ausstehende oder fehlgeschlagene Änderungen erneut senden, eine Kopie auf diesem Computer speichern oder die Bearbeitung schließen.

Stellt Shellglow fest, dass jemand die Datei auf dem Server geändert oder entfernt hat, während Sie sie bearbeitet haben, lässt es die Datei auf dem Server, wie sie ist. Wählen Sie **Lösen…**, um zu entscheiden, ob Sie **Serverdatei ersetzen** (oder **Auf Server neu anlegen**), **Serverversion behalten und neu laden**, **Als neue Datei auf dem Server speichern**, **Kopie auf diesem Computer speichern** oder **Später entscheiden** möchten. Auch hier kann die Prüfung eine Änderung übersehen, und eine danach vorgenommene kann ohne Warnung überschrieben werden.

Die Kopie wird entfernt, wenn Sie die Bearbeitung schließen. Wird Shellglow geschlossen, während Änderungen den Server noch nicht erreicht haben, fragt es vorher nach; ungesendete Kopien bleiben im Ordner **editing** im [Datenordner von Shellglow](#trouble-data) erhalten und erscheinen beim nächsten Start wieder unter **Offene Bearbeitungen**, sodass Sie sie erneut öffnen, senden, als Kopie speichern oder verwerfen können.

Welches Programm sie öffnet:

- Gewöhnliche Dateien öffnen sich in dem Programm, das Ihr System für sie verwendet.
- Skripte und andere Dateien, die beim Öffnen ausgeführt würden (etwa .bat, .ps1, .sh oder Webseiten), öffnen sich stattdessen in einem einfachen Texteditor: unter Windows im Editor (Notepad).
- Programme werden nie geöffnet: Shellglow meldet, dass die Datei ein Programm ist und deshalb hier nicht geöffnet wird.

Dateien auf diesem Computer öffnen sich direkt, auf dieselbe Weise.

@index: Datei bearbeiten; Texteditor; Editor; Dokument; entfernt bearbeiten; auf dem Server speichern; Datei öffnen; als Text anzeigen; als Bytes anzeigen; Hex; nicht gespeicherte Änderungen; Datei auf dem Server geändert; überschreiben; neu einlesen; Notepad; in anderem Programm öffnen

## Dateien nebeneinander vergleichen {#files-compare}

Shellglow zeigt zwei Textdateien nebeneinander in einem Tab, mit markierten abweichenden Zeilen. Die Dateien können auf diesem Computer liegen, auf einem Server oder eine hier und eine dort. Das Vergleichen ändert keine der beiden Dateien.

- Zwei Dateien im selben Ordner: Wählen Sie beide aus, klicken Sie mit der rechten Maustaste und wählen Sie **Nebeneinander vergleichen**.
- Zwei Dateien an verschiedenen Orten: Klicken Sie mit der rechten Maustaste auf die erste und wählen Sie **Zum Vergleichen auswählen**. Klicken Sie dann mit der rechten Maustaste auf die andere, auf einer der beiden Seiten oder auf einem anderen Host, und wählen Sie **Vergleichen mit**: Das Menü nennt die Datei, die Sie zuerst gewählt haben.
- Auf der Seite **Werkzeuge** hat [Dateien vergleichen](#tools-compare-files) eine Schaltfläche **Nebeneinander** für die beiden Dateien in seinen Feldern.
- Von einer Befehlszeile aus: **shellglow --compare-files** und zwei Dateien dieses Computers.
- In einem Dokument zeigt **Mit gespeicherter Fassung vergleichen** in der Symbolleiste Ihre Änderungen neben der Datei, wie sie gespeichert ist.

Die erste Datei steht links und die zweite rechts, jede unter ihrem Namen. Die Zeile darüber sagt, wo beide liegen.

- **F8** oder **Alt+Pfeil unten** geht zur nächsten Änderung, **Umschalt+F8** oder **Alt+Pfeil oben** zur vorherigen. Die Pfeilschaltflächen über den Dateien tun dasselbe, neben **Änderung 2 von 5** und den Zahlen der hinzugefügten, entfernten und geänderten Zeilen.
- **Leerzeichen ignorieren**, **Groß-/Kleinschreibung ignorieren** und **Zeilenenden ignorieren** lassen diese Unterschiede weg.
- **Als eine Liste** zeigt beide Dateien in einer Spalte; **Nebeneinander** stellt sie wieder nebeneinander.
- **Diese Änderung kopieren** und **Den ganzen Vergleich kopieren** kopieren, was Sie sehen, als Text.
- **Seiten tauschen** setzt die linke Datei nach rechts.
- **Beide Dateien neu einlesen** vergleicht die Dateien, wie sie jetzt sind.

Gibt es nichts zu zeigen, meldet der Tab **Keine Unterschiede**. Eine Datei, die kein Text ist oder die zu groß ist, wird nicht verglichen, und der Tab sagt, welche.

Der Vergleich einer Datei auf einem Server liest sie: Wo Ihre Organisation Downloads ausgeschaltet hat, wird sie nicht verglichen.

@index: Dateien vergleichen; nebeneinander; diff; Unterschiede; nächste Änderung; vorherige Änderung; Seiten tauschen; mit gespeicherter Fassung vergleichen; F8

## Berechtigungen, umbenennen und löschen {#files-permissions}

Ein Rechtsklick auf eine Datei oder einen Ordner öffnet ein Menü: **Öffnen**, **Bearbeiten**, **Kopieren**, **Umbenennen**, **Berechtigungen**, **Neuer Ordner** und **Löschen**. Eine Datei hat außerdem **Als Text anzeigen**, **Als Bytes anzeigen**, **In anderem Programm öffnen** und **Zum Vergleichen auswählen** (siehe [Dateien bearbeiten](#files-edit) und [Dateien nebeneinander vergleichen](#files-compare)).

#### Berechtigungen

Die Spalte **Berechtigungen** zeigt, wer jede Datei lesen, schreiben und ausführen darf, wie unter Linux (zum Beispiel **rw-r--r--**). Sie erscheint nur an Orten, die Berechtigungen haben: SFTP- und FTP-Server und dieser Computer unter Linux und macOS. S3, WebDAV, Azure und Google Cloud Storage haben keine, Windows-Ordner auch nicht, daher fehlen dort die Spalte und die Aktion **Berechtigungen**.

Um sie zu ändern, wählen Sie eine oder mehrere Dateien aus, klicken mit der rechten Maustaste, wählen **Berechtigungen** und geben den neuen Wert als drei oder vier Ziffern von 0 bis 7 ein. Das Feld beginnt mit den jetzigen Berechtigungen der Dateien, wenn alle dieselben haben:

- **644**: Der Besitzer darf lesen und schreiben, alle anderen nur lesen.
- **755**: wie 644, und alle dürfen sie auch ausführen (oder den Ordner öffnen).
- **600**: Nur der Besitzer darf sie lesen und schreiben.

Nur die gewählten Dateien ändern sich, nicht der Inhalt eines Ordners, und sonst ändert sich nichts an ihnen: weder der Besitzer noch die Daten. **Abbrechen** ändert nichts. Ihre Organisation kann das Ändern von Berechtigungen auf Servern verbieten.

#### Umbenennen und neue Ordner

**Umbenennen** fragt nach dem neuen Namen. **Neuer Ordner** (auch eine Schaltfläche unten auf jeder Seite) fragt nach dem Namen des anzulegenden Ordners.

#### Löschen

Wählen Sie die Dateien aus und klicken Sie auf **Löschen** (die Papierkorb-Schaltfläche), oder wählen Sie **Löschen** im Menü. Shellglow fragt, ob sie endgültig gelöscht werden sollen, denn **Das kann nicht rückgängig gemacht werden.** Dateien, die der Filter oder die Augen-Schaltfläche in der Liste ausblendet, sind nicht ausgewählt und werden daher nicht gelöscht. Wird ein Ordner gelöscht, wird auch alles darin gelöscht, einschließlich der Dateien, die nicht angezeigt werden.

@index: Berechtigungen; Rechte; chmod; 644; 755; umbenennen; neuer Ordner; Dateien löschen

## Versteckte Dateien, Filter und Sortierung {#files-hidden}

#### Versteckte Dateien

Unter Linux und ähnlichen Systemen sind Dateien versteckt, deren Namen mit einem Punkt beginnen (etwa **.bashrc**). Klicken Sie auf **Versteckte Dateien anzeigen** (die Augen-Schaltfläche), um sie anzuzeigen; sie erscheinen etwas blasser. Klicken Sie erneut, um sie auszublenden. Jede Seite merkt sich ihre eigene Wahl. Ob versteckte Dateien anfangs angezeigt werden, legen Sie in den [Einstellungen](#settings) fest.

#### Filtern

Geben Sie einen Teil eines Namens in das Feld **Filtern** ein, um nur die Dateien anzuzeigen, deren Namen ihn enthalten. Leeren Sie das Feld, um wieder alles zu sehen. Wenn der Filter oder die Augen-Schaltfläche eine ausgewählte Datei ausblendet, ist sie nicht mehr ausgewählt, auch wenn sie wieder angezeigt wird.

#### Sortieren

Klicken Sie auf eine Spaltenüberschrift, **Name**, **Geändert** oder **Größe**, um danach zu sortieren. Klicken Sie erneut auf dieselbe Überschrift, um die Reihenfolge umzukehren. Ein Pfeil neben der Überschrift zeigt, wie die Liste sortiert ist.

In einem schmalen Fenster werden die Spalten **Geändert** und **Berechtigungen** ausgelassen, um Platz für die Namen zu schaffen.

@index: versteckte Dateien; Punktdateien; Filter; filtern; sortieren; Spalten; Versteckte Dateien anzeigen
