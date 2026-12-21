# Richtlinien der Organisation {#policies}

Eine Organisation kann Shellglow für die Menschen einrichten, die es verwenden: Einstellungen für sie wählen, einige davon sperren, begrenzen, was KI-Programme tun dürfen, eine Liste von Hosts vorgeben und ihren eigenen Namen und ihr Logo hinzufügen. Diese Vorgaben heißen Richtlinien. Sie werden von einem Administrator festgelegt, nie in Shellglow selbst.

Es gibt zwei Arten:

- **Verwaltete** Richtlinien entscheiden eine Einstellung. Sie zeigt **Von Ihrer Organisation verwaltet** (oder statt „Ihrer Organisation“ deren Namen) und kann in Shellglow nicht geändert werden.
- **Empfohlene** Richtlinien wählen nur den Anfangswert. Die Einstellung zeigt **Von Ihrer Organisation empfohlen**, und Sie können sie in den **Einstellungen** weiterhin ändern. **Empfohlenen Wert verwenden** kehrt dazu zurück.

Richtlinien können für den ganzen Computer oder für eine Person gelten. Fast jede Einstellung in Shellglow kann per Richtlinie festgelegt werden, und manche, etwa die Regeln des Tresors und die Liste der erlaubten Passwort-Manager, nur per Richtlinie.

Eine Organisation kann auch ganze Funktionen ausschalten: Weiterleitungen, Snippets, Makros, Skripte und das Öffnen von Dateien über SFTP. Deren Schaltflächen sind dann ausgegraut, und die Seite oder die Schaltfläche sagt, dass es so ist und wer es entschieden hat. Was Sie gespeichert haben, bleibt erhalten.

Ein Wert, den Shellglow nicht verwenden kann (außerhalb des Bereichs, falsch geschrieben, ein zu großes Logo), wird ignoriert und als solcher aufgeführt. Er hindert Shellglow nie am Starten.

