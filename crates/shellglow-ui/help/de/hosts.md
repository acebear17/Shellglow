# Hosts {#hosts}

Die Seite **Hosts** ist Ihr Adressbuch. Jeder Host ist ein Ziel, mit dem Sie sich verbinden: ein Server, ein Router, eine virtuelle Maschine, ein Remote-Desktop oder eine Shell auf diesem Computer.

Oben auf der Seite:

- das Feld **Host suchen oder ssh user@host eingeben** durchsucht Ihre Hosts, während Sie tippen, und verbindet mit dem Eingegebenen, wenn Sie die **Eingabetaste** drücken (siehe [Die erste Verbindung](#start-quick));
- **Verbinden**, **Neuer Host** und **Neue Gruppe**;
- die Tags, die Sie verwenden, und eine Sortierung (**Nach Name**, **Nach letzter Nutzung**, **Nach Adresse**).

Solange Sie noch keine Hosts haben, bietet die Seite **Importieren** an, um sie zu übernehmen. Sobald Sie welche haben, finden Sie **Importieren** und **Exportieren** unter **Einstellungen** › **Hosts**.

Darunter listet die Seite Ihre **Gruppen**, Ihre **Hosts**, die Shells von **Dieser Computer** und Ihren **Verlauf**.

Klicken Sie auf einen Host, um sich zu verbinden. Der Punkt an einem Host ist derselbe wie der Punkt an seinem Tab: grün, wenn er gerade verbunden ist, gelb, während er sich verbindet oder es erneut versucht, und rot, wenn seine Sitzung keine Verbindung herstellen konnte oder die Verbindung abgebrochen ist. Ein ausgegrautes Symbol bedeutet, dass der Host nicht antwortet (siehe [Nicht erreichbare Hosts](#hosts-offline)), und ein Stern bedeutet, dass er ein Favorit ist. Die Stift-Schaltfläche öffnet den Host-Editor, und die Schaltfläche **Mehr** (oder ein Rechtsklick) öffnet ein Menü mit **Verbinden**, **Dateien auf diesem Host**, **Bearbeiten**, **Duplizieren**, **Favorit**, **Link kopieren** und **Löschen**. Ein gelöschter Host lässt sich einige Sekunden lang mit **Rückgängig** zurückholen.

Mit der Tastatur geht **Tab** zu einer Liste von Karten, und die Pfeiltasten bewegen sich zwischen ihnen. **Eingabe** verbindet, und die **Menü**-Taste oder **Umschalt+F10** öffnet das Menü.

Sie können auch von überall **Strg+Umschalt+H** drücken, um zu dieser Seite zurückzukehren.

@index: Hosts; Hostliste; Adressbuch; Server; Verbindungen; Strg+Umschalt+H

## Einen Host hinzufügen und bearbeiten {#hosts-add}

Wählen Sie **Neuer Host**, um den Host-Editor zu öffnen. Er gleitet von rechts herein. Um einen Host später zu ändern, klicken Sie auf seine Stift-Schaltfläche (**Bearbeiten**).

Die üblichen Felder kommen zuerst:

- **Typ**: die Art der Verbindung, SSH, sofern Sie nichts anderes wählen (siehe [Verbindungsarten](#hosts-protocols)).
- **Bezeichnung**: der Name, der in Ihrer Liste angezeigt wird. Sie ist optional; ohne sie wird die Adresse verwendet.
- **Adresse** und **Port**: wo sich der Host befindet. Lassen Sie den Port leer, um den üblichen zu verwenden.
- **Gruppe**: wo der Host in Ihrer Liste einsortiert wird (siehe [Gruppen](#hosts-groups)).
- **Benutzername** und **Passwort**: siehe [Anmelden](#hosts-sign-in).
- **Schlüssel** und **Anmeldung**: siehe [Schlüssel an einem Host](#hosts-keys).
- **Tags**: durch Kommas getrennte Wörter, etwa **prod, web**.

Weiter unten folgen Abschnitte, die Sie durch Klick auf ihren Namen öffnen:

- **Weg zum Host**: Jump-Hosts, Proxys, **Keep-Alive alle (Sekunden)** und eine **Referenz im Passwort-Manager** (siehe [Jump-Hosts und Proxys](#hosts-jump)).
- **SSH**: **SSH-Agent verwenden**, **Agent weiterleiten**, **X11 weiterleiten**, **Nicht vertrauenswürdige X11-Weiterleitung** (sichtbar, wenn X11 weitergeleitet wird), **Komprimierung**, **Alte Algorithmen erlauben** (nur für alte Geräte; sie sind schwach), **Serverlast anzeigen**, **Statt der Shell ausführen** und **Umgebung (NAME=Wert)**.
- **Terminal**: **Farben**, **Hervorhebung**, **Beim Verbinden ausführen** (ein Snippet, siehe [Ein Snippet beim Verbinden ausführen](#snippets-start)), **Makro beim Verbinden**, **Terminaltyp**, **Bei Verbindungsabbruch neu verbinden**, **Ausgabe aufzeichnen** und **Schreibgeschützt**.
- **Text, Tasten und Einfügen**: **Textgröße**, **Rücktaste sendet** (Ctrl+H für ein Gerät, bei dem die Rücktaste ^? schreibt), **Pause nach jeder eingefügten Zeile (Millisekunden)** für ein langsames Gerät und **Tab-Titel**: ob der Server ihn ändern darf.
- **Dateien**: **Auf dem Server in diesem Ordner öffnen** und **Dem Ordner des Terminals folgen**: ob der Dateibrowser dorthin geht, wohin das Terminal geht.
- **Notizen und Farbe**: eine **Tab-Farbe** und Ihre eigenen **Notizen**.

Lassen Sie eines davon offen, sagt das Feld, was gilt und woher es kommt, etwa **Produktion: 14** für eine Gruppe oder **Einstellungen: 13**. Ein Feld, über das Ihre Organisation entscheidet, ist ausgegraut.

**Post-Quanten-Schlüsselaustausch** unter **SSH** schützt, was jetzt gesendet wird, davor, dass ein künftiger Quantencomputer es liest. Schalten Sie ihn nur für einen Server aus, der sich damit nicht verbinden kann.

Shellglow zeigt jedes Terminal als UTF-8 an. Ein Host, der mit einem anderen Zeichensatz importiert wurde, sagt das unter **Text, Tasten und Einfügen**.

Wählen Sie **Speichern** oder drücken Sie in einem Feld die **Eingabetaste**. **Abbrechen** oder **Esc** schließt den Editor ohne zu speichern, und **Entfernen** löscht den Host.

Offene Terminals des Hosts übernehmen geänderte Farben, Textgröße und Hervorhebung sofort, außer Sie haben für die Sitzung ein eigenes Hervorhebungsprofil gewählt. Bei einer Gruppe gilt das für die Hosts, die sie von ihr übernehmen. Was Verbindung und Anmeldung betrifft, gilt ab der nächsten Verbindung.

**Serverlast anzeigen** blendet unter dem Terminal eine Leiste mit der Prozessor-, Arbeitsspeicher-, Festplatten- und Netzwerkauslastung des Servers ein.

Hosts, die Ihre Organisation verwaltet, erscheinen in einer eigenen Gruppe, **Von Ihrer Organisation verwaltet**, und können nicht geändert werden. Verwenden Sie **Duplizieren**, um eine eigene Kopie anzulegen.

@index: neuer Host; Host hinzufügen; Host bearbeiten; Host-Editor; Bezeichnung; Adresse; Port; Tags; Serverlast

## Verbindungsarten {#hosts-protocols}

Die Liste **Typ** im Host-Editor bietet diese Verbindungsarten an. Die Felder des Editors passen sich der jeweiligen Art an.

- **SSH**: ein sicheres Terminal. Das ist die übliche Wahl.
- **Mosh**: ein Terminal, das ein wechselndes oder lückenhaftes Netzwerk übersteht. Shellglow startet das auf Ihrem Computer installierte Mosh-Programm (unter Windows über WSL).
- **Telnet** und **Rlogin**: ältere, unverschlüsselte Terminals, die von manchen Netzwerkgeräten noch verwendet werden.
- Serieller Port: ein Gerät an einem COM-Port oder USB-Adapter, mit **Serieller Port**, **Geschwindigkeit**, **Datenbits**, **Parität**, **Stoppbits** und **Flusssteuerung**. Lassen Sie den Port auf **Beim Start auswählen**, um ihn jedes Mal zu wählen.
- Lokale Shell: ein Terminal auf diesem Computer. **Programm** ist die Shell, die ausgeführt wird (leer für die **Standard-Shell**).
- **WSL**: eine in Windows installierte Linux-Distribution, ausgewählt unter **Distribution**.
- **SFTP**, **FTP** und **S3**: Dateispeicher, geöffnet auf der Seite [Dateien](#files). FTP hat eine Auswahl **Verschlüsselung**; S3 hat **Zugriffsschlüssel**, **Geheimer Schlüssel**, **Region** und **Bucket**. Ein Server, dessen Adresse mit http:// beginnt, ist nicht verschlüsselt.
- **WebDAV**: Dateispeicher auf Servern wie Nextcloud, ownCloud und vielen NAS-Geräten, geöffnet auf der Seite [Dateien](#files). **Ordneradresse** ist die ganze Adresse des Ordners, der geöffnet wird, zum Beispiel https://cloud.example.com/remote.php/dav/files/ich. Lassen Sie **Benutzername** leer, wenn der Server keinen verlangt. Dateien über 16 MB können nicht an einen Server gesendet werden, der die Größe einer Datei vorher braucht.
- **Azure Blob Storage**: der Dateispeicher von Microsoft, geöffnet auf der Seite [Dateien](#files). Geben Sie den Namen des Kontos bei **Speicherkonto** ein, wählen Sie bei **Anmelden mit** **Kontoschlüssel** oder **SAS-Token** und fügen Sie den Schlüssel oder das Token ein. Container erscheinen als Ordner; füllen Sie **Container** aus, wenn der Schlüssel oder das Token nur einen verwenden darf. Lassen Sie **Server (leer für Azure)** leer, oder geben Sie eine andere Adresse an, etwa http://127.0.0.1:10000/devstoreaccount1 für den Emulator Azurite.
- **Google Cloud Storage**: der Dateispeicher von Google, geöffnet auf der Seite [Dateien](#files). Wählen Sie bei **Anmelden mit** **HMAC-Schlüssel** und geben Sie **Zugriffsschlüssel** und **Geheimer Schlüssel** an, oder wählen Sie **Dienstkontoschlüssel** und fügen Sie die ganze JSON-Datei ein, die Google für das Dienstkonto gegeben hat. Buckets erscheinen als Ordner; füllen Sie **Bucket** aus, wenn der Schlüssel nur einen verwenden darf. Lassen Sie **Server (leer für Google)** leer.
- **VNC** und **RDP**: der Bildschirm eines anderen Computers, in einem Tab oder einem Bereich neben Ihren Terminals. Siehe [Remotedesktops](#hosts-desktops).
- **XDMCP**: ein entfernter X-Desktop, geöffnet mit einem auf Ihrem Computer installierten X-Server.
- Webseite, sowie Datei, Ordner oder Link: geöffnet mit Ihrem Browser oder dem Programm, das Ihr System dafür verwendet.

Ihre Organisation kann einige davon ausschalten. Beim Verbinden heißt es dann, dass dies nicht erlaubt ist.

@index: Protokolle; Verbindungsarten; SSH; Telnet; serieller Port; Mosh; WSL; RDP; VNC; SFTP; FTP; S3; WebDAV; Nextcloud; Azure; Azure Blob Storage; Google Cloud Storage; GCS; Remotedesktop

## Remotedesktops {#hosts-desktops}

Ein Host vom Typ **RDP** (ein Windows-Remotedesktop) oder **VNC** öffnet sich in einem Tab, wie ein Terminal. Sie können ihn teilen, neben ein Terminal ziehen, in ein eigenes Fenster verschieben und in einem Arbeitsbereich speichern. Was Sie tippen, wird nie an mehrere Remotedesktops gleichzeitig gesendet. **Skalierung** und **Zwischenablage**, in der Werkzeugleiste gewählt, werden beim Host gespeichert: Der Host-Editor zeigt sie und kann sie ändern, und eine neue Verbindung verwendet, was der Host dann vorgibt.

#### Die Symbolleiste

Die Leiste über dem Bild sagt, wie die Verbindung geschützt ist, und enthält ihre Werkzeuge:

- **Über diese Verbindung**: das Protokoll, wie sie verschlüsselt ist, ob Sie sich angemeldet haben, bevor der entfernte Computer etwas angezeigt hat (Authentifizierung auf Netzwerkebene), und der Fingerabdruck des Zertifikats.
- **Tasten an den entfernten Computer senden** und **Tastatur zurückgeben**: Solange der entfernte Computer die Tastatur hat, sagt die Leiste das, und Shellglows eigene Tastenkürzel werden dort getippt, statt hier zu wirken. **Strg+Alt+Pos1** gibt die Tastatur immer zurück.
- **Sondertasten senden**: Strg+Alt+Entf, die Windows-Taste, Alt+Tab und andere, die Ihr eigener Computer für sich behält. **Windows-Taste für diesen Computer behalten** steht im selben Menü.
- **Zwischenablage**: ob kopierter Text zum entfernten Computer gehen, von ihm kommen, beides oder keines von beiden darf. Am Anfang keines von beiden. Nur Text wird geteilt, niemals Dateien oder Bilder.
- **Nur ansehen: nichts senden**: Es wird keine Taste, kein Klick und kein Text aus der Zwischenablage gesendet.
- **An den Bereich anpassen**, **Tatsächliche Größe** und **Skalierung und Auflösung** für Zoom, Strecken und eine feste Größe des entfernten Bildschirms. Eine andere Größe des entfernten Bildschirms verbindet erneut.
- **Vollbild** (**Strg+Alt+Eingabe**): Bewegen Sie den Zeiger an den oberen Rand, um die Symbolleiste zurückzuholen.
- **Erneut verbinden**, **Trennen** und **Einstellungen dieses Desktops**.

#### Tippen

Über RDP wird das, was Sie tippen, als Zeichen gesendet, egal welche Tastatur Sie verwenden. Manche Server, etwa xrdp unter Linux, können nur tippen, was eine US-Tastatur hat: Ein Zeichen wie ß, ü oder € kommt dort nicht an. Ein Akzent allein, etwa ^ oder ´ auf einer Taste, die auf den nächsten Buchstaben wartet, kommt auf keinem Server an. Kopieren Sie solche Zeichen und fügen Sie sie ein; die **Zwischenablage** muss dafür Text zum entfernten Computer gehen lassen. Lassen Sie das Tastaturlayout in einer solchen Sitzung auf US: Mit einem anderen kommen andere Zeichen an.

#### Zertifikate und Verschlüsselung

Wenn Sie sich zum ersten Mal mit einem RDP-Server verbinden, dessen Zertifikat Ihr Computer noch nicht als vertrauenswürdig kennt, zeigt Shellglow den Fingerabdruck des Zertifikats und fragt, bevor es sich anmeldet. Ändert sich dieses Zertifikat später, warnt Shellglow, bevor irgendetwas gesendet wird, wie bei einem geänderten SSH-Schlüssel. Akzeptieren Sie es nur, wenn Sie wissen, warum es sich geändert hat.

Eine VNC-Verbindung ist **Verschlüsselt**, **Durch einen SSH-Tunnel** oder **Nicht verschlüsselt**, und die Symbolleiste sagt immer, was davon zutrifft. Bevor ein unverschlüsselter Bildschirm gezeigt wird, fragt Shellglow. Die Anmeldung ist dann schon geschehen: Verlangt der Server ein Passwort, könnte jemand im Netzwerk es herausfinden. Verwenden Sie dieses Passwort nirgendwo sonst. Um ihn zu schützen, geben Sie dem Host einen Jump-Host (siehe [Jump-Hosts und Proxys](#hosts-jump)).

Wenn Shellglow sich sperrt, bleiben Remotedesktops verbunden, aber nichts von ihnen wird gezeigt und nichts an sie gesendet, bis Sie zurück sind.

#### Im Host-Editor

- **Öffnen in**: **Wie in den Einstellungen**, **Einem Shellglow-Tab** oder **Dem Programm des Systems** (Remotedesktopverbindung oder FreeRDP für RDP, ein VNC-Viewer für VNC).
- **Größe des entfernten Bildschirms**: leer, um dem Bereich zu folgen, oder eine Größe wie 1920x1080.
- Für RDP: **Domain**, **Farben** und **Qualität**. Für VNC: **Farben** und **Kodierung**.
- **Alle Monitore dieses Computers verwenden**: für RDP im Programm des Systems.

Dieselben Entscheidungen für alle Hosts stehen in den Einstellungen unter **Remotedesktops**.

#### Was das Programm des Systems braucht

Shellglows eigener RDP-Client meldet sich mit einem Namen und einem Passwort an. Er geht nicht über ein Remotedesktop-Gateway, meldet sich nicht mit dem Windows-Konto an, das Sie gerade verwenden, erstreckt sich nicht über mehrere Monitore und teilt keine Laufwerke, Drucker, Smartcards, Ton oder Dateien. Wählen Sie dafür **Dem Programm des Systems**. Ihre Organisation kann entscheiden, welches von beiden verwendet werden darf und was die Zwischenablage tun darf.

@index: Remotedesktop; RDP; VNC; Vollbild; Strg+Alt+Entf; Zwischenablage; Zertifikat; Fingerabdruck; nur ansehen; Skalierung; Auflösung; NLA; Remotedesktop-Gateway; Sondertasten; Tastaturlayout; xrdp

## Gruppen {#hosts-groups}

Gruppen halten Ihre Liste übersichtlich und ersparen es Ihnen, dieselben Einstellungen immer wieder einzugeben.

Wählen Sie **Neue Gruppe**, um eine anzulegen. Eine Gruppe hat einen **Name** und kann in einer anderen Gruppe liegen: Wählen Sie diese unter **Gruppe**. Klicken Sie auf eine Gruppe, um sie zu öffnen; der Pfad oben in der Liste (etwa **Alle Hosts / Lab / Switches**) führt Sie wieder nach oben.

Jede Gruppenkarte hat zwei Schaltflächen: **Alle verbinden**, die jeden Host der Gruppe öffnet, und **Gruppe bearbeiten**.

#### Einen Host in eine Gruppe legen

Ziehen Sie die Karte eines Hosts auf die Karte einer Gruppe: Die Gruppe leuchtet auf, und wenn Sie loslassen, ist der Host darin. Um einen Host herauszunehmen, öffnen Sie seine Gruppe und ziehen ihn auf einen Namen im Pfad oben: Auf **Shellglow** kommt er in keine Gruppe zurück, auf einen anderen Namen in diese Gruppe. Drücken Sie beim Ziehen Esc, um den Host dort zu lassen, wo er war. Eine Meldung sagt, wohin er gekommen ist, mit **Rückgängig**.

Mit der Tastatur öffnen Sie den Host mit **Bearbeiten** und wählen seine **Gruppe**.

#### Gruppierte ausblenden

Ganz oben zeigt die Liste jeden Host, auch gruppierte. In einer Gruppe zeigt sie die Hosts, die direkt in dieser Gruppe liegen, und eine Suche oder ein Tag dort sucht auch in den Gruppen darunter. Schalten Sie **Gruppierte ausblenden** ein, neben **Nicht erreichbare ausblenden**, und jeder Host erscheint nur in seiner eigenen Gruppe, auch beim Suchen: ganz oben nur Hosts ohne Gruppe. Shellglow merkt sich das.

#### Vererbte Einstellungen

Eine Gruppe hat die meisten Einstellungen, die ein Host hat: Benutzername, Passwort, Schlüssel, Anmeldung, Jump-Host, Proxy, Keep-Alive, SSH-Optionen, Farben und mehr. Was ein Host leer lässt, übernimmt er von seiner Gruppe. Lässt auch die Gruppe es leer, kommt es aus der Gruppe darüber, und so weiter. Die nächstgelegene Gruppe hat immer Vorrang.

Anmeldedaten gehören zusammen. Ein Host mit eigenem Passwort, Schlüssel oder gespeicherten Zugangsdaten übernimmt nichts davon von seinen Gruppen, sodass ein Passwort von einer Stelle nie mit einem Schlüssel von einer anderen gemischt wird.

Umgebungsvariablen werden zusammengeführt: Die eigenen des Hosts kommen zuerst, dann die, die seine Gruppen hinzufügen.

@index: Gruppen; Ordner; vererbte Einstellungen; Vererbung; Alle verbinden; verschachtelte Gruppen; Drag and Drop; ziehen; in Gruppe verschieben; Gruppierte ausblenden

## Anmelden {#hosts-sign-in}

Shellglow kann Sie auf mehrere Arten bei einem Host anmelden. Es versucht, womit der Host eingerichtet ist, und fragt Sie, wenn es mehr braucht.

- **Passwort**: Geben Sie es im Host-Editor ein, um es im verschlüsselten Tresor zu speichern (das Feld zeigt dann **Im Tresor gespeichert**). Lassen Sie es leer, zeigt es **Jedes Mal fragen**. Das Passwortfeld erscheint erst, wenn Sie [einen Tresor](#vault) haben.
- **Schlüssel**: ein SSH-Schlüssel, ausgewählt unter **Schlüssel** (siehe [Schlüssel an einem Host](#hosts-keys)).
- **SSH-Agent**: Schalten Sie **SSH-Agent verwenden** ein, um die Schlüssel zu nutzen, die der SSH-Agent Ihres Systems hält. **Agent weiterleiten** lässt den Server diese Schlüssel verwenden, solange Sie verbunden sind; schalten Sie es nur für Server ein, denen Sie vertrauen.
- Shellglow liest bei jeder Verbindung die erste **CertificateFile**. Das Zertifikat muss zum privaten Schlüssel passen. Zertifikate vom SSH-Agenten funktionieren ebenfalls.
- **Anmeldung**: gespeicherte Zugangsdaten aus Benutzername und Passwort, die Sie für viele Hosts gemeinsam nutzen können, angelegt auf der Seite **Schlüssel** unter **Schlüssel und Zugangsdaten**.

#### Wenn Shellglow fragt

Hat ein Host keinen Benutzernamen oder kein Passwort, fragt Shellglow **Bei … anmelden** mit dem Host, mit Feldern für Benutzername und Passwort. Lassen Sie das Passwort leer, um sich mit einem Schlüssel anzumelden. Ist das Passwort falsch, heißt es **Das hat nicht funktioniert. Prüfen Sie Benutzername und Passwort.** und fragt erneut.

Schalten Sie **Diese Anmeldung merken** ein, um das Eingegebene für das nächste Mal zu behalten: Das Passwort kommt in den Tresor. Bei einer Schnellverbindung wird der Host außerdem in Ihre Liste gespeichert.

Ein Schlüssel, der durch eine Passphrase geschützt ist, fragt **Passphrase für den Schlüssel**, gefolgt von seinem Namen.

@index: anmelden; Anmeldung; Login; Passwort; Jedes Mal fragen; Diese Anmeldung merken; SSH-Agent; Zertifikat; Passphrase; Authentifizierung

### Schlüssel an einem Host {#hosts-keys}

Ein SSH-Schlüssel meldet Sie ohne Passwort an und ist sicherer als eines.

Wählen Sie im Host-Editor unter **Schlüssel** einen Schlüssel. Die Liste enthält die Schlüssel der Seite **Schlüssel**, wo Sie einen neuen Schlüssel erzeugen, einen vorhandenen importieren und seinen öffentlichen Teil auf einen Server bringen können (siehe [Schlüssel](#keys)).

Hat der Schlüssel eine Passphrase, fragt Shellglow danach, wenn sie gebraucht wird.

**Anmeldung**, neben **Schlüssel**, wählt stattdessen gespeicherte Zugangsdaten: einen Benutzernamen mit einem Passwort (oder einer Referenz im Passwort-Manager), den sich mehrere Hosts teilen. Legen Sie solche auf der Seite **Schlüssel** mit **Neue Zugangsdaten** an.

Wie andere Einstellungen kann ein Schlüssel an einer Gruppe festgelegt und an jeden Host darin vererbt werden (siehe [Gruppen](#hosts-groups)).

@index: Schlüssel; SSH-Schlüssel; Schlüssel an einem Host; gespeicherte Zugangsdaten; Neue Zugangsdaten

### Logins aus Passwort-Managern {#hosts-managers}

Wenn Sie in Shellglow einen Passwort-Manager verbunden haben (Passbolt, Bitwarden, 1Password oder Proton Pass, siehe [Passwort-Manager](#managers)), kann Shellglow Sie mit den dort gespeicherten Logins bei Ihren Hosts anmelden.

#### Beim Verbinden

Fragt eine Verbindung, als wer Sie sich anmelden, sucht Shellglow in Ihren Passwort-Managern nach Logins, deren Webadresse zur Adresse des Hosts passt. Nennt die Adresse eines Logins einen Port, muss es der Port sein, über den der Host erreicht wird. Sie werden als Schaltflächen angezeigt, etwa **Von Passbolt: web-01 (deploy)**. Wählen Sie eine, um sich damit anzumelden: Das Passwort wird gelesen und verwendet, ohne je angezeigt zu werden. Oder geben Sie Benutzername und Passwort selbst ein, unter **Oder geben Sie sie ein:**.

Schalten Sie **Diesen Host mit dem gewählten Login verknüpfen** ein, und beim nächsten Mal meldet sich der Host von selbst damit an. Gespeichert wird nur, wo das Passwort liegt, nie das Passwort selbst.

#### Im Host-Editor

Ein Host ohne Passwort bietet **Login aus einem Passwort-Manager verwenden** an. Es listet die Logins für die Adresse des Hosts, und **Alle Logins nach Namen durchsuchen** findet jedes andere. Wenn Sie eines wählen, wird die Referenz ausgefüllt (und der Benutzername, falls er leer war). Sie können eine Referenz auch selbst eingeben, unter **Weg zum Host** in **Referenz im Passwort-Manager**, zum Beispiel **op://vault/item/password**.

Proton Pass kann seine Logins nicht auflisten und wird daher nur per Referenz verwendet. Shellglow bietet nur Logins aus den Passwort-Managern an, die Ihre Organisation erlaubt.

@index: Passwort-Manager; Passbolt; Bitwarden; 1Password; Proton Pass; Logins; Referenz im Passwort-Manager; Login verknüpfen

## Jump-Hosts und Proxys {#hosts-jump}

Manche Server sind nur über einen anderen Server oder über einen Proxy erreichbar. Das richten Sie im Host-Editor unter **Weg zum Host** ein.

#### Jump-Hosts

Wählen Sie unter **Über** einen anderen SSH-Host aus Ihrer Liste. Shellglow verbindet sich zuerst mit diesem Host und erreicht diesen hier durch ihn. Auf Ihrem Computer wird nichts zusätzlich geöffnet: Der Zwischenschritt bleibt innerhalb der Verbindung. Shellglow lehnt eine Kette von Jump-Hosts ab, die auf sich selbst zurückführt.

Um über mehrere Hosts nacheinander zu gehen, geben Sie sie in der Schnellverbindung mit **-J** ein, zum Beispiel **ssh -J gate1,gate2 anna@inner**, oder importieren Sie sie aus einer SSH-Konfigurationsdatei.

#### Proxys

Wählen Sie unter **Proxy** **SOCKS5**, **HTTP** oder **Befehl**:

- für SOCKS5 und HTTP geben Sie die **Proxy-Adresse** und ihren **Port** an, dazu **Benutzername für den Proxy** und **Passwort für den Proxy**, falls er sie verlangt. Das Passwort liegt im Tresor, nur für diese Adresse: Ändern Sie Adresse oder Port, vergisst Shellglow es;
- für **Befehl** geben Sie das auszuführende Programm ein und verwenden **%host**, **%port** und **%user** dort, wo die Angaben des Hosts hingehören.

#### Die Leitung offen halten

**Keep-Alive alle (Sekunden)** sendet ab und zu eine kleine Nachricht, damit Router eine ruhige Verbindung nicht trennen. Standard ist alle 60 Sekunden; 0 schaltet es aus.

@index: Jump-Host; Sprunghost; Bastion; ProxyJump; Proxy; SOCKS5; HTTP-Proxy; Proxy-Befehl; Keep-Alive

## Suche, Tags und Favoriten {#hosts-search}

#### Suchen

Tippen Sie in das Feld oben auf der Seite **Hosts**, und die Liste schrumpft, während Sie tippen. Die Suche betrachtet Bezeichnung, Adresse, Benutzername, Tags, Notizen und Typ jedes Hosts, in jeder Gruppe unterhalb der, in der Sie sich befinden. Mehrere Wörter müssen alle passen.

Passt nichts, zeigt die Seite **Nichts gefunden**, und die **Eingabetaste** verbindet mit dem Eingegebenen als Adresse.

#### Tags

Geben Sie einem Host im Host-Editor Tags, durch Kommas getrennt. Jedes verwendete Tag erscheint oben in der Liste als Schaltfläche. Klicken Sie auf ein Tag, um nur Hosts mit diesem Tag zu zeigen; klicken Sie auf mehrere, um Hosts zu zeigen, die alle davon haben. Klicken Sie erneut, um ein Tag auszuschalten.

#### Favoriten und Sortierung

Wählen Sie im Menü eines Hosts **Favorit**, um ihn mit einem Stern zu markieren. Ist die Liste **Nach Name** sortiert, kommen Favoriten zuerst.

Die Sortierung bietet außerdem **Nach letzter Nutzung** und **Nach Adresse**, das Adressen in ihre natürliche Reihenfolge bringt (10.0.0.9 vor 10.0.0.10).

@index: Suche; Host suchen; Host finden; Tags; Filter; Favoriten; Stern; Sortierung

## Verlauf der Sitzungen {#hosts-history}

Unten auf der Seite **Hosts** listet **Verlauf** die Sitzungen, die Sie kürzlich geöffnet haben, auch Schnellverbindungen, die Sie nie gespeichert haben. Klicken Sie auf eine, um sie erneut zu öffnen. Remote-Desktops, mit denen Sie verbunden waren, stehen ebenfalls hier, unter dem aktuellen Namen ihres Hosts. Einer, dessen Host gelöscht wurde, lässt sich von hier nicht öffnen.

Ein Rechtsklick auf einen Eintrag bietet **Verbinden** und **Aus dem Verlauf entfernen**. **Verlauf löschen** leert die ganze Liste und vergisst auch die Befehle, die Sie getippt haben.

#### Eine Schnellverbindung behalten

Eine Schnellverbindung lässt sich als Host speichern, solange sie offen ist: Klicken Sie mit der rechten Maustaste auf ihren Tab und wählen Sie **Sitzung speichern**. Haben Sie den Tab umbenannt, speichert **Diesen Namen speichern** den Host unter dem neuen Namen. Shellglow meldet dann, dass der Host nun bei Ihren Hosts ist.

#### Befehle, die Sie getippt haben

Shellglow merkt sich auch die Befehle, die Sie tippen, um sie vorschlagen zu können: Drücken Sie in einem Terminal **Strg+Leertaste** für eine Liste, dann die Pfeiltasten und die **Eingabetaste**. Passwörter und andere Geheimnisse werden in diesem Verlauf nie gespeichert. Er enthält die 5.000 neuesten Befehle; **Verlauf löschen**, hier oder unter **Einstellungen** › **Verlauf**, vergisst sie alle.

Ihre Organisation kann den Verlauf ausschalten. Dann erscheint der Abschnitt **Verlauf** nicht.

@index: Verlauf; letzte Sitzungen; Verlauf löschen; Sitzung speichern; Befehlsvorschläge; Strg+Leertaste

## Nicht erreichbare Hosts {#hosts-offline}

Shellglow prüft ab und zu, ob jeder gespeicherte Host antwortet, und graut das Symbol eines Hosts aus, der es nicht tut. Zeigen Sie auf ein ausgegrautes Symbol, um zu sehen, was die letzte Prüfung ergab und wann; ein Bildschirmleser sagt es zusammen mit dem Host an.

Eine Prüfung öffnet eine Verbindung zum Port des Hosts, demselben Port, den eine Sitzung verwenden würde, und schließt sie sofort wieder: Es wird nichts gesendet, und niemand meldet sich an. Eine Sitzung, die sich verbindet, zählt ebenfalls als Antwort, und eine, die scheitert oder abbricht, wird sofort erneut geprüft.

Damit ein Host nicht zwischen beiden Zuständen hin und her springt, gilt er erst als nicht erreichbar, wenn drei Prüfungen nacheinander über mindestens eine Minute gescheitert sind. Eine Antwort genügt, um ihn wieder als erreichbar zu zeigen. Bis ein Host geprüft wurde, wird nichts angezeigt. Eine Prüfung, die nichts über den Host aussagt, etwa weil dieser Computer kein Netzwerk oder keinen Weg nach draußen hat, oder weil ein Name von der vorigen Prüfung noch aufgelöst wird, ändert nichts.

Hosts, die antworten, werden alle zwei Minuten geprüft. Nicht erreichbare Hosts werden immer seltener geprüft, bis hin zu alle zehn Minuten. Es laufen nur wenige Prüfungen gleichzeitig, und solange Shellglow gesperrt ist, wird nichts geprüft.

Einige Hosts werden nie über das Netzwerk geprüft: serielle Ports, die Shells und WSL dieses Computers, Dateien und Webseiten, S3-, WebDAV-, Azure- und Google-Speicher, XDMCP sowie Hosts, die über einen Jump-Host oder einen Proxy erreicht werden. Die Shells und WSL-Systeme dieses Computers werden als erreichbar angezeigt, wenn ihr Programm gefunden wird (PowerShell, Eingabeaufforderung und Git Bash unter **Dieser Computer** sind es immer), und mit **Auf diesem Computer nicht gefunden** ausgegraut, wenn nicht.

**Nicht erreichbare ausblenden**, neben der Sortierung, lässt nicht erreichbare Hosts aus der Liste weg. Shellglow merkt sich das. Sind alle Hosts ausgeblendet, sagt die Seite das, mit **Nicht erreichbare Hosts anzeigen**.

Um die Prüfungen zu beenden, schalten Sie in den [Einstellungen](#settings) unter **Hosts** die Option **Anzeigen, welche Hosts nicht erreichbar sind** aus. Ihre Organisation kann sie ebenfalls ausschalten.

@index: nicht erreichbar; offline; erreichbar; online; Erreichbarkeit; ausgegraut; Nicht erreichbare ausblenden; roter Punkt; Hoststatus

## Importieren und exportieren {#hosts-import}

#### Importieren

Wählen Sie in **Einstellungen** › **Hosts** **Hosts importieren** › **Importieren**, oder **Importieren** auf der Seite **Hosts**, solange sie noch leer ist. Shellglow fragt **Wo sind Ihre Hosts bisher?** und listet die Quellen, die es lesen kann:

- **OpenSSH**: die Datei „config“ in Ihrem .ssh-Ordner;
- **PuTTY**: **Von diesem Computer lesen** oder eine .reg-Datei, die auf einem anderen Computer exportiert wurde;
- **SecureCRT**, **mRemoteNG** und **SuperPuTTY**: eine aus diesen Programmen exportierte .xml-Datei (Shellglow erklärt Ihnen, wie);
- **Ein anderes Programm oder eine Tabelle**: eine CSV-Datei. Kann Ihr Programm nicht exportieren, wählen Sie **Leere Tabelle speichern**, füllen Sie eine Zeile pro Host aus und wählen Sie die Datei dann hier;
- **Ein anderes Shellglow**: eine mit **Exportieren** erstellte Datei.

Shellglow liest die Datei und zeigt **Das wurde gefunden**, bevor etwas hinzugefügt wird. Hosts, die Sie bereits haben, werden als bereits vorhanden markiert oder als solche, die Angaben hinzugewinnen. Wählen Sie **Importieren**, um sie hinzuzufügen.

Geht aus der Datei nicht hervor, in welcher Spalte die Adresse steht, fragt Shellglow **Was steht in jeder Spalte?** und zeigt zu jeder Spalte ein Beispiel. Geben Sie an, welche die **Adresse** ist, und wählen Sie, was die anderen enthalten, oder lassen Sie sie weg. Schalten Sie **Die erste Zeile benennt die Spalten** aus, wenn schon die erste Zeile ein Host ist. Bei anderen Tabellen kommen Sie mit **Spalten ändern** dorthin. Eine Zeile, die sich nicht verwenden lässt, etwa weil ihr Port keine Zahl ist, wird weggelassen, und Shellglow sagt, welche.

**Passwörter werden nie importiert.** Sie geben sie beim ersten Verbinden ein.

**Von diesem Computer lesen** liest auch die Dateien, die Ihre OpenSSH-Konfiguration aus Ihrem .ssh-Ordner und dem SSH-Ordner des Systems einbindet. Wählen Sie stattdessen eine Konfigurationsdatei, werden die eingebundenen Dateien genannt, aber nicht gelesen. Beim Lesen wird nichts daraus ausgeführt. Startet ein Host beim Verbinden ein Programm auf diesem Computer (ProxyCommand), wird der Befehl vor dem Importieren angezeigt. Ihre Organisation kann solche Programme verhindern. Shellglow ändert Ihre SSH-Dateien nie.

Wählen Sie zum Aktualisieren **OpenSSH** und erneut dieselbe Datei. Sie können nach jedem Alias suchen. **Wirksame OpenSSH-Einstellungen** zeigt die Herkunft der Werte. Prüfen Sie Adresse, Port, Benutzer und Keepalive-Intervall und übernehmen Sie die Änderungen gemeinsam oder brechen Sie ab. Entfernte Hosts, lokale Namen, Notizen, Anmeldedaten und Zwischenstationen bleiben gespeichert. Stellen Sie fehlende Dateien am angegebenen Pfad wieder her oder wählen Sie im Hosteditor einen anderen Schlüssel. Shellglow überspringt fehlende Schlüssel und versucht andere erlaubte Anmeldeverfahren.

#### Exportieren

Wählen Sie in **Einstellungen** › **Hosts** **Hosts exportieren** › **Exportieren**, um Ihre Hosts und Gruppen in einer Datei zu speichern, um sie auf einen anderen Computer zu bringen oder weiterzugeben. Die Datei enthält keine Passwörter und keine Verweise darauf, wo Sie sie aufbewahren.

@index: Importieren; Exportieren; Import; Export; OpenSSH-Konfiguration; PuTTY; SecureCRT; mRemoteNG; CSV; Spalten einer Tabelle; Hosts auf einen anderen Computer übertragen
