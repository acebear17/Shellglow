# Lokale Server {#servers}

Shellglow kann diesen Computer für eine Weile zu einem kleinen Server machen: um einem Netzwerk-Switch eine Datei zu geben, einen Ordner mit einem Kollegen zu teilen, die Uhrzeit- oder Namensfragen eines Geräts zu beantworten oder das Netzwerk zu messen. Öffnen Sie die Seite **Lokale Server** über die Leiste links.

Die Server sind links aufgelistet. Klicken Sie auf einen, um rechts zu sehen, was er tut, und ihn einzurichten. Ein Punkt neben dem Namen eines Servers zeigt seinen Zustand: grün, solange er läuft, grau, wenn er eingeschaltet, aber gestoppt ist.

Jeder Server ist aus, bis Sie ihn einschalten, und selbst dann läuft er erst, wenn Sie auf **Starten** klicken. Anfangs können nur Programme auf diesem Computer Ihre Server erreichen; für andere Computer siehe [Andere Computer verbinden lassen](#servers-share). Alle Server stoppen, wenn Shellglow beendet wird.

Was es gibt:

- [HTTP](#servers-http), [FTP](#servers-ftp), [TFTP](#servers-tftp) und [SSH](#servers-ssh) geben einen Ordner frei;
- [Telnet](#servers-telnet) öffnet ein Terminal auf diesem Computer;
- [Zeitplaner](#servers-scheduler) führt Befehle zu festgelegten Zeiten aus;
- [DNS](#servers-dns), [DHCP](#servers-dhcp) und [NTP](#servers-ntp) antworten Geräten in Ihrem Netzwerk;
- [Geschwindigkeitstest](#servers-speed) misst das Netzwerk zu einem anderen Shellglow;
- [Syslog](#servers-syslog) sammelt die Protokollmeldungen von Geräten.

@index: lokale Server; eingebaute Server; Dateien freigeben; Dateien teilen; Serverseite; Server bereitstellen

## Einen Server starten und stoppen {#servers-start}

1. Klicken Sie links in der Liste auf den Server.
2. Schalten Sie **Diesen Server einschalten** ein. Wenn Ihre Organisation darüber entscheidet, ist der Schalter ausgegraut und zeigt **Von Ihrer Organisation verwaltet**.
3. Geben Sie ein, was er braucht: Die meisten Server fragen nach einem **Ordner** (klicken Sie auf **Auswählen**, um einen zu wählen), manche nach einem Passwort oder einer Liste.
4. Wenn Sie möchten, geben Sie einen **Port** ein; die graue Zahl im Feld ist die, die verwendet wird, wenn es leer bleibt.
5. Klicken Sie auf **Starten**.

Während er läuft, sehen Sie **Läuft unter** mit seiner Adresse und seinem Port sowie eine Liste **Clients** (**Geräte** bei DHCP), wer ihn genutzt hat: **verbunden**, **getrennt**, **beantwortet**, **nicht beantwortet** oder **empfangen**, mit der Uhrzeit. Das Feld unten zeigt, was geschieht, das Neueste zuerst.

Klicken Sie auf **Stoppen**, um ihn zu stoppen. Auch das Ausschalten von **Diesen Server einschalten** stoppt ihn.

Bei Servern mit Passwort ist der Benutzername immer shellglow. Das Passwortfeld wird geleert, sobald der Server startet; geben Sie es beim nächsten Mal also erneut ein. Nach zehn falschen Passwörtern muss eine Adresse fünf Minuten warten, bevor sie es erneut versuchen kann.

Unter Linux und macOS sind Ports unter 1024 dem Administrator vorbehalten. Server, die üblicherweise einen solchen Port verwenden, starten daher auf dieser Zahl plus 8000 (FTP zum Beispiel auf 8021), außer DHCP.

@index: Server starten; Server stoppen; Diesen Server einschalten; Port; Clients; Läuft unter

## Andere Computer verbinden lassen {#servers-share}

Oben auf der Seite **Lokale Server** befindet sich der Schalter **Andere Computer verbinden lassen**. Ist er aus, können nur Programme auf diesem Computer Ihre Server erreichen; das ist die sichere Wahl zum Ausprobieren.

Schalten Sie ihn ein, wenn ein anderer Computer oder ein Gerät in Ihrem Netzwerk einen Server erreichen muss. Dann:

- starten Sie die Server, die andere brauchen (oder stoppen und starten Sie sie erneut). Ein Server, der gestartet wurde, bevor Sie diesen Schalter eingeschaltet haben, lauscht weiterhin nur auf diesem Computer und zeigt **Nur dieser Computer erreicht ihn: Er wurde gestartet, bevor andere Computer sich verbinden durften. Stoppen und starten Sie ihn erneut.**;
- jeder laufende Server zeigt, ob andere Computer ihn erreichen können, zum Beispiel **Andere Computer erreichen ihn (TCP 8080). Sein Port ist nur in der Firewall offen, solange er läuft.**;
- auf den meisten Computern muss die Firewall jeden Server hereinlassen. Siehe [Die Firewall](#servers-firewall).

Wenn Sie ihn wieder ausschalten, werden alle Server gestoppt, die für andere Computer lauschten, und ihre Ports in der Firewall geschlossen.

Manche Server senden alles unverschlüsselt, auch Passwörter (HTTP, FTP und Telnet), und HTTP, FTP und TFTP lassen sich ohne Passwort verwenden. Geben Sie sie nur in Netzwerken frei, denen Sie vertrauen, und nur so lange, wie Sie sie brauchen.

@index: andere Computer verbinden lassen; im Netzwerk freigeben; LAN-Zugriff; erreichbar; unverschlüsselt

## Die Firewall {#servers-firewall}

Eine Firewall hält andere Computer fern, sofern keine Regel sie hereinlässt. Shellglow lässt nur herein, was ein laufender Server braucht, und nur, solange er läuft.

#### Unter Windows

Wenn Sie bei einem Server, den andere Computer erreichen dürfen, auf **Starten** klicken, zeigt Shellglow **… wird in der Firewall geöffnet: Ihr Computer fragt nach der Zustimmung eines Administrators.**, und Windows stellt seine übliche Frage nach der Berechtigung. Stimmen Sie zu, wird eine Regel nur für den Port dieses Servers, nur für Shellglow, in privaten Netzwerken und Arbeitsnetzwerken (Domäne) angelegt. Öffentliche Netzwerke bleiben geschlossen. Die Regeln stehen in der Windows Defender Firewall in der Gruppe Shellglow servers.

Die Regel wird, mit einer weiteren Frage, entfernt, wenn der Server stoppt, wenn Sie **Andere Computer verbinden lassen** ausschalten (eine Frage für alle) und wenn Shellglow beendet wird.

- Wenn Sie beim Starten mit Nein antworten, startet der Server nicht.
- Wenn Sie beim Stoppen mit Nein antworten, bleibt der Port offen, eine Meldung weist darauf hin, und Shellglow versucht es beim nächsten Start erneut.
- Wurde Shellglow unerwartet beendet, schließt es beim nächsten Start, was es offen gelassen hat. Bei ufw wird eine Regel, auf die Shellglow noch wartete, nur entfernt, wenn ufw sie mit der Notiz von Shellglow (shellglow-server) auflistet; eine Regel, die Sie schon hatten, wird also nie entfernt. Solange ufw ausgeschaltet ist, kann es sie nicht auflisten, daher merkt Shellglow sie sich für einen späteren Start. Bei nftables fragt Shellglow nach einem Neustart des Computers nur dann nach der Zustimmung des Administrators, wenn die gespeicherten Regeln (/etc/nftables.conf, oder /etc/sysconfig/nftables.conf unter Fedora und RHEL) seine Kette noch nennen oder nicht gelesen werden können.

FTP braucht zum Senden von Dateien außerdem die Ports 50100 bis 50199, die mit ihm geöffnet werden.

#### Meldungen, die Sie sehen können

- **Dieses Netzwerk ist als Öffentlich eingestellt, wo Windows andere Computer aussperrt.** Wenn Sie dem Netzwerk vertrauen, stellen Sie es in den Windows-Einstellungen unter Netzwerk auf Privat.
- **Eine ältere Regel lässt andere Computer jeden Port erreichen, an dem Shellglow lauscht, auch wenn kein Server läuft.** Klicken Sie auf **Entfernen**, um diese Regel zu löschen (Windows fragt vorher).

#### Unter Linux

Shellglow arbeitet mit firewalld, ufw oder nftables und fragt jedes Mal nach dem Administratorpasswort. Bei ufw liest es die Regelliste von ufw und nimmt seine Änderungen in derselben einen Anfrage vor: Haben Sie für diesen Port bereits eine eigene Regel, lässt Shellglow sie genau so, wie sie ist, und fügt nichts hinzu (verweigert oder verwirft Ihre Regel, zeigt der Server **Durch eine Firewall-Regel blockiert, die Sie bereits haben**), und ist ufw ausgeschaltet, wird nichts hinzugefügt. Ist keine Firewall aktiv, wird nichts gefragt. Ist die Firewall eine, die Shellglow nicht sicher ändern kann, nennt die Seite die Ports, die Sie selbst freigeben müssen.

@index: Firewall; Windows Defender Firewall; Administrator; Firewall-Regel; öffentliches Netzwerk; ufw; firewalld; nftables

## HTTP {#servers-http}

**HTTP** gibt einen Ordner als Webseite frei. Wer ihn erreicht, kann die Adresse in einem Browser öffnen, die Liste der Dateien sehen und sie herunterladen.

- **Ordner**: der freizugebende Ordner.
- **Passwort (Benutzername: shellglow)**: optional. Ohne Passwort kann jeder, der den Server erreicht, die Dateien lesen.
- **Port**: 8080, wenn leer gelassen.
- **Andere dürfen Dateien ändern**: erlaubt anderen, Dateien in den Ordner hochzuladen (mit einem Programm, das sie senden kann, etwa curl). Anfangs aus.

Auf diesem Computer öffnen Sie http://127.0.0.1:8080 im Browser, um ihn zu sehen. Von einem anderen Computer aus verwenden Sie die Adresse, die nach **Läuft unter** steht (mit der Netzwerkadresse dieses Computers anstelle von 0.0.0.0).

@index: HTTP-Server; Webserver; Ordner freigeben; Browser; Dateien herunterladen

## FTP {#servers-ftp}

**FTP** gibt einen Ordner für FTP-Programme frei, etwa FileZilla oder die Dateimanager, die in viele Systeme eingebaut sind. FTP ist unverschlüsselt: Jeder im Netzwerk könnte mitlesen, was übertragen wird, auch Passwörter.

- **Ordner**: der freizugebende Ordner.
- **Passwort (Benutzername: shellglow)**: optional. Ohne Passwort kann sich jeder anmelden, der ihn erreicht.
- **Port**: 21, wenn leer gelassen.
- **Andere dürfen Dateien ändern**: erlaubt anderen, im Ordner hochzuladen, umzubenennen und zu löschen. Anfangs aus.

Wenn andere Computer sich verbinden dürfen, werden Dateien über die Ports 50100 bis 50199 übertragen, die die Firewall zusammen mit dem Server hereinlässt. Siehe [Die Firewall](#servers-firewall).

@index: FTP-Server; Ordner freigeben; FileZilla; passive Ports; unverschlüsselt

## TFTP {#servers-tftp}

**TFTP** sendet Dateien an Netzwerkgeräte, etwa Switches, Router und Telefone, die ihre Software oder Einstellungen auf diesem Weg laden. Es kennt keine Passwörter: Wer es erreicht, kann die Dateien im Ordner lesen.

- **Ordner**: der Ordner mit den Dateien.
- **Port**: 69, wenn leer gelassen.
- **Andere dürfen Dateien ändern**: erlaubt Geräten, ebenfalls Dateien in den Ordner zu senden (zum Beispiel eine Sicherung der Einstellungen eines Switches). Anfangs aus.

Um ein Gerät in Ihrem Netzwerk zu bedienen, schalten Sie zuerst [Andere Computer verbinden lassen](#servers-share) ein, und stoppen Sie den Server, sobald das Gerät hat, was es braucht.

@index: TFTP-Server; Firmware; Switch-Konfiguration; Netzwerkgeräte; PXE

## SSH {#servers-ssh}

**SSH** gibt einen Ordner über SFTP frei, den sicheren Weg, Dateien zu übertragen. Jedes SFTP-Programm kann ihn nutzen, auch ein anderes Shellglow.

- **Ordner**: der freizugebende Ordner. Andere sehen nur diesen Ordner.
- **Passwort (Benutzername: shellglow)**: erforderlich; ohne Passwort startet der Server nicht.
- **Port**: 22, wenn leer gelassen.
- **Andere dürfen Dateien ändern**: erlaubt anderen, hochzuladen, umzubenennen und zu löschen. Anfangs aus.

Solange der Server läuft, zeigt seine Karte den **Fingerabdruck des Hostschlüssels**, mit einer Schaltfläche zum Kopieren. Geben Sie ihn an alle weiter, die sich verbinden: Deren Programm zeigt beim ersten Mal denselben Fingerabdruck, und daran erkennen sie, dass sie diesen Computer erreicht haben.

Alles ist verschlüsselt. Das ist daher die beste Wahl, um Dateien mit jemandem über ein Netzwerk zu teilen, dem Sie nicht ganz vertrauen.

@index: SSH-Server; SFTP-Server; sichere Dateifreigabe; verschlüsselt

## Telnet {#servers-telnet}

**Telnet** öffnet für jeden, der sich anmeldet, ein Terminal auf diesem Computer, das im gewählten Ordner beginnt. Es ist unverschlüsselt: Jeder im Netzwerk könnte mitlesen, was getippt und angezeigt wird, auch Passwörter.

- **Ordner**: wo das Terminal beginnt.
- **Passwort (Benutzername: shellglow)**: erforderlich; ohne Passwort startet der Server nicht.
- **Port**: 23, wenn leer gelassen.

Wer sich anmeldet, kann Befehle als Sie ausführen. Verwenden Sie es nur kurz, in einem Netzwerk, dem Sie vertrauen, für alte Geräte, die nichts Besseres kennen.

@index: Telnet-Server; entferntes Terminal; Befehlszeile; unverschlüsselt

## Zeitplaner {#servers-scheduler}

**Zeitplaner** führt Befehle zu festgelegten Zeiten aus, etwa Sicherungen, solange er gestartet ist.

- **Ordner**: der Ordner, in dem die Befehle laufen.
- Die Liste darunter: **Ein Auftrag pro Zeile: Minute, Stunde, Tag, Monat, Wochentag, dann der Befehl**.

Zum Beispiel führt 30 2 1-31 1-12 0-6, gefolgt von einem Befehl, diesen jeden Tag um 02:30 aus. Sie können eine Zeile auch mit einem Wort statt der fünf Zahlen beginnen: @hourly, @daily, @weekly, @monthly oder @yearly, oder @reboot, um ihn einmal beim Start des Zeitplaners auszuführen. Wochentage zählen ab 0 (Sonntag).

Was jeder Befehl tut, zeigt das Feld unten. Aufträge werden nur hier eingegeben, nie aus einer Datei gelesen. Der Zeitplaner lauscht nicht im Netzwerk, daher spielt die Firewall keine Rolle.

@index: Zeitplaner; cron; geplante Aufträge; Sicherungen; Backups; zu festen Zeiten ausführen

## DNS {#servers-dns}

**DNS** beantwortet Fragen zu den Namen, die Sie auflisten, und zu keinen anderen. Damit können Sie Geräten in einem kleinen Netzwerk einfache Namen geben.

- Schreiben Sie in die Liste **Ein Eintrag pro Zeile: eine Adresse, dann ihre Namen**, zum Beispiel: 192.168.1.10 nas files.
- **Port**: 53, wenn leer gelassen.

Text nach # in einer Zeile wird ignoriert, so können Sie Notizen hinzufügen. Damit ein Gerät ihn nutzt, stellen Sie die Adresse dieses Computers als dessen DNS-Server ein.

@index: DNS-Server; Namensserver; lokale Namen; hosts-Datei

## DHCP {#servers-dhcp}

**DHCP** vergibt Adressen an Geräte in Ihrem Netzwerk, sobald sie sich verbinden. Verwenden Sie es nur, wo nicht schon ein Router oder ein anderer Server das tut: Zwei davon geben Geräten widersprüchliche Adressen.

Es funktioniert nur, wenn [Andere Computer verbinden lassen](#servers-share) eingeschaltet ist. Shellglow füllt anhand der Adresse dieses Computers sinnvolle Werte ein:

- **Erste Adresse** und **Letzte Adresse**: der Bereich, der vergeben wird.
- **Netzmaske**: meist 255.255.255.0.
- **Lease-Dauer (Minuten)**: wie lange ein Gerät seine Adresse behält; anfangs 720.
- **Adresse dieses Computers**: die Adresse, von der aus der Server antwortet.
- **Router** und **DNS-Server**: optional; werden den Geräten mitgegeben, damit sie andere Netzwerke erreichen und Namen auflösen können. Trennen Sie mehrere DNS-Server durch Kommas.

Während er läuft, listet **Geräte** jedes Gerät nach seiner Hardware-Adresse (MAC) auf, mit seiner Adresse und wie lange es sie behält, oder **angeboten**, solange es sich noch entscheidet. Um einem Gerät jedes Mal dieselbe Adresse zu geben, siehe [DHCP-Reservierungen](#servers-dhcp-reservations).

@index: DHCP-Server; IP-Adressen; Lease; Router; Adressbereich

### DHCP-Reservierungen {#servers-dhcp-reservations}

Eine Reservierung sorgt dafür, dass ein Gerät immer dieselbe Adresse erhält; das hilft bei Druckern, Kameras und Ähnlichem.

- Klicken Sie in der Liste **Geräte** neben einem Gerät auf **Reservieren**, um die Adresse festzuhalten, die es jetzt hat.
- Oder klicken Sie auf **DHCP-Reservierungen**, um die Liste zu öffnen: Geben Sie eine **Hardware-Adresse (MAC)** und eine **Adresse** ein und klicken Sie auf **Hinzufügen**.

Eine Meldung bestätigt das, zum Beispiel aa:bb:cc:dd:ee:ff **erhält immer** 192.168.1.50. Ein laufender Server weiß es sofort. Klicken Sie neben einer Reservierung auf **Entfernen**, um sie zu löschen, und auf **Fertig**, um die Liste zu schließen.

@index: DHCP-Reservierungen; Adresse reservieren; statische IP; feste Adresse; MAC-Adresse

## Geschwindigkeitstest {#servers-speed}

**Geschwindigkeitstest** misst, wie schnell das Netzwerk zwischen zwei Computern ist, auf denen beiden Shellglow läuft.

1. Starten Sie auf dem ersten Computer **Geschwindigkeitstest** (mit eingeschaltetem [Andere Computer verbinden lassen](#servers-share)). Sein Port ist 5201, wenn leer gelassen.
2. Öffnen Sie auf dem zweiten Computer **Geschwindigkeitstest** auf der Seite **Lokale Server**, geben Sie die Adresse des ersten unter **Zu einem anderen Shellglow messen** ein und klicken Sie auf **Messen**.

Nach einigen Sekunden erscheint das Ergebnis, zum Beispiel 940.0 Mbit/s to 192.168.1.20, in einer Meldung und im Feld unten. Stoppen Sie den Server auf dem ersten Computer, wenn Sie fertig sind.

@index: Geschwindigkeitstest; Netzwerkgeschwindigkeit; Bandbreite; Durchsatz; iperf; Mbit/s

## NTP {#servers-ntp}

**NTP** teilt Geräten im Netzwerk die Uhrzeit dieses Computers mit, damit ihre Uhren übereinstimmen. Das ist praktisch für Geräte in einem Netzwerk ohne Internetzugang.

Es gibt wenig einzustellen: Der **Port** ist 123, wenn leer gelassen. Stellen Sie bei den Geräten als Zeitserver die Adresse dieses Computers ein.

Das **Stratum** gibt an, wie weit diese Uhr von einer Referenzuhr entfernt ist: 1 steht direkt neben einer (einer GPS- oder Atomuhr), und jede weitere Stufe zählt eins dazu, bis 15. Ein Gerät, das mehrere Zeitserver erreicht, bevorzugt den mit dem niedrigsten Stratum. Leer gelassen ist es 10: Dieser Computer gibt sich als bescheidene Zeitquelle aus, sodass Geräte, die auch einen richtigen Zeitserver erreichen, diesen bevorzugen. Wählen Sie eine niedrigere Zahl nur, wenn die Uhr dieses Computers selbst von einem guten Zeitserver genau gehalten wird und Geräte ihn bevorzugen sollen; eine Zahl außerhalb von 1 bis 15 wird nicht angenommen.

@index: NTP-Server; Zeitserver; Uhr; Uhrzeit; Zeitsynchronisation; Stratum

## Syslog {#servers-syslog}

**Syslog** sammelt Protokollmeldungen, die Geräte senden, etwa Router, Switches und Speichergeräte.

- **Ordner**: wo die Meldungen aufbewahrt werden, in der Datei syslog.log.
- **Port**: 514, wenn leer gelassen.

Meldungen werden beim Eintreffen im Feld unten angezeigt und an syslog.log angehängt, die auf höchstens 64 MB begrenzt bleibt. Stellen Sie jedes Gerät so ein, dass es seine Protokolle an die Adresse dieses Computers sendet.

@index: Syslog-Server; Geräteprotokolle; Protokollsammler; Log-Sammler; syslog.log