Nur eine verwaltete Richtlinie, die Updates ausschaltet, hindert Shellglow daran, sich selbst zu aktualisieren; andere Richtlinien lassen Updates unverändert. Siehe [Von Ihrer Organisation verwaltete Updates](#updates-managed).

@index: Richtlinien; Policies; Organisation; verwaltet; empfohlen; Administrator; Von Ihrer Organisation verwaltet; Gruppenrichtlinie; Group Policy

## Welcher Wert gilt {#policies-order}

Shellglow verwendet den ersten dieser Werte, der festgelegt ist:

1. Verwaltete Richtlinie für den Computer.
2. Verwaltete Richtlinie für die Person.
3. Ihre eigene Einstellung.
4. Empfohlene Richtlinie für den Computer.
5. Empfohlene Richtlinie für die Person.
6. Der Standardwert von Shellglow.

#### Beim KI-Zugriff ist es anders

Beim KI-Zugriff gilt jede festgelegte verwaltete Richtlinie gleichzeitig, und jede kann die Dinge nur strenger machen als Ihre eigene Einstellung: eine niedrigere **Höchste KI-Berechtigung**, weniger KI-Programme, Hosts, Werkzeuge oder Ordner, mehr Befehle, die die KI nie ausführen darf, oder eine kürzere Zeit, bis sich der KI-Zugriff selbst ausschaltet. Eine Richtlinie kann den KI-Zugriff ausschalten, aber nie einschalten: Das können nur Sie. Eine Regel, die sich nicht lesen lässt, schaltet den KI-Zugriff aus. Siehe [Regeln](#ai-rules).

Dasselbe gilt für das, was KI-Programme selbstständig tun:

- **Wie viel KI-Programme selbstständig tun** (ai_access.autonomy): Als Richtlinie ist das das höchste Profil, das Personen verwenden können, auch wenn sie eines vorübergehend anheben. Die Werte sind **assisted**, **semi** und **full**.
- Ein Profil vorübergehend anheben (ai_access.elevation_allowed, in den Einstellungen nicht angezeigt): Eine Richtlinie kann es verbieten, nie erlauben. **Profil höchstens anheben für (Minuten)** (ai_access.elevation_minutes) lässt sich nur verkürzen.
- Die Grenzen (ai_access.window_minutes, ai_access.max_changes_per_window, ai_access.max_changes_per_minute, ai_access.max_failures und ai_access.max_hosts): Jede lässt sich nur verkleinern.
- Wie KI-Programme arbeiten dürfen (ai_access.session_handling_allowed, in den Einstellungen nicht angezeigt): welche von **background**, **dedicated** und **ask** Personen unter **Umgang mit KI-Sitzungen** wählen können. Lassen Sie **background** weg, damit jeder Befehl angezeigt wird. Lassen Sie nur **dedicated** stehen, damit jedes Programm einen eigenen Tab erhält. Steht die Auswahl einer Person nicht in der Liste, wird die sichtbarste aufgeführte Arbeitsweise verwendet: dedicated, dann ask, dann background. Führen Sie **background** oder **dedicated** zusammen mit **ask** auf: **ask** allein lässt nichts zur Wahl, und KI-Programme können dann keine Befehle oder Snippets ausführen.
- **Meine Terminals mit KI-Programmen teilen lassen** (ai_access.share_terminals): Eine Richtlinie kann es ausschalten, nie einschalten.

Die übrigen Einstellungen für KI-Terminals (ai_terminals.handling, ai_terminals.focus_new, ai_terminals.reuse, ai_terminals.keep_open und ai_terminals.activity_marks) folgen der üblichen Reihenfolge oben. Siehe [Profile](#ai-profile), [Grenzen und Pausieren](#ai-limits) und [Wo KI-Programme arbeiten](#ai-where).

Wer den KI-Zugriff schon verwendet hat, bevor es Profile gab, und noch keines gewählt hat, arbeitet ohne Profil und ohne Grenzen. Für diese Personen gilt das höchste Profil aus einer Richtlinie sofort, und eine Grenze aus einer verwalteten Richtlinie gilt immer. Eine empfohlene gilt erst, wenn sie ein Profil wählen.

Eine empfohlene Richtlinie macht nur den Anfangswert strenger, und Sie können ihn ändern.

Einige Sicherheitslisten funktionieren genauso, etwa die SSH-Algorithmen, die Shellglow anbieten darf: Eine Richtlinie kann nur etwas daraus entfernen.

#### Werte müssen genau stimmen

Werte müssen genau so geschrieben werden, wie die Erklärung der Richtlinie sie zeigt: Schreibweise, Bindestriche, Unterstriche sowie Groß- und Kleinschreibung zählen. In einer Liste mit festen Werten führt ein einziger falscher Eintrag dazu, dass Shellglow die ganze Richtlinie ignoriert, nicht nur diesen Eintrag. Die Richtlinie ist dann wirkungslos: Was sie einschränken sollte, wird durch sie nicht eingeschränkt. Andere Richtlinien und Ihre eigenen Einstellungen gelten weiterhin, und Shellglow startet trotzdem.

Bei Claude passiert das am leichtesten:

- **Erlaubte KI-Programme** (ai_access.allowed_programs): **claude-code** ist Claude Code, und **claude** ist Claude Desktop.
- KI-Apps, die der KI-Assistent verwenden darf (ai_assist.allowed_providers): **claude_code** ist Claude Code. Claude Desktop ist dort nicht verfügbar.

Ein Beispiel: Damit nur Claude Code und Codex Shellglow über MCP erreichen, setzen Sie **Erlaubte KI-Programme** auf **claude-code** und **codex**, jeweils in einer eigenen Zeile, und schalten Sie **Assistenten im Web erlauben** (ai_access.web_allowed) aus: Die Liste schränkt Assistenten im Web nicht ein. Prüfen Sie dann, ob beide Richtlinien **Wirksam** und nicht **Ignoriert** sind: siehe [Die wirksamen Richtlinien ansehen](#policies-see).

Das schränkt den KI-Assistenten nicht ein: Er hat eine eigene Liste (ai_assist.allowed_providers) und lässt sich ausschalten (ai_assist.enabled). Programme werden an einem Schlüssel in ihren eigenen Einstellungen unterschieden, den andere von Ihnen ausgeführte Software lesen kann: Die Liste hält nicht genehmigte Programme fern, schützt aber nicht vor bösartiger Software.

Auch das Profil und die Arbeitsweisen von KI-Programmen haben feste Werte: **assisted**, **semi** und **full** für ai_access.autonomy sowie **background**, **dedicated** und **ask** für ai_access.session_handling_allowed. Ein anders geschriebener Wert, etwa semi-autonomous, führt dazu, dass Shellglow diese Richtlinie ignoriert, und dann schränkt sie nichts ein.

@index: Vorrang; Reihenfolge; welcher Wert gilt; Computerrichtlinie; Benutzerrichtlinie; Richtlinie für KI-Zugriff; nur strenger; genaue Werte; falsch geschriebene Richtlinie; claude-code; claude_code; höchstes Profil; Richtlinie für KI-Grenzen; ai_access.autonomy; ai_access.session_handling_allowed

## Unter Windows {#policies-windows}

Unter Windows werden Richtlinien in der Registrierung gespeichert:

- Verwaltet, für den Computer: **HKEY_LOCAL_MACHINE\SOFTWARE\Policies\Shellglow**.
- Verwaltet, für die Person: **HKEY_CURRENT_USER\SOFTWARE\Policies\Shellglow**.
- Empfohlen: der Schlüssel **Recommended** unter jedem dieser beiden.

Jeder Wert ist nach dem Schlüssel der Einstellung benannt (zum Beispiel **updates.check**). An und Aus sowie Zahlen sind DWORD-Werte (1 ist an, 0 ist aus); Text ist REG_SZ; eine Liste ist REG_MULTI_SZ.

Shellglow wird mit einer administrativen Vorlage geliefert, **shellglow.admx** mit ihrer englischen **.adml**, sodass Richtlinien per Gruppenrichtlinie oder Microsoft Intune festgelegt werden können, ohne die Registrierung zu bearbeiten.

#### Vorgaben aus dem Installationsprogramm

Wenn das Windows-Installationsprogramm für alle Benutzer des Computers installiert, akzeptiert es drei Eigenschaften, SHELLGLOW_UPDATES_CHECK, SHELLGLOW_AI_ACCESS und SHELLGLOW_LANGUAGE, und schreibt sie als empfohlene Richtlinie für den Computer: Jeder kann weiterhin anders wählen. Bei einer Installation für eine Person ignoriert es sie, weil ein gewöhnliches Konto keine Richtlinien schreiben kann: Legen Sie sie stattdessen per Gruppenrichtlinie fest. Eine stille Installation gilt nur für eine Person, es sei denn, die Befehlszeile enthält ALLUSERS=1.

@index: Windows-Registrierung; Registry; ADMX; ADML; Gruppenrichtlinie; Group Policy; Intune; HKEY_LOCAL_MACHINE; MSI-Eigenschaften; ALLUSERS

## Unter Linux und macOS {#policies-linux}

Unter Linux und macOS sind Richtlinien JSON-Dateien:

- Verwaltet: **/etc/shellglow/policies/managed/**, jede Datei mit der Endung **.json**.
- Empfohlen: **/etc/shellglow/policies/recommended/**, jede Datei mit der Endung **.json**.

Jede Datei enthält ein JSON-Objekt, dessen Namen die Schlüssel der Einstellungen sind, etwa **"updates.check": false**. Die Dateien werden in der Reihenfolge ihrer Namen gelesen, und eine spätere Datei hat Vorrang vor einer früheren. Eine Ausnahme sind Beschränkungen: Eine spätere Datei kann sie verschärfen, aber nie lockern. Ordnerlisten werden Name für Name verglichen; nennen Sie also in jeder dieselben Ordner. Ein JSON-Schema für diese Dateien wird mit Shellglow geliefert, um sie vor der Verteilung zu prüfen.

Diese Ordner sollten nur für Administratoren beschreibbar sein, damit niemand seine eigenen verwalteten Richtlinien ändern kann. Die Ordner und Dateien müssen root gehören, und weder ihre Gruppe noch andere Benutzer dürfen in sie schreiben. Alles andere meldet Shellglow und verwendet es nicht.

Das Flatpak liest dieselben Ordner des Computers, auf dem es läuft. Mit **flatpak override** kann man seinem eigenen Flatpak diesen Zugriff entziehen: Shellglow meldet die Richtlinien dann als nicht lesbar, kann sie aber nicht anwenden. Wo Richtlinien gelten müssen, installieren Sie stattdessen das `.deb` oder `.rpm`.

@index: Linux-Richtlinien; macOS-Richtlinien; JSON; /etc/shellglow/policies; Ordner managed; Ordner recommended

## Die wirksamen Richtlinien ansehen {#policies-see}

So sehen Sie, was Ihre Organisation entschieden hat:

1. Öffnen Sie **Einstellungen**, dann **Über**.
2. Klicken Sie auf **Richtlinien**. Die Schaltfläche ist nur vorhanden, wenn mindestens eine Richtlinie festgelegt ist.

**Richtlinien** listet jeden Wert, den eine Richtlinie festgelegt hat: seinen Schlüssel und Wert, woher er kommt (**Für diesen Computer verwaltet**, **Für Sie verwaltet**, **Für diesen Computer empfohlen** oder **Für Sie empfohlen**) und was aus ihm wurde:

- **Wirksam**: Shellglow verwendet ihn.
- **Nicht wirksam: Eine stärkere Richtlinie entscheidet**, mit der Quelle, die Vorrang hat.
- **Nicht wirksam: Sie haben einen anderen Wert gewählt**, bei einem empfohlenen Wert, den Sie geändert haben.
- **Ignoriert**, mit dem Grund, wenn der Wert nicht verwendet werden kann.

Klicken Sie auf **Zurück**, um zu **Über** zurückzukehren. Einstellungen, die eine Richtlinie entscheidet, zeigen dies auch auf den Seiten der **Einstellungen** selbst.

@index: Richtlinien; Über; wirksame Richtlinien; Wirksam; Ignoriert; Für diesen Computer verwaltet

## Name und Logo Ihrer Organisation {#policies-branding}

Eine Organisation kann Shellglow zu ihrem eigenen machen. Jedes dieser Elemente erscheint nur, wenn es festgelegt ist:

- Ihr **Name**: Er steht dann überall dort, wo Shellglow sonst **Von Ihrer Organisation verwaltet** sagt, zum Beispiel **Von Acme verwaltet**. Auch der Fenstertitel enthält ihn (**Shellglow für** Ihre Organisation).
- Eine **Akzentfarbe** anstelle der in den **Einstellungen** gewählten. Eine zu blasse, schlecht lesbare Farbe wird angepasst.
- Ein **Logo** oben in der Leiste links, anstelle des Logos von Shellglow (ein quadratisches passt am besten), ein Logo, das kurz beim Öffnen von Shellglow gezeigt wird, und eines auf der Seite **Über**.
- Ein Zusatz zum Fenstertitel.
- Ein **Hinweis**, der bei jedem Start von Shellglow gezeigt wird, mit dem Titel **Ein Hinweis Ihrer Organisation**. Muss er akzeptiert werden, bleibt er stehen, bis Sie **Akzeptieren** oder **Ablehnen und beenden** wählen; Letzteres schließt Shellglow. Auch das Schließen des Fensters lehnt ihn ab.
- Eine Willkommensnachricht, einmal bei jedem Start und auf der Seite **Über** gezeigt.
- Helpdesk-Angaben auf der Seite **Über**: ein Name, eine E-Mail-Adresse, eine Telefonnummer und eine **Helpdesk-Website**, dazu nützliche Links.

Die Seite **Über** behält immer die eigenen Zeilen von Shellglow, mit **Basiert auf Shellglow**.

Eine Organisation kann auch allen eine Liste von Hosts vorgeben, die in der Hostliste unter **Von Ihrer Organisation verwaltet** erscheint: siehe [Hosts](#hosts).

@index: Branding; Firmenname; Logo; Akzentfarbe; Helpdesk; Support; Hinweis; Willkommensnachricht; Basiert auf Shellglow
