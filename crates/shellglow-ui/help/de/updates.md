# Updates {#updates}

Shellglow kann neue Versionen selbst finden, prüfen und installieren, aus den Releases des Projekts auf GitHub. Dabei wird nichts in Ihrem Browser geöffnet.

- Einmal am Tag, beginnend etwa zwanzig Sekunden nach dem Öffnen von Shellglow, sucht es nach einer neuen Version. Der Start wartet nie darauf.
- Gibt es eine, erscheint in der Titelleiste eine Schaltfläche **Auf … aktualisieren** mit der neuen Versionsnummer.
- Testversionen und Versionen, die älter als Ihre sind, werden nie angeboten.

Gesendet werden nur der Name und die Version von Shellglow. Um die tägliche Prüfung auszuschalten, öffnen Sie **Einstellungen**, **Updates** und schalten **Nach Updates suchen** aus; dann fragt Shellglow GitHub nie etwas.

#### Vor der Verwendung geprüft

Zu jedem Release gehört eine Liste der Prüfsummen seiner Dateien, vom Projekt signiert. Shellglow behält eine heruntergeladene Datei nur, wenn sie zu dieser Liste passt, und lehnt ein Release ab, dessen Signatur sich nicht bestätigen lässt. Ein beschädigter oder ausgetauschter Download wird nie installiert. Ein Build von Shellglow, der die Signatur nicht prüfen kann, bietet nur den Download an, damit Sie ihn selbst installieren.

@index: Updates; Aktualisierung; neue Version; Nach Updates suchen; GitHub; Release; Auf Version aktualisieren

## Prüfen und installieren {#updates-install}

Um jetzt zu prüfen, öffnen Sie **Einstellungen**, dann **Über**, und klicken Sie auf **Nach Updates suchen**. **Dies ist die neueste Version.** bedeutet, dass es nichts Neueres gibt.

Wird ein Update angeboten, klicken Sie auf **Auf … aktualisieren** (in der Titelleiste oder auf der Seite **Über**). Ein Fenster zeigt Ihre Version, was neu ist und die Datei, die geholt würde. Wählen Sie:

- **Installieren (schließt Shellglow)**: lädt es herunter, prüft und installiert es. Shellglow schließt sich und öffnet sich wieder als neue Version.
- **Herunterladen**: speichert die Datei in Ihrem Download-Ordner, damit Sie sie selbst installieren. **Im Ordner anzeigen** öffnet ihn.
- **Diese Version überspringen**: diese Version wird nicht mehr angeboten; eine spätere schon.
- **Später erinnern**: fragt in einem Tag erneut.

Während es arbeitet, zeigt das Fenster **Herunterladen und prüfen…** mit einem Fortschrittsbalken; **Abbrechen** hält es an.

#### Mit offenen Sitzungen

Sind noch Sitzungen verbunden, schließt Shellglow sie nicht ungefragt. Es bietet **Sitzungen schließen und installieren** an, oder **Nicht jetzt**, um weiterzuarbeiten und später zu installieren. Ist Shellglow gesperrt, wartet das Update, bis Sie entsperren.

#### Wie es installiert wird

- Unter Windows ersetzt der Windows Installer Shellglow und öffnet es dann wieder. Braucht Windows einen Neustart, um fertig zu werden, sagt Shellglow es Ihnen. Braucht das Update eine neuere Visual C++-Runtime von Microsoft, als der Computer hat, wird es nicht installiert, und Sie behalten Ihre Version. Shellglow sagt es dann, und **Von Microsoft herunterladen** öffnet den Download in Ihrem Browser. Die Installation der Runtime braucht einen Administrator.
- Unter Debian, Ubuntu, Fedora, RHEL und openSUSE installiert es die Paketverwaltung des Systems, nachdem sie nach Ihrem Systempasswort gefragt hat.
- Unter macOS kann sich Shellglow nicht selbst ersetzen. **Herunterladen** speichert das neue Disk-Image, sobald es geprüft ist; beenden Sie Shellglow, öffnen Sie das Disk-Image und ziehen Sie Shellglow auf **Programme**. macOS fragt eventuell erneut, ob Sie es erlauben, und fragt einmal nach Ihrem Anmeldepasswort für den Tresor.
- Im Flatpak kann sich Shellglow ebenfalls nicht selbst ersetzen. **Herunterladen** speichert das neue Paket, sobald es geprüft ist; installieren Sie es mit **flatpak install --user** und der Datei. Beenden Sie Shellglow dann, auch im Infobereich, falls es dort bleibt, und öffnen Sie es wieder.
- Eine Kopie, die nicht mit einem Installationsprogramm installiert wurde (zum Beispiel von Hand entpackt), kann sich nicht selbst ersetzen: Laden Sie die Datei herunter und aktualisieren Sie sie so, wie Sie sie installiert haben.

Schlägt die Installation fehl, behalten Sie die Version, die Sie hatten.

#### Installieren, während Shellglow geöffnet ist

Starten Sie selbst ein Windows-Installationsprogramm (MSI), während Shellglow geöffnet ist, fragt es, ob es Shellglow schließen und danach wieder öffnen soll. Laufen noch Sitzungen, Übertragungen oder Server, fragt Shellglow Sie, bevor es sich schließt. Lassen Sie es geöffnet, braucht Windows vielleicht einen Neustart, um fertig zu werden.

@index: Update installieren; Herunterladen; Diese Version überspringen; Später erinnern; Sitzungen schließen und installieren; Nicht jetzt

## Von Ihrer Organisation verwaltete Updates {#updates-managed}

Verwaltet Ihre Organisation Shellglow, entscheidet sie, wann es aktualisiert wird, und Shellglow aktualisiert sich nicht selbst. Die Seite **Über** zeigt dann **Updates werden von Ihrer Organisation verwaltet**, und es wird nichts geprüft oder heruntergeladen.

Das ist der Fall, wenn:

- eine verwaltete Richtlinie Ihrer Organisation **Nach Updates suchen** ausschaltet (siehe [Richtlinien der Organisation](#policies)), oder
- Shellglow auf einem Windows-Computer für alle Benutzer installiert wurde.

Andere Richtlinien, zu welchem Thema auch immer, lassen Updates unverändert. Fragen Sie Ihren Helpdesk, wenn Sie eine neuere Version brauchen.

@index: verwaltete Updates; Updates werden von Ihrer Organisation verwaltet; Organisation; Installation für alle Benutzer; Installation pro Computer
