# Werkzeuge {#tools}

Die Seite **Werkzeuge** enthält kleine Netzwerkprüfungen und Dateihelfer. Öffnen Sie sie über die Leiste links. Die Werkzeuge sind links aufgelistet; klicken Sie auf eines, um es zu verwenden.

Die meisten Werkzeuge funktionieren gleich:

1. Füllen Sie das Feld oder die Felder oben aus. Der graue Text in jedem Feld sagt, was es erwartet.
2. Klicken Sie auf **Starten** (oder drücken Sie die Eingabetaste in einem Feld).
3. Lesen Sie die Antwort im großen Feld darunter, wo **Ergebnisse erscheinen hier.** steht.

Während ein Werkzeug arbeitet, heißt die Schaltfläche **Stoppen**: Klicken Sie darauf, um abzubrechen. Das Starten eines anderen Werkzeugs stoppt ebenfalls das vorherige. Sie können die Ergebnisse wie jeden Text markieren und kopieren.

Einige Werkzeuge funktionieren anders: [Subnetzrechner](#tools-subnet) hat eine eigene Schaltfläche **Berechnen**, und [Dateien vergleichen](#tools-compare-files) und [Ordner vergleichen](#tools-compare-folders) haben eine Schaltfläche **Vergleichen** und können Dateien auf Ihren Servern erreichen.

Ihre Organisation kann den Portscanner, den Netzwerkscanner und Wake-on-LAN ausschalten. In diesem Fall wird das Werkzeug mit einer Meldung abgelehnt. Siehe [Regeln Ihrer Organisation](#policies).

Scannen Sie nur Computer und Netzwerke, die Ihnen gehören oder die Sie prüfen dürfen.

@index: Werkzeuge; Netzwerkwerkzeuge; Dateiwerkzeuge; Seite Werkzeuge; Stoppen; Starten

## Portscan {#tools-ports}

**Portscan** findet heraus, welche Ports eines Computers Verbindungen annehmen, also welche Dienste er anbietet.

- Geben Sie im ersten Feld den **Host** ein: einen Namen oder eine Adresse.
- Geben Sie im zweiten die zu prüfenden Ports ein. Lassen Sie es leer, um alle zu prüfen (1-65535), oder geben Sie eine Liste wie 22,80,443 oder einen Bereich wie 8000-8100 an. Sie können beides mischen: 22,80,8000-8100.

Die Antwort beginnt mit der Adresse und der benötigten Zeit, dann folgt, wie viele Ports **open** (offen), **closed** (geschlossen) oder **silent** (still) waren; still bedeutet, dass nichts geantwortet hat, meist weil eine Firewall den Versuch verwirft. Dann wird jeder offene Port mit dem üblichen Namen seines Dienstes, falls bekannt, und der Antwortzeit aufgelistet.

Ein vollständiger Scan aller Ports kann eine Weile dauern; klicken Sie auf **Stoppen**, wenn Sie genug gesehen haben.

@index: Portscan; offene Ports; Portscanner; Dienste; Host scannen

## Netzwerkscan {#tools-network}

**Netzwerkscan** sucht nach den Computern und Geräten, die in einem Netzwerk eingeschaltet sind.

Geben Sie die zu durchsuchenden Adressen ein, zum Beispiel:

- ein ganzes Netzwerk: 192.168.1.0/24;
- einen Bereich: 10.0.0.1-10.0.0.50, oder in Kurzform 10.0.0.1-50;
- eine einzelne Adresse, oder mehrere davon durch Kommas getrennt.

Bis zu 65.536 Adressen lassen sich auf einmal abdecken. Um herauszufinden, wer da ist, pingt Shellglow jede Adresse mit dem eigenen ping Ihres Systems an und probiert gleichzeitig eine Handvoll gängiger Ports (etwa 22, 80, 443, 445 und 3389). Ein Computer, der auf eine der beiden Arten antwortet, ist **up** (erreichbar), auch wenn er die Verbindung ablehnt: Auch eine Ablehnung beweist, dass er da ist.

Wählen Sie neben den Adressen die **Scan-Art**:

- **Ping-Scan**: findet nur heraus, welche Computer erreichbar sind. Es werden keine Ports geprüft.
- **Schneller Scan**: prüft zusätzlich schnell die 100 gängigsten TCP-Ports auf jedem gefundenen Computer.
- **Normaler Scan** (anfangs gewählt): prüft 1.000 gängige TCP-Ports auf jedem gefundenen Computer, in normalem Tempo.
- **Intensiver Scan**: prüft schnell jeden TCP-Port (1-65535), befragt 13 gängige UDP-Dienste (etwa DNS, NTP, SNMP, NetBIOS, SSDP und mDNS), liest, was jeder offene Port über sich sagt, und rät, welches System jeder Computer verwendet. Ein kleiner Hinweis unter den Adressen erinnert Sie daran, dass das lange dauern kann.

Die Antwort sagt, wie viele Adressen geantwortet haben, und listet dann jede mit ihrer Hardware-Adresse (MAC) und dem Hersteller ihrer Netzwerkkarte auf, sofern bekannt. Außer bei einem Ping-Scan folgen die offenen Ports jedes Computers mit dem üblichen Namen des Dienstes und wie viele Ports **closed** (geschlossen) oder **silent** (still) waren. Während ein Scan läuft, zeigt das Ergebnisfeld, wie weit er ist; klicken Sie jederzeit auf **Stoppen**.

Zu UDP: Shellglow sendet jedem UDP-Dienst eine Frage, die er normalerweise beantwortet. Ein Port gilt nur dann als **open** (offen), wenn eine Antwort zurückkommt. Meldet der Computer, dass dort nichts lauscht, ist der Port geschlossen und wird nicht aufgeführt. Kommt gar nichts zurück, wird der Port als **open|filtered (no answer)** aufgeführt: Er ist vielleicht offen, oder eine Firewall hat die Frage verworfen. Andere UDP-Ports werden nicht geprüft, weil sie sich ohne Antwort nicht unterscheiden lassen.

Die Vermutung zum System stammt aus der Ping-Antwort (Linux und macOS antworten meist mit einer Time-to-live von 64, Windows mit 128, viele Router und Drucker mit 255) oder, ohne eine solche, aus Ports, die nur Windows öffnet. Sie ist ein Hinweis, kein Beweis.

@index: Netzwerkscan; Geräte finden; IP-Bereich; Subnetz scannen; MAC-Adresse; wer ist im Netzwerk; Ping-Scan; schneller Scan; normaler Scan; intensiver Scan; UDP-Scan; Scan-Art

## Erreichbarkeitstest {#tools-reach}

**Erreichbarkeitstest** prüft, ob ein Computer auf einem bestimmten Port erreichbar ist und wie schnell er antwortet.

- Geben Sie im ersten Feld den **Host** ein.
- Geben Sie im zweiten den Port ein. Lassen Sie es leer, um 443 (sichere Webseiten) zu verwenden; verwenden Sie 22, um SSH zu testen.

Shellglow versucht viermal im Abstand von einer Sekunde, eine Verbindung herzustellen. Eine Verbindung, die der Computer ablehnt, zählt trotzdem als Antwort: Sie bedeutet, dass der Computer da ist. Die Antwort sagt, wie viele Versuche beantwortet wurden, und nennt die schnellste, die durchschnittliche und die langsamste Zeit in Millisekunden.

Dieser Test verwendet gewöhnliche Verbindungen statt der Ping-Nachrichten, die manche Netzwerke blockieren, und funktioniert daher auch dort, wo ping nicht funktioniert.

@index: Erreichbarkeitstest; Ping; Latenz; ist der Server erreichbar; Antwortzeit

## Namensauflösung {#tools-lookup}

**Namensauflösung** befragt das Namenssystem (DNS) zu einem Namen oder einer Adresse.

Geben Sie unter **Name oder Adresse** einen Namen oder eine Adresse ein und klicken Sie auf **Starten**.

- Bei einem Namen wie example.org sehen Sie die Adressen, auf die er verweist, gefolgt von seinen weiteren Einträgen: Aliasse (CNAME), Mailserver (MX), Namensserver (NS), Texteinträge (TXT) und die Angaben der Zone (SOA). Jeder hat seine Time-to-live in Sekunden.
- Bei einer Adresse sehen Sie den Namen, zu dem sie gehört (PTR), falls es einen gibt.

Die Fragen gehen an den ersten DNS-Server, den dieser Computer verwenden soll.

@index: Namensauflösung; DNS; DNS-Abfrage; nslookup; dig; MX-Eintrag; Rückwärtsauflösung

## Web-Zeitmessung {#tools-web}

**Web-Zeitmessung** misst Schritt für Schritt, wie lange ein Webserver zum Antworten braucht.

Geben Sie eine Adresse wie http://example.org (oder nur example.org) ein und klicken Sie auf **Starten**. Shellglow fragt viermal, und jede Zeile zeigt:

- den Statuscode der Antwort (200 bedeutet, dass alles in Ordnung ist);
- **lookup**: die Zeit, um die Adresse des Servers zu finden;
- **connect**: die Zeit zum Verbinden;
- **first byte**: die Zeit, bis der Server zu antworten begann;
- **total**: die gesamte Zeit.

Bei Adressen, die mit https:// beginnen, werden nur das Finden des Servers und das Verbinden gemessen.

@index: Web-Zeitmessung; HTTP; Antwortzeit; Geschwindigkeit einer Website; erstes Byte

## Whois {#tools-whois}

**Whois** sagt Ihnen, auf wen ein Domainname oder eine Adresse registriert ist und seit wann, so wie die Registrierungsstellen es verzeichnen.

Geben Sie eine **Domain** wie example.org oder eine Adresse ein und klicken Sie auf **Starten**. Die Antwort zeigt den Text, den jeder Whois-Server zurückgegeben hat, unter einer Zeile, die mit # beginnt und den Server nennt. Manche Abfragen laufen über mehr als einen Server, daher sehen Sie möglicherweise mehrere Teile.

Was eine Registrierungsstelle zeigt, ist sehr unterschiedlich: Viele verbergen die persönlichen Daten des Inhabers.

@index: Whois; Domaininhaber; Registrar; Domainregistrierung

## Computer aufwecken {#tools-wake}

**Computer aufwecken** sendet eine Wake-on-LAN-Nachricht, um einen Computer einzuschalten, der schläft oder aus ist, sofern er dafür eingerichtet ist.

- Geben Sie im ersten Feld die Hardware-Adresse (MAC) des Computers ein, etwa AA:BB:CC:DD:EE:FF.
- Im zweiten können Sie die Broadcast-Adresse des Netzwerks eingeben, etwa 192.168.1.255. Lassen Sie es leer, um 255.255.255.255 zu verwenden.

Klicken Sie auf **Starten**. Die Antwort bestätigt, wohin die Nachricht ging. Shellglow kann nicht feststellen, ob der Computer tatsächlich aufgewacht ist: Versuchen Sie eine Minute später einen [Erreichbarkeitstest](#tools-reach).

Beim Computer muss Wake-on-LAN in seinen eigenen Einstellungen eingeschaltet sein, und meist muss er sich im selben Netzwerk befinden wie Sie.

@index: Wake-on-LAN; WOL; Computer aufwecken; Magic Packet; MAC-Adresse; aus der Ferne einschalten

## Subnetzrechner {#tools-subnet}

**Subnetzrechner** ermittelt die Angaben eines Netzwerks aus seiner Adresse.

- Geben Sie unter **IP-Adresse oder CIDR** eine Adresse mit ihrer Größe ein, etwa 10.0.0.0/22, oder nur eine Adresse.
- Wenn Sie nach dem Schrägstrich eine Größe angegeben haben, füllt sich **Subnetzmaske** von selbst aus und ist ausgegraut. Andernfalls geben Sie die Maske ein, etwa 255.255.252.0.

Klicken Sie auf **Berechnen**. Die Antwort nennt das Netzwerk in CIDR-Form, seine Subnetzmaske, die Netzwerkadresse, die erste und letzte Adresse, die Geräte verwenden können, die Broadcast-Adresse und wie viele nutzbare Adressen es hat. Sehr kleine Netzwerke (eine einzelne Adresse oder ein Paar) zeigen nur, was für sie zutrifft.

IPv6-Adressen funktionieren ebenfalls.

@index: Subnetzrechner; CIDR; Subnetzmaske; Netzmaske; Broadcast-Adresse; IP-Bereich

## Offene Ports hier {#tools-listening}

**Offene Ports hier** listet die Netzwerkverbindungen dieses Computers auf, einschließlich der Ports, auf denen er lauscht.

Es gibt nichts auszufüllen: Klicken Sie auf **Starten**. Jede Zeile zeigt das Protokoll (TCP oder UDP), die lokale Adresse und den Port, bei einer aktiven Verbindung die Adresse der Gegenseite, den Zustand der Verbindung und die Nummer des Programms, dem sie gehört.

Um herauszufinden, zu welchem Programm eine Nummer gehört, schlagen Sie sie unter [Laufende Programme](#tools-programs) nach.

@index: offene Ports hier; netstat; lauschende Ports; Verbindungen; lokale Ports

## Laufende Programme {#tools-programs}

**Laufende Programme** listet die Programme auf, die auf diesem Computer laufen.

Geben Sie unter **Filtern** einen Teil eines Namens ein, um nur passende Programme zu sehen, oder lassen Sie es leer, um alle zu sehen, und klicken Sie dann auf **Starten**. Jede Zeile zeigt die Nummer des Programms (seine Prozess-ID), seinen Namen, wie viel Arbeitsspeicher es verwendet und unter welchem Benutzer es läuft.

Hier sehen Sie nur Programme auf diesem Computer. Für die eines Servers verwenden Sie dessen Terminal.

@index: laufende Programme; Prozesse; Taskliste; Task-Manager; Prozess-ID; Speicherverbrauch

## Dieser Computer {#tools-computer}

**Dieser Computer** zeigt eine Übersicht über den Computer, auf dem Shellglow läuft. Klicken Sie auf **Starten**; es gibt nichts auszufüllen.

Sie sehen seinen Namen, das Betriebssystem und dessen Version, die Art des Geräts, den Prozessor, den Arbeitsspeicher (mit dem freien Anteil) und wie lange er seit dem letzten Start läuft, gefolgt von weiteren Angaben, die das System meldet.

Das ist praktisch, wenn jemand, der Ihnen hilft, wissen will, was für einen Computer Sie haben.

@index: dieser Computer; Systeminformationen; Hardware; Prozessor; Arbeitsspeicher; Betriebszeit; Uptime

## Dateien vergleichen {#tools-compare-files}

**shellglow --compare-files "a 1" "b 2"** · **shellglow --compare-folders a b**

Beide Pfade sind lokal. Relative Pfade beginnen im aktuellen Verzeichnis des Aufrufs. **--compare-files** zeigt die beiden Dateien nebeneinander in einem Tab (siehe [Dateien nebeneinander vergleichen](#files-compare)); **--compare-folders** öffnet [Ordner vergleichen](#tools-compare-folders).

**Dateien vergleichen** zeigt die Unterschiede zwischen zwei Textdateien, die auf diesem Computer oder auf Ihren Servern liegen können.

Für jede Seite:

1. Wählen Sie in der Liste über ihrem Feld, wo die Datei liegt: **Dieser Computer** oder einer Ihrer gespeicherten SSH-, SFTP-, FTP-, S3-, WebDAV-, Azure-Blob-Storage- oder Google-Cloud-Storage-Hosts.
2. Geben Sie den Pfad der Datei ein, oder klicken Sie auf **Durchsuchen** (die Ordner-Schaltfläche), um sie auszuwählen.

Klicken Sie auf **Vergleichen**. Sind die Dateien gleich, besteht die Antwort aus einem einzelnen =. Andernfalls sehen Sie die geänderten Zeilen in der üblichen Unified-Form: Zeilen, die mit - beginnen, stehen nur in der ersten Datei, Zeilen mit + nur in der zweiten, mit einigen unveränderten Zeilen um jede Änderung als Kontext.

Dateien bis 16 MB lassen sich vergleichen. Wenn Dateien sich zu stark unterscheiden, weist ein Hinweis darauf hin, dass manche Änderungen als größere Blöcke gezeigt werden, als sie wirklich sind.

**Nebeneinander** öffnet dieselben beiden Dateien in einem Tab, eine neben der anderen, mit markierten abweichenden Zeilen und Tasten, um von Änderung zu Änderung zu gehen. Siehe [Dateien nebeneinander vergleichen](#files-compare).

@index: Dateien vergleichen; diff; Unterschiede; Textvergleich; Datei auf dem Server; nebeneinander

## Ordner vergleichen {#tools-compare-folders}

**Ordner vergleichen** zeigt, welche Dateien sich zwischen zwei Ordnern unterscheiden, auf diesem Computer oder auf Ihren Servern.

Wählen Sie für jede Seite einen Ort und einen Ordner, wie bei [Dateien vergleichen](#tools-compare-files), und klicken Sie auf **Vergleichen**. Jede Datei, die nicht auf beiden Seiten gleich ist, wird mit einem Zeichen aufgeführt:

- ≠ die Datei ist in beiden Ordnern, unterscheidet sich aber;
- ← sie ist nur im ersten Ordner;
- → sie ist nur im zweiten Ordner;
- ? Shellglow konnte es nicht feststellen.

Gleiche Dateien werden nicht aufgeführt. Stimmt alles überein, besteht die Antwort aus einem einzelnen =.

Um zu sehen, was sich innerhalb einer Datei geändert hat, vergleichen Sie sie mit [Dateien vergleichen](#tools-compare-files).

@index: Ordner vergleichen; Ordnerunterschiede; Abgleich prüfen; fehlende Dateien

## Doppelte Dateien {#tools-duplicates}

**Doppelte Dateien** findet Dateien mit genau demselben Inhalt in einem Ordner und seinen Unterordnern, auch wenn ihre Namen verschieden sind.

Geben Sie den **Ordner** (auf diesem Computer) ein, oder klicken Sie auf **Durchsuchen** (die Ordner-Schaltfläche), um ihn auszuwählen, und klicken Sie auf **Starten**. Jede Gruppe identischer Dateien wird mit ihrer Größe angezeigt, gefolgt von den Dateien darin, eine pro Zeile.

Leere Dateien und alles in .git-Ordnern werden ausgelassen. Shellglow listet die Duplikate nur auf: Es löscht nie etwas. Entscheiden Sie selbst, welche Kopien Sie behalten.

@index: doppelte Dateien; Duplikate; Duplikate finden; identische Dateien; Speicherplatz freigeben

## In Dateien suchen {#tools-find}

**In Dateien suchen** durchsucht den Text jeder Datei in einem Ordner und seinen Unterordnern.

- Geben Sie im ersten Feld den **Ordner** auf diesem Computer ein, oder klicken Sie auf **Durchsuchen** (die Ordner-Schaltfläche), um ihn auszuwählen.
- Geben Sie im zweiten den gesuchten **Text** ein.

Klicken Sie auf **Starten**. Jeder Treffer wird als Pfad der Datei und Zeilennummer angezeigt, gefolgt von der Zeile selbst. Groß- und Kleinschreibung spielen keine Rolle, und der Text wird so gesucht, wie er eingegeben ist (er ist kein Muster).

@index: in Dateien suchen; Text suchen; grep; Ordner durchsuchen; Volltextsuche

## Text umwandeln {#tools-convert}

**Text umwandeln** zeigt einen Text in mehreren Formen zugleich. Geben Sie den **Text** ein und klicken Sie auf **Starten**, um Folgendes zu sehen:

- **base64**: den Text in Base64 kodiert. War die Eingabe bereits Base64, zeigt die Zeile darunter sie dekodiert;
- **hex**: jedes Byte als zwei Hexadezimalziffern;
- **url**: den Text, sicher gemacht für eine Webadresse;
- **md5**, **sha1** und **sha256**: Prüfsummen des Textes;
- **uuid**: eine neue zufällige eindeutige Kennung, jedes Mal anders.

@index: Text umwandeln; Text konvertieren; base64; hex; Hexadezimal; URL-Kodierung; Prüfsumme; SHA-256; MD5; UUID
