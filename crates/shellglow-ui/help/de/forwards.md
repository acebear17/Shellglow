# Portweiterleitung {#forwards}

Portweiterleitung schickt Netzwerkverkehr durch eine SSH-Verbindung. Damit können Sie **einen entfernten Dienst erreichen, als wäre er hier**: eine Datenbank, die nur der Server sieht, eine Webseite in einem internen Netzwerk, oder umgekehrt.

Auf der Seite **Weiterleitungen** wird jede Weiterleitung als Regel gespeichert, bereit, mit einem Klick zu starten. Wählen Sie **Neue Regel**, um eine anzulegen. Die Regel fragt nach:

- der Art der Weiterleitung: **Lokal**, **Remote** oder **Dynamisch** (auf den nächsten Seiten erklärt);
- **Name**, damit Sie sie wiedererkennen;
- **Über**: dem SSH-Host, durch den der Verkehr geht;
- den Adressen und Ports, die von der Art abhängen;
- **Mit Shellglow starten**, damit sie von selbst startet (siehe [Automatisch starten](#forwards-auto)).

Wählen Sie **Speichern**. Die Regel erscheint in der Liste, beschrieben in einer kurzen Zeile wie **localhost:8080 → web → db.internal:5432**.

Klicken Sie auf **Starten**, um den Tunnel zu öffnen. Shellglow verbindet sich mit dem Host, falls es noch nicht verbunden ist, und fragt nach einem Passwort, falls es eines braucht. Während eine Weiterleitung läuft, hat sie einen grünen Punkt und zeigt **Lauscht an Port**, gefolgt vom Port. Klicken Sie auf **Stoppen**, um sie zu schließen. Eine Weiterleitung stoppt auch, wenn ihre Verbindung zum Host endet.

Jede Regel hat außerdem die Schaltflächen **Duplizieren** und **Entfernen**. Klicken Sie auf eine Regel, um sie zu ändern.

Sie können Weiterleitungen auch beim Verbinden anlegen: Die Schnellverbindung versteht **-L**, **-R** und **-D**, wie in **ssh -L 8080:db.internal:5432 anna@web**.

@index: Portweiterleitung; Port-Forwarding; Weiterleitung; Tunnel; SSH-Tunnel; Weiterleitungsregel; Neue Regel; Starten; Stoppen

## Lokale Weiterleitung {#forwards-local}

Wählen Sie **Lokal: einen entfernten Dienst hier öffnen**, wenn ein Dienst vom Server aus erreichbar ist, aber nicht von Ihrem Computer.

Zum Beispiel ist eine Datenbank auf **db.internal**, Port 5432, nur vom Server **web** aus erreichbar:

1. Wählen Sie **Neue Regel**, dann **Lokal: einen entfernten Dienst hier öffnen**.
2. Wählen Sie unter **Über** den Host **web**.
3. Lassen Sie unter **Adresse auf diesem Computer** die Adresse leer und geben Sie einen freien **Port** ein, etwa 5432 oder 15432.
4. Geben Sie unter **Ziel** **db.internal** und dessen **Port** ein, 5432.
5. Wählen Sie **Speichern**, dann **Starten**.

Richten Sie Ihr Programm nun auf **localhost** und den Port, den Sie in Schritt 3 gewählt haben. Shellglow leitet den Verkehr über **web** zur Datenbank.

Ist **Adresse auf diesem Computer** leer, kann nur dieser Computer die Weiterleitung nutzen. Eine andere Adresse dieses Computers einzugeben, würde sie auch anderen Computern in Ihrem Netzwerk zugänglich machen, und Ihre Organisation erlaubt das möglicherweise nicht (siehe [Was Ihre Organisation begrenzen kann](#forwards-policy)).

@index: lokale Weiterleitung; -L; Datenbank erreichen; localhost; Ziel; Adresse auf diesem Computer

## Remote-Weiterleitung {#forwards-remote}

Wählen Sie **Remote: einen Dienst von hier auf der Gegenseite öffnen**, um das Gegenteil zu tun: den Server einen Dienst auf Ihrer Seite erreichen zu lassen.

Zum Beispiel, um den Server **web** eine Test-Website erreichen zu lassen, die auf Ihrem Computer an Port 3000 läuft:

1. Wählen Sie **Neue Regel**, dann **Remote: einen Dienst von hier auf der Gegenseite öffnen**.
2. Wählen Sie unter **Über** den Host **web**.
3. Lassen Sie unter **Adresse auf dem Server** die Adresse leer und geben Sie den **Port** ein, an dem der Server lauschen soll, etwa 8080. Bei Port 0 wählt der Server selbst einen.
4. Geben Sie unter **Ziel** **localhost** und **3000** ein.
5. Wählen Sie **Speichern**, dann **Starten**.

Programme auf dem Server können nun **localhost:8080** öffnen und Ihre Website erreichen.

Bleibt **Adresse auf dem Server** leer, ist der Port nur für den Server selbst offen. Ob andere Computer ihn erreichen können, hängt auch davon ab, wie der SSH-Server eingerichtet ist.

@index: Remote-Weiterleitung; entfernte Weiterleitung; Reverse-Tunnel; -R; Adresse auf dem Server; lokalen Dienst freigeben

## Dynamische Weiterleitung {#forwards-dynamic}

Wählen Sie **Dynamisch: ein SOCKS-Proxy**, um auf Ihrem Computer einen Proxy anzulegen, der jede Verbindung über den Server schickt. Das ist nützlich, um ein internes Netzwerk so zu durchsuchen, als säßen Sie am Server.

1. Wählen Sie **Neue Regel**, dann **Dynamisch: ein SOCKS-Proxy**.
2. Wählen Sie unter **Über** den Host.
3. Lassen Sie unter **Adresse auf diesem Computer** die Adresse leer und geben Sie einen **Port** ein, etwa 1080.
4. Wählen Sie **Speichern**, dann **Starten**.

Hier gibt es kein **Ziel**: Jedes Programm entscheidet selbst, wohin es geht. Stellen Sie Ihren Browser oder ein anderes Programm so ein, dass es einen SOCKS5-Proxy auf **localhost**, Port 1080, verwendet. Namen werden auf der Gegenseite aufgelöst, sodass auch interne Namen funktionieren.

Ein Programm, das sich mit dem Proxy verbindet und dann nichts sagt, wird nach einigen Sekunden getrennt.

@index: dynamische Weiterleitung; SOCKS-Proxy; SOCKS5; -D; über den Server surfen

## Automatisch starten {#forwards-auto}

Schalten Sie in einer Regel **Mit Shellglow starten** ein, und diese Weiterleitung startet bei jedem Start von Shellglow von selbst. Kann sie nicht starten, etwa weil der Host nicht erreichbar ist, sagt Shellglow es Ihnen mit einer Meldung, die die Regel nennt.

Weiterleitungen laufen bei geschlossenem Fenster weiter, wenn Shellglow im Infobereich bleibt (siehe [Der Infobereich und das Schließen](#start-tray)).

Eine Weiterleitung braucht ihre Verbindung zum Host. Fragt der Host jedes Mal nach einem Passwort, fragt Shellglow Sie, wenn die Weiterleitung startet. Um ohne Nachfrage zu starten, speichern Sie das Passwort im [Tresor](#vault) oder verwenden Sie einen Schlüssel (siehe [Anmelden](#hosts-sign-in)).

Ihre Organisation kann verhindern, dass Weiterleitungen von selbst starten. Dann starten Sie sie wie gewohnt mit **Starten**.

@index: automatisch starten; Mit Shellglow starten; Autostart; Weiterleitungen beim Start

## Was Ihre Organisation begrenzen kann {#forwards-policy}

Verwaltet Ihre Organisation Shellglow, kann sie die Portweiterleitung begrenzen (siehe [Richtlinien der Organisation](#policies)):

- Sie kann die Portweiterleitung ausschalten. Beim Starten einer Weiterleitung heißt es dann, dass Ihre Organisation die Portweiterleitung ausgeschaltet hat.
- Sie kann Weiterleitungen nur an der eigenen Adresse dieses Computers erlauben. Eine Regel, die an einer anderen Adresse lauscht, wird abgelehnt, mit dem Hinweis, dass Ihre Organisation Weiterleitungen nur an der eigenen Adresse dieses Computers erlaubt. Lassen Sie die Adresse leer oder verwenden Sie 127.0.0.1, dann funktioniert es.
- Sie kann verhindern, dass Weiterleitungen mit Shellglow von selbst starten.

KI-Programme können Weiterleitungen ebenfalls starten und stoppen, aber nur, wenn Sie ihnen das Handeln erlauben (siehe [KI-Zugriff](#ai)).

@index: Richtlinie; Organisation; Weiterleitung ausgeschaltet; nur Loopback; verwaltete Einstellungen
