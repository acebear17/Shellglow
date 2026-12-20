# Der Tresor {#vault}

Im Tresor bewahrt Shellglow Ihre Geheimnisse auf: die Passwörter, die Sie sich merken lassen, die privaten Teile Ihrer Schlüssel und das, was Shellglow braucht, um Sie bei einem Passwort-Manager anzumelden. Alles darin ist verschlüsselt, und er öffnet sich nur mit Ihrem **Master-Passwort**.

Der Tresor ist eine einzige Datei im Datenordner Ihres eigenen Kontos:

- Unter Windows: **%APPDATA%\Shellglow\vault.sgv**.
- Unter Linux: **~/.local/share/shellglow/vault.sgv** (oder der Ordner shellglow in **$XDG_DATA_HOME**, wenn das ein Ordner in Ihrem Home-Verzeichnis ist).
- Unter macOS: **~/Library/Application Support/Shellglow/vault.sgv**.

Shellglow lässt sich nicht auf eine andere Tresordatei umstellen, und eine portable Kopie von Shellglow bewahrt neben sich nur ihre Einstellungen auf, nie Ihre Geheimnisse.

#### An Ihr Konto gebunden

Der Tresor ist an das Konto gebunden, mit dem Sie am Computer angemeldet sind. Ein Teil dessen, was ihn öffnet, wird vom System allein für Ihr Konto aufbewahrt (unter Windows von Windows selbst, unter macOS vom Anmelde-Schlüsselbund, unter Linux von systemd oder Ihrem Schlüsselbund: GNOME Keyring, KWallet oder KeePassXC). Eine Kopie der Datei, die in ein anderes Konto oder auf einen anderen Computer gebracht wird, öffnet sich daher nicht allein mit dem Master-Passwort, und Shellglow fragt nie nach dem Passwort eines Tresors, der jemand anderem gehört.

Unter macOS ist dieser Teil ein Eintrag namens **Shellglow vault binding** in Ihrem Anmelde-Schlüsselbund. Nach jedem Update von Shellglow fragt macOS einmal nach Ihrem Anmeldepasswort, bevor Shellglow ihn lesen darf: Geben Sie es ein und wählen Sie **Immer erlauben**. Wählen Sie **Ablehnen**, bleibt der Tresor geschlossen; beenden Sie Shellglow und öffnen Sie es erneut, um wieder gefragt zu werden.

