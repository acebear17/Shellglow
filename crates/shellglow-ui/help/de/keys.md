# Schlüssel und Zugangsdaten {#keys}

Die Seite **Schlüssel**, oben **Schlüssel und Zugangsdaten** genannt, versammelt alles, womit Shellglow beweist, wer Sie sind, sowie die Server, die es wiederzuerkennen gelernt hat. Öffnen Sie sie über die Leiste links.

Sie hat vier Teile:

- **Schlüssel**: Ihre SSH-Schlüssel. Ein Schlüssel meldet Sie ohne Passwort an. Siehe [Einen Schlüssel erstellen](#keys-make) und [Einen Schlüssel importieren](#keys-import).
- **Zugangsdaten**: gespeicherte Benutzernamen mit ihren Passwörtern, die mehrere Hosts gemeinsam nutzen können. Siehe [Zugangsdaten](#keys-signins).
- **Bekannte Server**: die Server, deren Identität Sie akzeptiert haben. Siehe [Bekannte Server](#keys-known).
- **Passwort-Manager**: ob die von Ihnen verwendeten Passwort-Manager erreichbar sind. Siehe [Passwort-Manager auf dieser Seite](#keys-managers).

Geheime Teile wie private Schlüssel und Passwörter bleiben im verschlüsselten Tresor von Shellglow oder in Ihrem Passwort-Manager. Sie werden auf dieser Seite nie angezeigt. Siehe [Der Tresor](#vault).

@index: Schlüssel; SSH-Schlüssel; Zugangsdaten; Anmeldedaten; Schlüssel und Zugangsdaten; bekannte Server; Identitäten

## Einen Schlüssel erstellen {#keys-make}

So erstellen Sie einen neuen SSH-Schlüssel:

1. Klicken Sie oben auf der Seite **Schlüssel** auf **Neuer Schlüssel**.
2. Geben Sie unter **Name** einen Namen ein, damit Sie ihn später wiedererkennen (zum Beispiel Arbeitslaptop).
3. Wählen Sie eine **Art**: **Ed25519** (die erste und für fast alle eine gute Wahl), **ECDSA P-256**, **ECDSA P-384**, **ECDSA P-521** oder **RSA 4096**. Wählen Sie RSA nur für einen alten Server, der nichts anderes akzeptiert.
4. Wenn Sie möchten, geben Sie eine **Passphrase (optional)** ein. Sie sperrt den Schlüssel, sodass eine Kopie davon ohne die Passphrase nutzlos ist.
5. Klicken Sie auf **Schlüssel erstellen**.

Der neue Schlüssel erscheint in der Liste **Schlüssel**, mit seiner Art und seinem Fingerabdruck (einem kurzen Code, der ihn kennzeichnet). Sein privater Teil kommt in den Tresor; nur der öffentliche Teil wird offen aufbewahrt.

Bringen Sie den Schlüssel als Nächstes auf die Server, bei denen Sie sich anmelden möchten: siehe [Einen Schlüssel auf einen Host übertragen](#keys-send). Wählen Sie ihn dann im Feld **Schlüssel** des Hosts: siehe [Einen Host hinzufügen](#hosts-add).

Um einen Schlüssel zu löschen, klicken Sie daneben auf **Entfernen**. Eine Meldung bietet für einige Augenblicke an, dies rückgängig zu machen.

@index: neuer Schlüssel; Schlüssel erstellen; Schlüssel erzeugen; Schlüssel generieren; Ed25519; RSA; ECDSA; Passphrase; Fingerabdruck

## Einen Schlüssel importieren {#keys-import}

Wenn Sie bereits eine private SSH-Schlüsseldatei haben, zum Beispiel eine mit ssh-keygen erstellte, können Sie sie übernehmen.

1. Klicken Sie oben auf der Seite **Schlüssel** auf **Schlüssel importieren**.
2. Wählen Sie die private Schlüsseldatei (nicht die, die auf .pub endet).

Der Schlüssel erhält den Namen der Datei, und sein privater Teil wird im Tresor gespeichert. Die Originaldatei bleibt, wo sie war.

Ein mit einer Passphrase geschützter Schlüssel bleibt geschützt: Shellglow fragt nach der Passphrase, wenn der Schlüssel verwendet wird. Da der Schlüssel gesperrt ist, kann Shellglow beim Import seinen öffentlichen Teil nicht lesen. Seine Zeile in der Liste zeigt daher keinen Fingerabdruck, und das Kopieren oder Übertragen seines öffentlichen Schlüssels auf einen Host funktioniert nicht. Verwenden Sie für einen solchen Schlüssel die .pub-Datei, die dazugehört.

@index: Schlüssel importieren; private Schlüsseldatei; ssh-keygen; id_ed25519; id_rsa; Passphrase

## Den öffentlichen Schlüssel kopieren {#keys-copy}

Den öffentlichen Teil eines Schlüssels können Sie gefahrlos weitergeben: Er ist das, was ein Server braucht, um den Schlüssel hereinzulassen.

Um ihn zu kopieren, klicken Sie neben dem Schlüssel auf **Öffentlichen Schlüssel kopieren**, oder klicken Sie einfach auf die Zeile des Schlüssels. Der öffentliche Schlüssel liegt nun als eine Textzeile in der Zwischenablage, bereit zum Einfügen in die Datei authorized_keys eines Servers, in eine Web-Verwaltungsoberfläche oder in eine Nachricht an die Person, die den Server betreut.

Damit Shellglow den Schlüssel stattdessen für Sie auf einen Server bringt, siehe [Einen Schlüssel auf einen Host übertragen](#keys-send).

@index: öffentlichen Schlüssel kopieren; öffentlicher Schlüssel; authorized_keys; Zwischenablage; Schlüssel weitergeben

## Einen Schlüssel auf einen Host übertragen {#keys-send}

Shellglow kann einen Schlüssel für Sie zu einem Server hinzufügen, sodass Sie sich von da an damit anmelden können.

1. Klicken Sie neben dem Schlüssel auf **Auf einen Host übertragen**.
2. Geben Sie im sich öffnenden Feld (mit dem Titel **Verbinden**) den Namen eines gespeicherten Hosts ein, genau so, wie er in Ihrer Hostliste erscheint, oder seine Adresse.
3. Klicken Sie auf OK.

Shellglow verbindet sich auf dem üblichen Weg mit diesem Host (zum Beispiel mit seinem Passwort) und fügt den öffentlichen Schlüssel dort der Datei .ssh/authorized_keys in Ihrem Home-Ordner hinzu. Es legt den Ordner und die Datei bei Bedarf an, mit Berechtigungen, die nur Sie lesen können, und fügt den Schlüssel nicht doppelt hinzu. Wenn es fertig ist, sehen Sie **Schlüssel zu** (Name des Hosts) **hinzugefügt**.

Passt der Name zu keinem gespeicherten Host, geschieht nichts. Das funktioniert bei Servern mit einer Unix-ähnlichen Shell, etwa Linux, BSD oder macOS.

@index: auf einen Host übertragen; Schlüssel installieren; Schlüssel auf den Server kopieren; ssh-copy-id; authorized_keys

## Zugangsdaten {#keys-signins}

Zugangsdaten sind ein Benutzername mit seinem Passwort, einmal gespeichert und von beliebig vielen Hosts verwendet. Ändert sich das Passwort, ändern Sie es an einer Stelle.

Um welche hinzuzufügen, klicken Sie auf **Neue Zugangsdaten** und füllen Sie aus:

- **Name**: wie sie in Listen heißen. Bleibt das Feld leer, wird der Benutzername verwendet.
- **Benutzername**: der Name, mit dem Sie sich anmelden.
- **Passwort oder eine Referenz wie op://vault/item/password**: entweder das Passwort selbst, das in den Tresor von Shellglow kommt, oder eine Referenz auf seinen Ort in Ihrem Passwort-Manager. Sie können es leer lassen.

Klicken Sie auf **Speichern**. Die Zugangsdaten erscheinen unter **Zugangsdaten** mit ihrem Benutzernamen. Um sie zu verwenden, wählen Sie sie im Feld **Anmeldung** eines Hosts (siehe [Einen Host hinzufügen](#hosts-add)).

Klicken Sie neben Zugangsdaten auf **Entfernen**, um sie zu löschen; eine Meldung bietet an, dies rückgängig zu machen. Zu Passwort-Managern siehe [Passwort-Manager](#managers).

@index: Zugangsdaten; neue Zugangsdaten; Anmeldedaten; Identitäten; gespeichertes Passwort; Benutzername; Passwortreferenz

## Bekannte Server {#keys-known}

Wenn Sie sich zum ersten Mal mit einem Server verbinden, zeigt Shellglow seinen Fingerabdruck und fragt, ob Sie ihm vertrauen. Sagen Sie Ja, wird der Server mit seinem Namen und Fingerabdruck zu **Bekannte Server** hinzugefügt. Beim nächsten Mal prüft Shellglow, ob der Server noch denselben Schlüssel hat; das schützt Sie davor, dass sich jemand als dieser Server ausgibt.

Ändert sich der Schlüssel eines bekannten Servers, warnt Shellglow Sie und verbindet sich nur, wenn Sie zustimmen. Ein Schlüssel kann sich aus gutem Grund ändern (der Server wurde neu installiert) oder aus einem schlechten, fragen Sie also bei der Person nach, die ihn betreibt. Siehe [Verbindungsprobleme](#trouble-connect).

Klicken Sie neben einem Server auf **Vergessen**, um ihn aus der Liste zu entfernen; eine Meldung bietet an, dies rückgängig zu machen. Die nächste Verbindung fragt dann erneut, wie beim ersten Besuch. Tun Sie das, wenn Sie wissen, dass ein Server neu aufgesetzt wurde und sich sein Schlüssel geändert hat.

@index: bekannte Server; bekannte Hosts; known_hosts; Serverschlüssel; Host-Schlüssel; Fingerabdruck; Server vergessen

## Passwort-Manager auf dieser Seite {#keys-managers}

Der Bereich **Passwort-Manager** unten rechts zeigt jeden eingeschalteten Passwort-Manager, mit einem Häkchen, wenn Shellglow ihn erreichen kann, und einem Warnzeichen, wenn nicht, dazu einen kurzen Hinweis zum Grund.

Ist keiner eingerichtet, zeigt er **Keiner eingerichtet.** und bietet **In den Einstellungen einrichten** an. Andernfalls heißt die Schaltfläche **In den Einstellungen ändern**. Beide öffnen die Einstellungen der Passwort-Manager.

Wie Sie 1Password, Bitwarden, Passbolt und andere verbinden, erklärt [Passwort-Manager](#managers).

@index: Passwort-Manager; 1Password; Bitwarden; Passbolt; In den Einstellungen ändern
