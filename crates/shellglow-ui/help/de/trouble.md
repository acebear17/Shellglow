# Fehlerbehebung {#trouble}

Wenn etwas schiefgeht, sagt Shellglow es in einfachen Worten: im Terminalbereich einer Verbindung oder in einer kurzen Meldung unten im Fenster. Die ersten Worte sagen, um welche Art von Problem es sich handelt; was folgt, stammt von der Verbindung selbst und sagt genau, was passiert ist. Dieser zweite Teil kann auf Englisch sein.

Die Seiten dieses Kapitels erklären die Meldungen, die Sie am ehesten sehen, und was Sie versuchen können:

- [Verbindungsfehler](#trouble-connect): Die Verbindung wurde nicht geöffnet.
- [Wenn eine Sitzung endet](#trouble-ended): Sie war offen und wurde dann geschlossen.
- [Der Schlüssel des Servers hat sich geändert](#trouble-host-key).
- [Die Anmeldung schlägt immer wieder fehl](#trouble-sign-in).
- [Dateien und Übertragungen](#trouble-files).
- [Ein Weiterleitungsport ist belegt](#trouble-port).
- [Shellglow wurde unerwartet beendet](#trouble-crash).
- [Linux: Der Tresor braucht einen Schlüsselbund](#trouble-keyring).
- [Shellglow über die Befehlszeile starten](#trouble-command-line).
- [Wo Shellglow Ihre Daten aufbewahrt](#trouble-data).

Wenn Ihre Organisation Support bietet, stehen die Kontaktdaten unter **Einstellungen**, **Über** (siehe [Über](#settings-about)).

@index: Fehlerbehebung; Probleme; Fehler; Fehlermeldungen; Support; Helpdesk

## Verbindungsfehler {#trouble-connect}

Eine Verbindung, die sich nicht öffnen lässt, zeigt eine Meldung, die mit einer der folgenden beginnt:

- **Verbindung nicht möglich.** Der Server war nicht erreichbar, oder die Verbindung brach ab, während sie aufgebaut wurde.
- **Anmeldung fehlgeschlagen.** Der Server wurde erreicht, hat aber nicht akzeptiert, wer Sie sind. Siehe [Die Anmeldung schlägt immer wieder fehl](#trouble-sign-in).
- **Der Identität des Servers wird nicht vertraut:** Der Schlüssel des Servers wurde nicht akzeptiert. Siehe [Der Schlüssel des Servers hat sich geändert](#trouble-host-key).
- **Nicht erlaubt.** Eine Regel verhindert es: oft eine Ihrer Organisation.
- **Das hat nicht funktioniert.** Alles andere; der Rest der Meldung sagt, was.

#### Häufige Angaben und was Sie versuchen können

- "did not answer on port ... It may be off, or you may need to turn on a VPN": Innerhalb von 15 Sekunden hat nichts geantwortet. Prüfen Sie Adresse und Port im Host, ob der Server eingeschaltet ist und ob Sie ein VPN brauchen.
- Eine Systemmeldung nach Host und Port, etwa eine abgelehnte Verbindung oder ein unbekannter Name: Prüfen Sie die Schreibweise der Adresse und ob auf diesem Port ein SSH-Server läuft.
- "the server closed the connection. It may be restarting, or refusing this computer after several failed sign-ins": Warten Sie etwas und versuchen Sie es erneut; wenn es immer wieder passiert, fragen Sie den Administrator des Servers.
- "took too long to sign in": Der Server oder das Netzwerk ist sehr langsam. Versuchen Sie es erneut.
- "this computer and the server have no ... in common": Der Server spricht nur alte Algorithmen. Wenn Sie ihm vertrauen, öffnen Sie den Editor des Hosts und schalten Sie **Alte Algorithmen erlauben** ein (nur für alte Geräte: Sie sind schwach). Wenn Ihre Organisation sie nicht erlaubt, nennt die Meldung die Einstellung, die sie einschränkt.
- "the SOCKS proxy ...", "the proxy answered ...", "the proxy command didn't start": Das Problem liegt beim Proxy des Hosts. Prüfen Sie seine Adresse, seinen Port und seine Anmeldung.
- "... through (ein Jump-Host) ...": Der Jump-Host wurde erreicht, konnte aber den nächsten Host nicht erreichen.
- "no X server is running": Beim Host ist X11-Weiterleitung eingeschaltet, aber auf diesem Computer läuft kein X-Server. Starten Sie einen, oder schalten Sie die X11-Weiterleitung für den Host aus.
- Die nicht vertrauenswürdige Weiterleitung konnte nicht eingerichtet werden oder braucht xauth oder einen X-Server: Es wurde nichts weitergeleitet. Installieren Sie xauth, verwenden Sie einen X-Server mit der Erweiterung SECURITY, oder schalten Sie **Nicht vertrauenswürdige X11-Weiterleitung** für den Host aus, wenn Sie dem Server Bildschirm und Tastatur anvertrauen. Ein einzelnes X11-Programm kann auch für sich abgewiesen werden (es konnte kein Cookie erzeugt werden, oder der X-Server ist verschwunden): Es öffnet sich nicht, bereits verbundene Programme laufen weiter, solange der X-Server noch läuft.

Eine Verbindung, die funktioniert hat und später abgebrochen ist, ist etwas anderes: Siehe [Wenn eine Sitzung endet](#trouble-ended).

@index: Verbindung nicht möglich; Verbindung abgelehnt; Zeitüberschreitung; Timeout; VPN; Proxy; Jump-Host; alte Algorithmen; kein gemeinsamer Algorithmus

## Wenn eine Sitzung endet {#trouble-ended}

Wenn eine Sitzung geschlossen wird, sagt ihr Bereich, warum, und der Bereich eines Hosts hat eine Schaltfläche **Erneut verbinden**. Die **Eingabetaste** im Bereich bewirkt dasselbe.

- **Abgemeldet: Die Shell auf dem Server wurde beendet.** Sie haben exit oder logout eingegeben, oder der Befehl ist fertig. Es ist alles in Ordnung.
- **Die Shell auf dem Server wurde mit Code (eine Zahl) beendet.** Die Shell oder der Befehl endete mit einem Fehlercode.
- **Der Server hat die Shell gestoppt (Signal ...).** Der Server hat sie gestoppt, zum Beispiel weil der Prozess beendet wurde.
- **Der Server hat die Verbindung geschlossen.** Der Server hat die ganze Verbindung beendet, ohne zu sagen, warum: Vielleicht startet er neu.
- **Der Server hat die Verbindung geschlossen mit der Meldung: ...** Dasselbe, mit dem Grund, den der Server selbst nennt.
- **Der Server hat diese Sitzung geschlossen.** Der Server hat dieses Terminal geschlossen, aber nicht die Verbindung.
- **Der Server antwortet nicht mehr, daher ist die Verbindung abgelaufen.** Mehrere Keep-alive-Prüfungen blieben unbeantwortet: Das Netzwerk oder der Server ist hängen geblieben.
- **Die Verbindung ist abgebrochen: Das Netzwerk oder der Server ist weg.** Das Netzwerk ist ausgefallen, oder der Server ist heruntergefahren.
- **Das Programm wurde beendet.** Ein Terminal auf diesem Computer ist fertig.
- **Sitzung beendet:** gefolgt von einem anderen Grund.

#### Selbstständig neu verbinden

Wenn eine funktionierende Verbindung abbricht (statt dass die Shell auf dem Server endet) und **Automatisch neu verbinden** eingeschaltet ist, zeigt der Bereich **Verbindung verloren. Neuer Versuch in (Sekunden) s** und versucht es erneut. Die Wartezeit verdoppelt sich nach jedem fehlgeschlagenen Versuch, bis zu **Längste Wartezeit zwischen Verbindungsversuchen (Sekunden)**. Siehe [SSH-Einstellungen](#settings-ssh). Wenn Sie den Tab schließen, enden die Versuche.

@index: Sitzung beendet; getrennt; Verbindung verloren; Verbindung abgelaufen; neu verbinden; erneut verbinden; Exit-Code; Rückgabewert

## Der Schlüssel des Servers hat sich geändert {#trouble-host-key}

Jeder SSH-Server hat einen Schlüssel, der beweist, dass er derselbe Server ist wie beim letzten Mal. Shellglow merkt sich den Schlüssel jedes Servers, dem Sie vertrauen, und prüft ihn bei jeder Verbindung.

Wenn Sie sich zum ersten Mal mit einem Server verbinden, fragt Shellglow **(Server) vertrauen?** und zeigt seinen Fingerabdruck. Vergleichen Sie ihn, wenn möglich, mit dem, den Ihnen der Administrator des Servers nennt.

Zeigt ein bekannter Server einen anderen Schlüssel, erscheint stattdessen eine Warnung: **Der Schlüssel von (Server) hat sich geändert**, mit "Jemand gibt sich vielleicht als dieser Server aus, oder er wurde neu installiert. Fahren Sie nur fort, wenn Sie den Grund kennen." Sie zeigt die Art des Schlüssels und den Fingerabdruck, wie er **Vorher** war und **Jetzt** ist. Sie können wählen:

- **Abbrechen**: nicht verbinden. Der Bereich zeigt dann **Der Identität des Servers wird nicht vertraut: its key has changed**, mit dem neuen Fingerabdruck.
- **Nur dieses Mal**: jetzt verbinden, ohne sich den neuen Schlüssel zu merken.
- **Vertrauen**: sich den neuen Schlüssel von nun an merken.

Vertrauen Sie einem geänderten Schlüssel nur, wenn Sie wissen, warum er sich geändert hat, zum Beispiel weil der Server neu installiert oder ersetzt wurde. Wenn Sie es nicht wissen, fragen Sie zuerst seinen Administrator.

Die Schlüssel, die Shellglow sich merkt, stehen unter **Bekannte Server** auf der Seite **Schlüssel**, wo **Vergessen** einen entfernt (siehe [Schlüssel](#keys)). Die Einstellung **Unbekannte Host-Schlüssel** legt fest, was mit noch nie gesehenen Servern geschieht; mit **Nur bekannte Server** wird ein neuer Server mit "its key is not known" abgelehnt. Ein geänderter Schlüssel wird nie ohne Nachfrage akzeptiert.

@index: Host-Schlüssel geändert; Serverschlüssel geändert; Fingerabdruck; bekannte Server; Server vertrauen; Man-in-the-Middle; Identität des Servers

## Die Anmeldung schlägt immer wieder fehl {#trouble-sign-in}

Wenn ein Server Sie nicht hineinlässt, nennt die Meldung den Server und den Benutzer und sagt dann, was nicht funktioniert hat und was zu tun ist, zum Beispiel "web1 hat die Anmeldung von admin nicht akzeptiert. Ihr SSH-Schlüssel hat nicht funktioniert, und der Server erlaubt keine Passwörter. Prüfen Sie den Benutzernamen, oder fügen Sie Ihren Schlüssel auf dem Server hinzu.":

- **Ihr SSH-Schlüssel**: der im Host gewählte Schlüssel. Haben Sie die Frage nach seiner Passphrase geschlossen, sagt die Meldung, dass er nicht versucht wurde.
- **Die Schlüssel in Ihrem SSH-Agenten**: die Schlüssel, die der SSH-Agent Ihres Systems bereithält.
- **Der Server erlaubt keine Passwörter**: Er nimmt nur Schlüssel an, deshalb hat Shellglow nicht nach einem Passwort gefragt.
- **Die Fragen des Servers**: was der Server gefragt hat, etwa nach einem Einmalcode.
- **Der Server hat einen Teil der Anmeldung akzeptiert, verlangt aber mehr**: Er will zwei Arten der Anmeldung, und Shellglow konnte die zweite nicht liefern.

Was Sie versuchen können:

- Prüfen Sie den Benutzernamen im Host. Wenn ein Passwort falsch ist, fragt Shellglow erneut mit "Das hat nicht funktioniert. Prüfen Sie Benutzername und Passwort."
- Prüfen Sie auf dem Server, ob das Konto SSH verwenden darf. Manche Systeme, etwa OPNsense, weisen ein Konto ohne Login-Shell oder außerhalb einer erlaubten Gruppe auch mit dem richtigen Schlüssel ab.
- Bei einem Schlüssel mit Passphrase bedeutet "the passphrase is wrong, or the key is damaged", dass die Passphrase ihn nicht geöffnet hat.
- Ein im Tresor gespeichertes oder aus einem Passwort-Manager gelesenes Passwort ist vielleicht veraltet: Ändern Sie es im Editor des Hosts.
- Server legen nach einigen fehlgeschlagenen Versuchen auf. Wenn Sie dann "the server closed the connection" sehen, warten Sie, bevor Sie es erneut versuchen.
- "(server) keeps asking": Der Server hat eine Frage nach der anderen gestellt, ohne zum Ende zu kommen; fragen Sie seinen Administrator.

Siehe [Einen Host hinzufügen und bearbeiten](#hosts-add) und [Schlüssel](#keys).

@index: Anmeldung fehlgeschlagen; Authentifizierung fehlgeschlagen; falsches Passwort; Passphrase; SSH-Schlüssel; Agent; Zugriff verweigert; permission denied

## Dateien und Übertragungen {#trouble-files}

Übertragungen erscheinen in der Liste unter dem Dateibrowser. Jede lässt sich mit **Pausieren** anhalten, mit **Fortsetzen** weiterführen, nach einem Fehler mit **Erneut versuchen** wiederholen und mit **Stoppen oder leeren** stoppen oder entfernen. **Erneut versuchen** behält die Dateien, die fertig waren, und setzt die halb kopierten fort.

Häufige Meldungen:

- **Nicht erlaubt. the server doesn't let you do that**: Ihr Benutzer hat dort auf dem Server keine Berechtigung. Wählen Sie einen anderen Ordner, oder fragen Sie den Administrator des Servers.
- **Das hat nicht funktioniert. not found: there is no such file or folder**: Es wurde inzwischen verschoben oder gelöscht. Klicken Sie auf Aktualisieren.
- **Verbindung nicht möglich. the connection was lost during the download** (oder upload): Die Verbindung ist abgebrochen. Verwenden Sie **Erneut versuchen**, sobald sie wieder besteht.
- "the file has changed meanwhile": Eine halb kopierte Datei kann nicht fortgesetzt werden, weil sich das Original geändert hat. Starten Sie sie neu.
- "it isn't certain where that path leads": Shellglow hat einen Pfad abgelehnt, dessen tatsächlichen Ort auf dem Server es nicht prüfen konnte.

Wenn Shellglow vor dem Ersetzen von Dateien fragt, liegt das an **Vor dem Überschreiben bestätigen**; versteckte Dateien erscheinen nur mit **Versteckte Dateien anzeigen**. Siehe [Einstellungen für die Dateiübertragung](#settings-file-transfer) und [Dateien](#files).

@index: Übertragung fehlgeschlagen; Upload; Download; hochladen; herunterladen; Zugriff verweigert; Übertragung wiederholen; Datei nicht gefunden

## Ein Weiterleitungsport ist belegt {#trouble-port}

Eine Weiterleitung lauscht auf einem Port dieses Computers (oder bei einer entfernten Weiterleitung des Servers). Auf einem Port kann immer nur ein Programm lauschen, daher kann das Starten einer Weiterleitung fehlschlagen mit:

- **Verbindung nicht möglich. can't listen on (Adresse): port (Nummer) is already in use by another program**: Ein anderes Programm oder eine andere Weiterleitung verwendet diesen Port bereits. Wählen Sie einen anderen Port, oder stoppen Sie das andere Programm.
- "the system or another program keeps port (Nummer) for itself": Unter Windows sind manche Portbereiche vom System reserviert. Wählen Sie einen anderen Port.
- "only the system may listen on ports below 1024": Unter Linux und macOS brauchen Ports unter 1024 eine Berechtigung. Unter Linux nennt die Meldung den genauen Befehl, um es zu erlauben; andernfalls wählen Sie einen Port über 1023.
- "(Adresse) isn't an address of this computer": Die Lauschadresse gehört nicht zu diesem Computer.
- **Nicht erlaubt. the server won't listen on port (Nummer)**: Bei einer entfernten Weiterleitung hat der Server abgelehnt, vielleicht weil der Port dort belegt ist oder seine Einstellungen es verbieten.
- **Nicht erlaubt. forwards listen only on localhost until Allow forwards reachable from the network is turned on in Settings**: Standardmäßig lauscht eine Weiterleitung nur auf diesem Computer (oder bei einer entfernten Weiterleitung auf dem Server). Lassen Sie die Adresse leer, oder schalten Sie **Aus dem Netzwerk erreichbare Weiterleitungen erlauben** in [Einstellungen für die Portweiterleitung](#settings-port-forwarding) ein.
- **Nicht erlaubt. your organisation only allows forwards on this computer's own address**: Siehe **Aus dem Netzwerk erreichbare Weiterleitungen erlauben** in [Einstellungen für die Portweiterleitung](#settings-port-forwarding).

Dieselben "can't listen"-Meldungen können beim Starten eines lokalen Servers erscheinen. Siehe [Portweiterleitung](#forwards).

@index: Port belegt; Port in Benutzung; Adresse bereits verwendet; Weiterleitung fehlgeschlagen; lauschen; reservierte Ports; Ports unter 1024

## Shellglow wurde unerwartet beendet {#trouble-crash}

Wenn Shellglow sich jemals wegen eines Fehlers von selbst schließt, schreibt es zuerst einen Absturzbericht auf diesem Computer. Nichts wird irgendwohin gesendet.

Beim nächsten Start zeigt eine Meldung **Shellglow wurde beim letzten Mal unerwartet beendet. Ein Bericht wurde gespeichert.** mit einer Schaltfläche **Ordner öffnen**, die den Ordner mit den Berichten öffnet.

Jeder Bericht ist eine Textdatei, die nach dem Zeitpunkt benannt ist, zu dem es passiert ist. Sie enthält:

- die Version von Shellglow, das System und die Art des Builds;
- was schiefging und wo im Programm;
- die letzten Zeilen, die Shellglow vor dem Fehler notiert hat.

Passwörter und andere Geheimnisse werden entfernt, bevor etwas geschrieben wird. Die neuesten zehn Berichte werden aufbewahrt; ältere werden gelöscht.

Wenn das Problem wiederkehrt, hilft der Bericht demjenigen, der es behebt: Geben Sie ihn Ihrem Helpdesk, oder hängen Sie ihn, nachdem Sie ihn durchgelesen haben, an eine Meldung auf der GitHub-Seite des Projekts an. Wenn ein Fehler nur eine Aufgabe und nicht das Fenster stoppt, wird trotzdem ein Bericht geschrieben, aber keine Meldung angezeigt.

Die Berichte liegen im Ordner **crashes** des Datenordners von Shellglow (siehe [Wo Shellglow Ihre Daten aufbewahrt](#trouble-data)).

@index: Absturz; Absturzbericht; unerwartet beendet; Ordner öffnen; Fehlerbericht; Crash

## Linux: Der Tresor braucht einen Schlüsselbund {#trouble-keyring}

Unter Linux ist der Tresor an Ihr Konto gebunden, sodass seine Datei in einem anderen Konto oder auf einem anderen Computer nutzlos ist. Dafür verwendet Shellglow die eigenen Zugangsdaten von systemd (systemd 256 oder neuer), wenn sie vorhanden sind, und sonst den Schlüsselbund Ihres Desktops über den Secret Service: **GNOME Keyring**, **KWallet** oder **KeePassXC** (mit eingeschaltetem Secret Service).

Meldungen, die Sie sehen können:

- **Dieser Computer kann den Tresor nicht an Ihr Konto binden. Installieren Sie GNOME Keyring, KWallet oder KeePassXC (mit eingeschaltetem Secret Service) und versuchen Sie es erneut.** Erscheint, wenn Sie einen Tresor einrichten und keines von beiden verfügbar ist. Minimalinstallationen und manche Tiling-Fenstermanager haben keinen Schlüsselbund: Installieren Sie einen davon, stellen Sie sicher, dass er läuft, und richten Sie den Tresor dann erneut ein.
- **Der Schlüsselbund Ihres Kontos ist gesperrt oder läuft nicht.** Entsperren Sie den Schlüsselbund (oft durch Anmelden am Desktop) und versuchen Sie es erneut.
- Beim Start, auf dem Sperrbildschirm: **Der Tresor kann noch nicht geprüft werden: Der Schlüsselbund Ihres Kontos ist vielleicht noch gesperrt.** Entsperren Sie den Schlüsselbund und geben Sie dann das Master-Passwort ein, um es erneut zu versuchen. Wurde der Tresor in diesem Lauf noch nicht geöffnet, können Sie Shellglow mit **Ohne gespeicherte Passwörter fortfahren** vorerst ohne ihn verwenden.

Ohne Tresor funktioniert Shellglow weiterhin, aber eingegebene Passwörter werden nicht gespeichert. Hat Ihre Organisation die Bindung des Tresors an Ihr Konto ausgeschaltet, zeigt es stattdessen **Dieser Tresor ist nicht an Ihr Konto gebunden**. Siehe [Der Tresor](#vault).

@index: Linux; Schlüsselbund; Secret Service; GNOME Keyring; KWallet; KeePassXC; systemd-creds; Tresor kann nicht geprüft werden

## Nur ein Shellglow gleichzeitig {#trouble-one}

Für jedes Konto läuft ein Shellglow. Wenn Sie es noch einmal starten, kommt das offene Fenster nach vorn, auch aus dem Infobereich. Was Sie öffnen wollten, etwa ein Host, ein Skript oder ein Ordner, öffnet sich in diesem Fenster; solange es gesperrt ist, wartet es, bis Sie entsperren. Unter macOS holt erneutes Öffnen ein Fenster, das Sie in der Menüleiste gelassen haben, noch nicht zurück: Wählen Sie dort **Shellglow anzeigen** im Menü des Shellglow-Symbols.

Manchmal geht das nicht, und Shellglow sagt, warum:

- **Shellglow ist bereits mit einem anderen Datenordner geöffnet.** Sie haben es mit einem anderen **--profile** gestartet. Schließen Sie zuerst das offene.
- **Shellglow ist bereits in einer anderen Anmeldesitzung dieses Kontos geöffnet.** Es ist auf einem anderen Desktop offen, zum Beispiel über Remotedesktop. Schließen Sie es dort.
- **Shellglow ist bereits als Administrator geöffnet.** Programme ohne diese Rechte können ihm nichts schicken. Verwenden Sie sein Fenster, oder schließen Sie es und starten Sie es normal.
- **Shellglow ist bereits geöffnet, antwortet aber nicht.** Vielleicht wird es gerade noch beendet. Warten Sie einen Moment; bleibt es dabei, beenden Sie Shellglow im Task-Manager des Systems.

Wenn eine Meldung sagt: **Shellglow wurde aktualisiert, aber dieses Fenster ist noch die frühere Version**, schließen Sie Shellglow und öffnen Sie es erneut.

@index: ein Fenster; zweites Fenster; bereits geöffnet; läuft bereits; zweimal starten; einzelne Instanz

## Shellglow über die Befehlszeile starten {#trouble-command-line}

Shellglow nimmt Optionen an, wenn Sie es aus einem Terminal, über eine Verknüpfung oder aus einem Skript starten. Ist es bereits geöffnet, erledigt das offene Fenster das Gewünschte. **shellglow --help** zeigt diese Liste im Terminal.

Verbinden oder eine Datei öffnen:

- **shellglow ssh user@host -p 2222**: verbindet. Auch **sftp**, **ftp**, **telnet**, **rlogin**, **mosh**, **vnc**, **rdp** und **serial**.
- **shellglow ssh://user@host:2222**: dasselbe, als Link geschrieben.
- **shellglow** und ein gespeichertes Skript: führt das Skript aus.
- **shellglow** und eine **.shellglow**-Datei: importiert den geteilten Host.

Was zu tun ist, jeweils nur eines:

- **--open** und der Name eines Hosts: öffnet einen gespeicherten Host.
- **--connect** und eine Adresse: verbindet, ohne einen Host zu speichern.
- **--exec** und ein Befehl: führt ihn in einem lokalen Tab aus.
- **--new-tab** und ein Befehl: öffnet einen Tab, der ihn ausführt.
- **--open-folder** und ein Ordner: öffnet dort einen lokalen Tab.
- **--run-macro** und ein Name: spielt ein Makro ab.
- **--edit** und eine Datei: bearbeitet sie.
- **--view** und ein Bild: zeigt es an.
- **--compare-files** und zwei Dateien: vergleicht sie.
- **--compare-folders** und zwei Ordner: vergleicht sie.
- **--import** und eine Datei: importiert Hosts.
- **--export** und eine Datei: exportiert Hosts.
- **--help** und **--version**: geben diese Liste oder die Version aus.

Optionen, die zu allen passen:

- **--profile** und ein Ordner: bewahrt alles in diesem Ordner auf. Siehe [Wo Shellglow Ihre Daten aufbewahrt](#trouble-data).
- **--hidden**: startet, ohne das Fenster zu zeigen.
- **--dpi** und eine Zahl von 96 bis 240: die zu verwendende Bildschirmdichte.
- **--screenshot** und eine .png-Datei: speichert ein Bild des Fensters, mit erfundenen Hosts, und beendet sich.
- **--startup-probe**: gibt aus, wie lange der Start gedauert hat, und beendet sich.

Setzen Sie Namen, Befehle und Ordner mit Leerzeichen in Anführungszeichen: **shellglow --open "Web server"**.

@index: Befehlszeile; Kommandozeile; Optionen; Parameter; Verknüpfung; --open; --connect; --exec; --hidden; --import; --export; --run-macro; --profile

## Wo Shellglow Ihre Daten aufbewahrt {#trouble-data}

Shellglow bewahrt alles auf diesem Computer auf, in seinem Datenordner (auch Profil genannt):

- Windows: **%APPDATA%\Shellglow**
- Linux: **~/.config/Shellglow** (oder der Ordner Shellglow in **$XDG_CONFIG_HOME**, wenn diese Variable gesetzt ist)
- macOS: **~/Library/Application Support/Shellglow**

Eine portable Kopie verwendet einen Ordner namens **Shellglow-Data** neben dem Programm, wenn dieser Ordner existiert. Die Umgebungsvariable **SHELLGLOW_PROFILE** oder die Befehlszeilenoption **--profile** verweist Shellglow auf einen anderen Ordner.

Darin:

- **shellglow.db** (ein Profil aus der Zeit vor der Umbenennung des Programms behält **shellyard.db**): Ihre Hosts, Gruppen, Snippets, Einstellungen, der Verlauf und die bekannten Serverschlüssel.
- **logs**: Sitzungsprotokolle sowie Terminalprotokolle, sofern Sie keinen anderen **Ordner für Terminalprotokolle** gewählt haben.
- **crashes**: Absturzberichte.
- **audit.jsonl**: die Aufzeichnung dessen, was KI-Programme getan haben (siehe [Die Aufzeichnung](#ai-record)). Sie wird nie von selbst gekürzt oder gelöscht; um eine neue zu beginnen, schließen Sie Shellglow und löschen Sie die Datei.
- **transfers**: die Übertragungswarteschlange und abgeschlossene Übertragungen, solange die Einstellungen es vorsehen. **transfer-audit.jsonl** daneben gibt es nur, wenn Sie oder Ihre Organisation die Aufzeichnung der Übertragungen eingeschaltet haben.
- **editing**: Kopien von Dateien auf Servern, während Sie sie bearbeiten.
- **assets**: Bilder und Hostliste Ihrer Organisation, falls es welche gibt.

Passwörter und Schlüssel werden dort nie im Klartext gespeichert. Sie liegen in der verschlüsselten Tresordatei **vault.sgv**, die immer im Ordner Ihres eigenen Kontos liegt: **%APPDATA%\Shellglow** unter Windows, **~/.local/share/shellglow** unter Linux (oder der Ordner shellglow in **$XDG_DATA_HOME**; ein Ordner außerhalb Ihres Home-Verzeichnisses wird ignoriert). Eine portable Kopie nimmt den Tresor nicht mit.

Unter macOS liegt auch die Tresordatei in **~/Library/Application Support/Shellglow**.

Richtlinien Ihrer Organisation werden an anderer Stelle aufbewahrt (siehe [Richtlinien](#policies)).

@index: Datenordner; Profil; APPDATA; portabel; Sicherung; Backup; SHELLGLOW_PROFILE; Tresordatei; wo sind meine Einstellungen