Das bedeutet auch, dass eine Kopie der Tresordatei für sich allein keine Sicherung ist. Bewahren Sie auch den [Wiederherstellungscode](#vault-recovery) sicher auf.

#### Das Master-Passwort

Sie wählen es, wenn der Tresor erstellt wird: mindestens 10 Zeichen (Ihre Organisation kann mehr verlangen). Ein Tresor, dessen Master-Passwort kürzer ist, öffnet sich weiterhin; nur ein neues oder geändertes braucht 10. Niemand kann es für Sie wiederherstellen, wählen Sie also eines, das Sie sich merken, oder bewahren Sie den Wiederherstellungscode auf. Sie können es später unter **Einstellungen**, **Tresor** ändern: siehe [Tresor-Einstellungen](#vault-settings).

@index: Tresor; Master-Passwort; verschlüsselt; Geheimnisse; vault.sgv; an Ihr Konto gebunden; Sicherung; Backup; Passwortspeicher

## Den Tresor erstellen {#vault-create}

Shellglow funktioniert auch ohne Tresor: Hosts fragen dann einfach jedes Mal nach ihrem Passwort. Einen Tresor brauchen Sie, damit Passwörter gespeichert werden.

So erstellen Sie einen:

1. Öffnen Sie **Einstellungen** und dann **Tresor**. In der ersten Zeile steht **Noch kein Tresor**. Klicken Sie auf **Einrichten**.
2. Geben Sie unter **Master-Passwort wählen** ein Master-Passwort ein und klicken Sie auf **Weiter**.
3. Geben Sie es unter **Master-Passwort erneut eingeben** noch einmal ein und klicken Sie auf **Tresor erstellen**.
4. Shellglow zeigt **Ihr Wiederherstellungscode**. Schreiben Sie ihn auf oder bewahren Sie ihn in einem Passwort-Manager auf, und klicken Sie dann auf **Ich habe ihn gespeichert**. Siehe [Der Wiederherstellungscode](#vault-recovery).
5. Shellglow bietet **Mit PIN entsperren** an. Wählen Sie eine PIN, oder schließen Sie die Frage, um ohne auszukommen. Siehe [Die PIN](#vault-pin).

Soll ein Passwort gespeichert werden und es gibt noch keinen Tresor, sagt die Meldung das und hat eine Schaltfläche **Einrichten**, die Sie durch dieselben Schritte führt. Was Sie eingegeben haben, bleibt im Formular.

Ein Klick auf **Sperren**, solange es noch keinen Tresor gibt, führt Sie ebenfalls durch diese Schritte und sperrt dann.

Wenn der Computer unter Linux keine Möglichkeit hat, den Tresor an Ihr Konto zu binden, sagt Shellglow das: Installieren Sie GNOME Keyring, KWallet oder KeePassXC (mit eingeschaltetem Secret Service) und versuchen Sie es dann erneut.

@index: Tresor erstellen; Tresor einrichten; Tresor anlegen; Noch kein Tresor; Einrichten

## Die PIN {#vault-pin}

Eine PIN ist ein kurzer Code, der Shellglow statt des langen Master-Passworts entsperrt. Sie ist optional und gehört zu Ihrem Konto auf diesem Computer.

- Sie braucht mindestens 4 Zeichen (Buchstaben, Ziffern oder beides), oder mehr, wenn Ihre Organisation mehr verlangt (bis zu 12). Sie darf nicht dem Master-Passwort gleichen.
- Sie geben sie zweimal ein. Stimmen die beiden nicht überein, fragt Shellglow erneut.
- Die PIN selbst wird nie gespeichert. Was sie prüft, liegt im Tresor, kann also erst gelesen werden, wenn der Tresor geöffnet ist, und funktioniert auch nach einem Neustart von Shellglow weiter.

Shellglow bietet direkt nach dem ersten Erstellen des Tresors eine PIN an: **Mit PIN entsperren**. Sie können auch jederzeit eine wählen, unter **Einstellungen**, **Tresor**, in der Zeile **PIN**, mit **Einschalten**. Mit einer PIN hat die Zeile **PIN** die Schaltfläche **Ändern**, und **PIN ausschalten** beendet sie sofort. All das erfordert einen geöffneten Tresor.

#### Wann stattdessen nach dem Master-Passwort gefragt wird

- Beim ersten Öffnen von Shellglow, solange **Beim ersten Öffnen von Shellglow nach dem Master-Passwort fragen** eingeschaltet ist (anfangs ist es das). Ist es ausgeschaltet, öffnet die PIN Shellglow auch beim Start.
- Wenn seit der letzten Eingabe des Master-Passworts die Stunden unter **Erneut nach dem Master-Passwort fragen nach (Stunden)** vergangen sind (anfangs 12). Die Eingabe der PIN setzt sie nicht zurück. Schalten Sie **Nie ablaufen** ein, damit die PIN weiter funktioniert; die Stunden sind ausgegraut, solange es eingeschaltet ist.
- Nach zu vielen falschen PINs hintereinander (5, sofern Ihre Organisation nicht weniger festlegt). Auf dem Bildschirm steht **Zu viele falsche PINs: Geben Sie das Master-Passwort ein.** Das Schließen von Shellglow gibt keine weiteren Versuche.
- Wenn die PIN ausgeschaltet ist oder Ihre Organisation keine erlaubt.

Wenn die PIN Shellglow beim Start öffnen kann, bewahrt Shellglow neben dem Tresor eine Datei auf, die nur Ihr Konto auf diesem Computer verwenden kann. Wer als Ihr Konto handeln könnte, könnte damit unbegrenzt PINs ausprobieren; eine längere PIN ist daher sicherer. Wird zuerst nach dem Master-Passwort gefragt, wird diese Datei nicht aufbewahrt.

@index: PIN; schnell entsperren; Mit PIN entsperren; Erneut nach dem Master-Passwort fragen nach; Nie ablaufen; Beim ersten Öffnen von Shellglow nach dem Master-Passwort fragen; falsche PIN; Einschalten; PIN ausschalten; Ändern

## Mit Ihrem Konto entsperren {#vault-account}

Das Konto, mit dem Sie an diesem Computer angemeldet sind, kann den Tresor beim Start von Shellglow öffnen, sodass Sie das Master-Passwort nicht eingeben. Das ist ausgeschaltet, bis Sie es einschalten: **Einstellungen**, **Tresor**, **Mit Ihrem Konto entsperren**, **Einschalten**. Shellglow fragt dafür noch einmal nach dem Master-Passwort.

- Beim Start von Shellglow hat der Sperrbildschirm die Schaltfläche **Mit Ihrem Konto entsperren**.
- Nachdem Shellglow gesperrt wurde, von selbst oder durch Sie, gibt es diese Schaltfläche nicht: Geben Sie die PIN oder das Master-Passwort ein. Hat Ihr Konto den Tresor geöffnet, funktioniert die PIN, sobald Sie einmal das Master-Passwort eingegeben haben.
- Das Master-Passwort funktioniert immer, und Sie brauchen es weiterhin. Bewahren Sie es sicher auf.

Wer Ihr Konto auf diesem Computer benutzen kann, kann dann Shellglow starten und verwenden, was im Tresor liegt. Das kann auch ein Programm, das unter Ihrem Konto läuft, selbst wenn Shellglow gesperrt oder geschlossen ist. Lassen Sie es ausgeschaltet, wenn andere dasselbe Konto benutzen oder wenn Sie den Computer angemeldet und ungesperrt zurücklassen.

Kann Ihr Konto den Tresor nicht mehr öffnen (der Sicherheitschip des Computers wurde gelöscht oder Ihr Schlüsselbund geleert), sagt Shellglow das und fragt nach dem Master-Passwort. Schalten Sie danach **Mit Ihrem Konto entsperren** aus und wieder ein. **Ausschalten** beendet es sofort und entfernt, was das System dafür aufbewahrt hat. Ältere Kopien der Tresordatei, etwa Sicherungen, lassen sich mit Ihrem Konto weiterhin öffnen.

Die Zeile gibt es nur, wo der Tresor an Ihr Konto gebunden ist. Sie ist gesperrt, wo Ihre Organisation es nicht erlaubt oder bei jedem Öffnen von Shellglow das Master-Passwort verlangt.

@index: Mit Ihrem Konto entsperren; Entsperren mit dem Konto; DPAPI; Schlüsselbund; ohne Master-Passwort starten

## Der Sperrbildschirm {#vault-lock}

Wenn Shellglow gesperrt ist, ist jedes Fenster vom Sperrbildschirm verdeckt, auf dem **Shellglow ist gesperrt** steht. Nichts dahinter kann gesehen, beschrieben oder mit der Tastatur oder einem Bildschirmleser erreicht werden. Wenn Sie die Hilfe vom Sperrbildschirm aus öffnen, beginnt sie auf dieser Seite.

#### Sperren

- Shellglow sperrt sich nach einer Zeit ohne Benutzung selbst: **Tresor sperren nach (Minuten)** unter **Einstellungen**, **Tresor** (anfangs 15, oder **Nie**). Nur was Sie tun, zählt: Verbindungen, die ein Passwort lesen, halten ihn nicht offen.
- Um sofort zu sperren, wählen Sie **Sperren** in **Gehe zu oder ausführen…** (**Strg+K**) oder **Sperren** im Menü des Infobereichs.
- Wenn Sie Ihren Computer sperren, wird Shellglow nicht gesperrt: Seine eigene Zeit läuft weiter. Damit beides gesperrt ist, sperren Sie zuerst Shellglow oder wählen Sie eine kürzere Zeit.

Das Sperren löscht den geöffneten Tresor und die aus Passwort-Managern gelesenen Passwörter aus dem Speicher.

#### Entsperren

Geben Sie Ihre **PIN** oder Ihr **Master-Passwort** in das Feld ein und klicken Sie auf **Entsperren** (oder drücken Sie die Eingabetaste). Wenn das Feld nach einer PIN fragt, wechselt **Master-Passwort verwenden** zum Master-Passwort. Wenn Sie das Master-Passwort vergessen haben: **Vergessen? Wiederherstellungscode verwenden**, siehe [Der Wiederherstellungscode](#vault-recovery). Nach falschen Versuchen müssen Sie jedes Mal etwas länger warten.

#### Was im gesperrten Zustand weiterläuft

Verbindungen, Weiterleitungen und Server, die bereits laufen, laufen weiter. KI-Programmen wird alles verweigert, bis Sie entsperren. Entfernte Bildschirme in eigenen Fenstern werden ebenfalls verdeckt. Was Shellglow über die Befehlszeile öffnen sollte, wartet, bis Sie wieder angemeldet sind.

#### Den Sperrbildschirm verlassen

Die Schaltflächen der Titelleiste funktionieren weiterhin, das Fenster kann also verschoben, minimiert oder geschlossen werden. Wo der Tresor hier nicht geöffnet werden kann oder es keinen Infobereich gibt, zeigt der Sperrbildschirm **Shellglow beenden**. Läuft noch etwas, muss **Shellglow beenden** am Sperrbildschirm oder im Infobereich zweimal gewählt werden; beim ersten Mal zeigt der Sperrbildschirm: **Es läuft noch etwas: Wählen Sie erneut Shellglow beenden, um es zu beenden.** Als laufend zählt alles, was **Shellglow schließen?** aufzählen würde (siehe [Infobereich und Schließen](#start-tray)), und ebenso Dokumente mit ungespeicherten Änderungen. Portweiterleitungen und lokale Server zählen nicht mit; sie enden, wenn Shellglow beendet wird. Bei ungespeicherten Änderungen sagt die Meldung stattdessen, dass Sie zum Speichern entsperren oder zum Verwerfen erneut **Shellglow beenden** wählen können. Wird **Shellglow beenden** im Infobereich gewählt, während etwas läuft, zeigt auch der Sperrbildschirm die Schaltfläche. Solange Shellglow gesperrt ist, fragt das Schließen des Fensters nie. Steht **Beim Schließen des Fensters** auf **Beenden** oder gibt es keinen Infobereich, wird Shellglow beendet; läuft dann noch etwas, wird das Fenster stattdessen minimiert. Sonst geht das Fenster in den Infobereich.

Nur beim Start, wenn der Tresor noch nicht geprüft werden kann (zum Beispiel, weil Ihr Schlüsselbund noch gesperrt ist), lässt Sie **Ohne gespeicherte Passwörter fortfahren** ohne ihn hinein. **Sperren** versucht es später erneut mit dem Tresor.

@index: Sperrbildschirm; sperren; entsperren; automatisch sperren; Tresor sperren nach; Shellglow beenden; gesperrt; Ohne gespeicherte Passwörter fortfahren

## Der Wiederherstellungscode {#vault-recovery}

Der Wiederherstellungscode ist Ihr Weg zurück in den Tresor, wenn Sie das Master-Passwort vergessen oder wenn verloren geht, was den Tresor an Ihr Konto gebunden hat (ein neuer Computer, ein zurückgesetztes Windows-Passwort, ein verlorenes Profil). Er besteht aus 52 Buchstaben und Ziffern und öffnet den Tresor auf jedem Computer.

#### Wann er angezeigt wird

Shellglow zeigt **Ihr Wiederherstellungscode** einmal, wenn der Tresor erstellt wird, und erneut jedes Mal, wenn Sie einen neuen erzeugen. Er wird nie wieder angezeigt, und Shellglow speichert ihn nie. Das Fenster schließt sich nur mit **Ich habe ihn gespeichert**, damit ein versehentlicher Klick oder Tastendruck ihn nicht verlieren kann.

Bewahren Sie ihn auf Papier an einem sicheren Ort oder in einem Passwort-Manager auf. Shellglow bietet nicht an, ihn in einer Datei zu speichern: Wer diese Datei und eine Kopie Ihres Tresors hätte, könnte ihn öffnen. Es gibt auch keine Schaltfläche zum Kopieren, denn die Zwischenablage teilen sich alle Programme.

#### Ihn auf dem Sperrbildschirm verwenden

1. Klicken Sie auf **Vergessen? Wiederherstellungscode verwenden**.
2. Geben Sie den Code unter **Wiederherstellungscode** ein und klicken Sie auf **Weiter**. Leerzeichen, Bindestriche und Groß- und Kleinschreibung spielen keine Rolle.
3. Wählen Sie ein **Neues Master-Passwort** und geben Sie es unter **Neues Master-Passwort wiederholen** noch einmal ein.

Der Tresor öffnet sich, wieder an dieses Konto gebunden, mit dem neuen Master-Passwort. **Zurück** kehrt zum Master-Passwort zurück. Eine halb abgeschlossene Wiederherstellung wird nach zwei Minuten verworfen.

Wo der Tresor nicht geöffnet werden kann (weil er zum Beispiel zu einem anderen Konto gehört), tut **Mit Wiederherstellungscode wiederherstellen** dasselbe aus der Meldung heraus, die Shellglow anzeigt.

#### Einen neuen erzeugen

Klicken Sie unter **Einstellungen**, **Tresor** in der Zeile **Wiederherstellungscode** auf **Neuer Code** und geben Sie das Master-Passwort ein. Der alte Code funktioniert nicht mehr, und der Inhalt des Tresors wird mit einem neuen Schlüssel neu verschlüsselt, sodass eine alte Kopie der Datei mit dem alten Code nicht lesen kann, was Sie von nun an aufbewahren.

Ihre Organisation kann Wiederherstellungscodes ausschalten. Dann wird keiner angezeigt, und ein verlorenes Master-Passwort kann nicht wiederhergestellt werden.

@index: Wiederherstellungscode; Master-Passwort vergessen; Passwort vergessen; Ich habe ihn gespeichert; Neuer Code; wiederherstellen; Mit Wiederherstellungscode wiederherstellen

## Tresor-Einstellungen {#vault-settings}

Öffnen Sie **Einstellungen** und dann **Tresor**. Bei geöffnetem Tresor beginnt die Seite mit:

- **Master-Passwort**, mit **Ändern**: Geben Sie das Master-Passwort ein, das Sie jetzt verwenden, und dann zweimal das neue. Das neue ersetzt das alte sofort.
- **Wiederherstellungscode**, mit **Neuer Code**: siehe [Der Wiederherstellungscode](#vault-recovery).
- **PIN**, mit **Einschalten** oder mit **Ändern** und **PIN ausschalten**: siehe [Die PIN](#vault-pin).

Darunter:

- **Tresor sperren nach (Minuten)**: wie lange ohne Benutzung, bis Shellglow sich selbst sperrt, oder **Nie**.
- **Erneut nach dem Master-Passwort fragen nach (Stunden)**: wie lange nach dem Master-Passwort die PIN weiter funktioniert, und **Nie ablaufen**, damit sie weiter funktioniert.
- **Beim ersten Öffnen von Shellglow nach dem Master-Passwort fragen**: anfangs eingeschaltet. Ausgeschaltet öffnet die PIN Shellglow auch beim Start.
- **Passwörter aus Passwort-Managern behalten**: siehe [Passwort-Manager](#managers).
- **Passwörter speichern**: ob beim Verbinden eingegebene Passwörter im Tresor gespeichert werden: **Jedes Mal fragen**, **Immer** oder **Nie**. Wird gefragt, zeigt die Anmeldefrage **Diese Anmeldung merken**.

Eine Einstellung, über die Ihre Organisation entscheidet, zeigt an, dass sie von ihr festgelegt ist und nicht geändert werden kann. Wo sie eine Sperrzeit vorschreibt, wird **Nie** nicht angeboten.

@index: Tresor-Einstellungen; Master-Passwort ändern; Tresor sperren nach; Passwörter speichern; Diese Anmeldung merken

## Wenn sich der Tresor nicht öffnen lässt {#vault-problems}

Shellglow prüft den Tresor, bevor es nach irgendetwas fragt. Wenn etwas nicht stimmt, sagt es, was, lässt die Datei, wie sie ist, und zeigt die möglichen Wege.

- **Dieser Tresor gehört zu einem anderen Konto**: Er wurde für ein anderes Konto oder auf einem anderen Computer erstellt, oder was ihn an Ihr Konto gebunden hat, wurde zurückgesetzt. Shellglow fragt nie nach seinem Passwort. Wählen Sie **Mit Wiederherstellungscode wiederherstellen**, um ihn hier zu öffnen, oder **Neuen Tresor erstellen**. Ein neuer Tresor löscht den alten nie: Er wird beiseitegelegt, und sein Wiederherstellungscode kann ihn später noch zurückholen.
- **Die Tresordatei kann nicht gelesen werden**: Sie wurde verändert oder beschädigt. Es werden dieselben zwei Möglichkeiten angeboten.
- **Dieser Tresor wurde von einem neueren Shellglow erstellt**: Aktualisieren Sie Shellglow, um ihn zu öffnen.
- **Der Tresor konnte nicht geprüft werden**: Unter Linux ist Ihr Schlüsselbund vielleicht noch gesperrt; unter Windows konnte das System gerade nicht antworten. Entsperren Sie den Schlüsselbund und geben Sie dann das Master-Passwort ein oder klicken Sie unter **Einstellungen**, **Tresor** auf **Erneut versuchen**.
- Unter macOS kann dieselbe Meldung bedeuten, dass der Anmelde-Schlüsselbund Shellglow nicht zugelassen hat, zum Beispiel nach **Ablehnen**: Beenden Sie Shellglow, öffnen Sie es erneut und wählen Sie **Immer erlauben**, wenn macOS fragt. Auf jedem System kann sie auch bedeuten, dass die Tresordatei nicht gelesen werden konnte, etwa weil der Datenträger, auf dem sie liegt, einen Fehler gemeldet hat; dann hilft erneutes Öffnen nicht, und Sie sollten diesen Datenträger prüfen.
- **Die Datei des Tresors ist verschwunden**, während Shellglow gesperrt war: Legen Sie sie zurück und geben Sie dann das Master-Passwort ein, oder verwenden Sie den Wiederherstellungscode.

Bleibt das Problem bestehen, siehe [Fehlerbehebung](#trouble).

@index: anderes Konto; Tresor beschädigt; Tresor kann nicht geprüft werden; neueres Shellglow; Schlüsselbund gesperrt; Probleme mit dem Tresor
