# Passwort-Manager {#managers}

Wenn Sie Ihre Passwörter bereits in einem Passwort-Manager aufbewahren, kann Shellglow Sie damit bei Ihren Hosts anmelden. Es funktioniert mit **1Password**, **Proton Pass**, **Passbolt**, **Bitwarden** und **KeePassXC**. LastPass und Keeper können noch nicht verbunden werden: siehe [LastPass und Keeper](#managers-others).

- Passende Logins werden angeboten, wenn Sie sich mit einem Host verbinden, und ein Host kann mit einem verknüpft werden. Siehe [Beim Verbinden angebotene Logins](#managers-logins).
- Passwörter werden nur gelesen, wenn sie gebraucht werden, nie angezeigt und erreichen nie KI-Programme.
- Ein mit einem Passwort-Manager verknüpfter Host bewahrt nur auf, wo das Passwort liegt (eine Referenz), nie das Passwort selbst.

#### Einen einschalten

Öffnen Sie **Einstellungen** und dann **Passwort-Manager** (direkt unter **Tresor**). Jeder Manager hat einen Schalter und eine Zeile, die seinen Zustand angibt:

- **Bereit. Seine Logins werden angeboten, wenn Sie sich mit einem passenden Host verbinden.**: Er funktioniert.
- **Nicht installiert**: Sein Kommandozeilenprogramm wurde nicht gefunden. Installieren Sie es und kommen Sie dann zurück.
- **Installiert, aber nicht angemeldet**: Melden Sie sich mit diesem Programm an und kommen Sie dann zurück.
- **Noch nicht verbunden**: Passbolt und Bitwarden brauchen Ihr Konto, KeePassXC Ihre Zustimmung. Klicken Sie auf **Verbinden**.

Die folgenden Seiten sagen, was jeder braucht. Ein ausgeschalteter Manager bleibt unberührt: Shellglow startet keines seiner Programme, erreicht keinen seiner Server und liest keine seiner Dateien.

#### Wie lange Passwörter behalten werden

**Passwörter aus Passwort-Managern behalten** unter **Einstellungen**, **Tresor** gibt an, wie viele Sekunden ein aus einem Manager gelesenes Passwort im Speicher bleibt, damit nicht erneut danach gefragt wird. Bei 0 (der Anfangseinstellung) wird es jedes Mal gelesen. Es wird gelöscht, wenn Shellglow sperrt oder geschlossen wird, und nirgends gespeichert.

Ihre Organisation kann festlegen, welche Manager verwendet werden dürfen, oder einen vorschreiben.

@index: Passwort-Manager; 1Password; Proton Pass; Passbolt; Bitwarden; KeePassXC; Passwörter aus Passwort-Managern behalten; Kennwortverwaltung

## 1Password {#managers-1password}

Shellglow liest aus 1Password über das eigene Kommandozeilenprogramm von 1Password, **op**, das Sie bei 1Password installieren. Shellglow meldet Sie nicht an: Das tut 1Password.

1. Installieren Sie das Kommandozeilenprogramm von 1Password (op).
2. Öffnen Sie in der 1Password-App **Einstellungen**, **Entwickler** und schalten Sie **Mit 1Password CLI integrieren** ein. Oder führen Sie **op signin** in einem Terminal aus.
3. Öffnen Sie in Shellglow **Einstellungen**, **Passwort-Manager** und schalten Sie **1Password** ein.

Wenn die Zeile **Bereit** anzeigt, werden die Logins von 1Password angeboten, wenn Sie sich mit einem Host verbinden, dessen Adresse sie enthalten. Einem Host kann auch von Hand eine Referenz gegeben werden, etwa **op://vault/item/password**.

1Password kann eine eigene Freigabe anzeigen, wenn Shellglow ein Passwort liest. Shellglow bewahrt nichts von Ihrem 1Password-Konto auf. Ihre Organisation kann einschränken, welche 1Password-Konten und -Tresore verwendet werden dürfen.

Shellglow kann op nicht mitbringen: Die Bedingungen von 1Password erlauben nicht, seine Werkzeuge weiterzugeben, und sein SDK braucht einen Teil der 1Password-App, der nicht quelloffen ist. Deshalb kommt op von 1Password, und die Zeile unter **Einstellungen** sagt, was fehlt.

@index: 1Password; op; Mit 1Password CLI integrieren; Integrate with 1Password CLI; op signin; op://

## Proton Pass {#managers-protonpass}

Shellglow liest aus Proton Pass über dessen Kommandozeilenprogramm **pass-cli**, das Sie bei Proton installieren.

1. Installieren Sie das Kommandozeilenprogramm von Proton Pass (pass-cli).
2. Führen Sie **pass-cli login** in einem Terminal aus und melden Sie sich an.
3. Öffnen Sie in Shellglow **Einstellungen**, **Passwort-Manager** und schalten Sie **Proton Pass** ein.

Das Programm von Proton Pass kann seine Logins nicht auflisten, daher werden sie beim Verbinden nicht angeboten. Seine Zeile lautet **Bereit. Es kann seine Logins nicht auflisten: Geben Sie einem Host seine Referenz (pass://…).** Geben Sie die Referenz im Feld **Referenz im Passwort-Manager** des Hosts ein: siehe [Einen Manager in einem Host verwenden](#managers-hosts).

Shellglow bewahrt nichts von Ihrem Proton-Pass-Konto auf. Ihre Organisation kann einschränken, welche Tresore verwendet werden dürfen.

#### Wenn pass-cli nicht gefunden wird

Shellglow sucht pass-cli in seinem PATH, in den Ordnern, die das Installationsprogramm von Proton verwendet (**%LOCALAPPDATA%\Programs\ProtonPass** unter Windows, **~/.local/bin** oder **/usr/local/bin** unter Linux), und im PATH, wie Ihr Konto ihn jetzt hat, sodass ein Programm, das nach dem Start von Shellglow installiert wurde, ohne Neustart gefunden wird.

Wenn Sie Proton Pass einschalten und pass-cli nicht gefunden wird, öffnet sich **Programm von Proton Pass installieren**. Es zeigt den eigenen Befehl von Proton für diesen Computer, wie ihn die [Installationsseite](https://protonpass.github.io/pass-cli/get-started/installation/) angibt:

- Windows: **Invoke-WebRequest -Uri https://proton.me/download/pass-cli/install.ps1 -OutFile install.ps1; .\install.ps1**
- Linux: **curl -fsSL https://proton.me/download/pass-cli/install.sh | bash**

**Befehl kopieren** kopiert ihn, und **Installationsseite** öffnet die Seite von Proton in Ihrem Browser. **Für mich installieren** fragt zuerst und öffnet dann einen neuen Terminal-Tab, der genau diesen Befehl ausführt (in Windows PowerShell unter Windows, in Ihrer eigenen Shell unter Linux), sodass Sie alles sehen, was er tut, und alles beantworten, was er fragt. Er lädt das Installationsprogramm von Proton von proton.me herunter und führt es mit den Rechten Ihres Kontos aus. Shellglow führt es nie unbemerkt aus. Wenn der Befehl des Tabs endet, sucht Shellglow erneut nach pass-cli; **Erneut prüfen** tut dasselbe jederzeit. Solange pass-cli fehlt, hat die Zeile von Proton Pass die Schaltfläche **Installieren**, um dies erneut zu öffnen.

Ihre Organisation kann **Für mich installieren** ausblenden; der Befehl und die Seite werden trotzdem angezeigt.

@index: Proton Pass; pass-cli; pass-cli login; pass://; Referenz; pass-cli installieren; Für mich installieren; pass-cli nicht gefunden

## Passbolt {#managers-passbolt}

Passbolt braucht keine Installation: Shellglow meldet sich selbst bei Ihrem Passbolt-Server an.

1. Schalten Sie unter **Einstellungen**, **Passwort-Manager** **Passbolt** ein und klicken Sie dann auf **Verbinden**.
2. Wählen Sie in **Passbolt verbinden** **Passbolt Cloud** oder **Selbst gehostet** und geben Sie die **Adresse** ein, unter der Sie Passbolt in Ihrem Browser öffnen (sie beginnt mit https://). Hat Ihre Organisation die Adresse festgelegt, ist sie bereits ausgefüllt.
3. Wählen Sie mit **Datei auswählen** Ihre private Schlüsseldatei: **passbolt-recovery-kit.asc** (beim Einrichten von Passbolt heruntergeladen) oder **passbolt_private.asc** (aus den Schlüsseln Ihres Profils heruntergeladen). Nicht das Account-Kit.
4. Geben Sie die **Passphrase dieses Schlüssels** ein und klicken Sie auf **Verbinden**. Ein erneuter Klick, während es läuft, bricht ab.

Der Schlüssel und seine Passphrase werden im verschlüsselten [Tresor](#vault) von Shellglow aufbewahrt, nirgends sonst. Die Anmeldung gilt nur, solange Shellglow geöffnet und entsperrt ist. Auf Ihren Passbolt-Server wird nichts geschrieben.

Konten, die bei der Anmeldung einen zweiten Schritt (MFA) verlangen, werden noch nicht unterstützt. **Konto wechseln** verbindet ein anderes.

@index: Passbolt; Passbolt verbinden; privater Schlüssel; Passphrase; passbolt-recovery-kit.asc; MFA; Zwei-Faktor

## Bitwarden {#managers-bitwarden}

Shellglow liest aus Bitwarden über das eigene Kommandozeilenprogramm von Bitwarden, **bw**. Ist es nicht installiert, öffnet **Programm holen** im Dialog die Seite von Bitwarden dazu.

1. Schalten Sie unter **Einstellungen**, **Passwort-Manager** **Bitwarden** ein und klicken Sie dann auf **Verbinden**.
2. Wählen Sie in **Bitwarden verbinden** **Bitwarden Cloud (US)**, **Bitwarden Cloud (EU)** oder **Selbst gehostet**. Für Ihren eigenen Server geben Sie seine **Adresse** ein (beginnend mit https://).
3. Geben Sie beide Teile Ihres persönlichen API-Schlüssels unter **API-Schlüssel: client_id** und **API-Schlüssel: client_secret** ein. Sie finden sie im Web-Tresor von Bitwarden unter Kontoeinstellungen > Sicherheit > Schlüssel > API-Schlüssel.
4. Geben Sie Ihr Bitwarden-**Master-Passwort** ein und klicken Sie auf **Verbinden**.

Der API-Schlüssel und das Master-Passwort werden im verschlüsselten [Tresor](#vault) von Shellglow aufbewahrt. Der Schlüssel, der Ihren Bitwarden-Tresor öffnet, bleibt nur im Speicher und wird gelöscht, wenn Shellglow sperrt.

Wenn Sie bw auch selbst verwenden: Das Verbinden meldet es von jedem anderen Konto ab und richtet es auf diesen Server aus.

@index: Bitwarden; bw; API-Schlüssel; client_id; client_secret; Bitwarden verbinden; selbst gehostet

## KeePassXC {#managers-keepassxc}

KeePassXC braucht keine weitere Installation: Shellglow spricht mit der KeePassXC-App auf diesem Computer so, wie es seine Browser-Erweiterung tut, und KeePassXC fragt Sie, bevor irgendetwas herausgegeben wird.

1. Öffnen Sie in KeePassXC **Werkzeuge > Einstellungen > Browser-Integration** und schalten Sie **Browser-Integration aktivieren** ein. Es muss kein Browser angehakt sein.
2. Öffnen Sie in Shellglow **Einstellungen**, **Passwort-Manager** und schalten Sie **KeePassXC** ein. Die Verbindung beginnt sofort.
3. KeePassXC öffnet ein eigenes Fenster und fragt, ob eine neue Verbindung erlaubt werden soll. Geben Sie ihr einen Namen, etwa Shellglow, und erlauben Sie sie.

Wenn die Zeile **Bereit** anzeigt, werden KeePassXC-Einträge, deren **URL** die Adresse eines Hosts ist, angeboten, wenn Sie sich mit diesem Host verbinden: **ssh://10.0.0.5** für Port 22 oder **ssh://10.0.0.5:2222** für einen anderen Port. KeePassXC kann in seinem eigenen Fenster **Browser-Zugriffsanfrage** noch einmal fragen, bevor es einen Eintrag herausgibt; es kann sich Ihre Antwort merken. Shellglow wartet auf diese Antwort, solange die Anmeldung geöffnet ist, und hört auf zu warten, wenn Sie die Anmeldung oder ihren Tab schließen.

- KeePassXC muss geöffnet sein. Ist seine Datenbank gesperrt, werden die Logins nicht aufgelistet, und die Anmeldung zeigt **KeePassXC ist gesperrt: Entsperren Sie es, um seine Logins zu sehen**; wenn ein mit einem Eintrag verknüpfter Host sein Passwort braucht, bittet KeePassXC Sie, es zu entsperren.
- Ein erneuter Klick auf **Verbinden**, während Shellglow bereits verbunden ist, prüft nur die Verbindung: KeePassXC wird nicht um eine zweite gebeten.
- KeePassXC kann nicht alle seine Einträge auflisten, daher lassen sie sich nicht nach Namen durchsuchen: Sie werden Host für Host abgefragt.
- Was KeePassXC Shellglow gegeben hat, um es wiederzuerkennen, wird im verschlüsselten [Tresor](#vault) von Shellglow aufbewahrt, nirgends sonst. Das Ausschalten von **KeePassXC** vergisst es. Um Shellglow den Zugriff auch in KeePassXC zu entziehen, entfernen Sie die Verbindung in den Datenbankeinstellungen von KeePassXC unter **Browser-Integration**.

KeePassXC kann auch SSH-Schlüssel an den SSH-Agenten Ihres Computers übergeben (in seinen Einstellungen unter **SSH-Agent**). Shellglow verwendet diese Schlüssel, ohne mit KeePassXC verbunden zu sein: Schalten Sie für den Host **SSH-Agent verwenden** ein. Siehe [Anmelden](#hosts-sign-in).

@index: KeePassXC; Browser-Integration; Browser-Integration aktivieren; ssh://; SSH-Agent; KeePassXC gesperrt

## LastPass und Keeper {#managers-others}

Diese können noch nicht verbunden werden.

- **LastPass**: Die Schnittstelle von LastPass für Apps verwaltet die Benutzer eines Unternehmens, nicht die Logins in seinen Tresoren. Das eigene Kommandozeilenprogramm von LastPass liest Logins, aber nicht unter Windows. Geben Sie einem Host sein Passwort bis dahin im [Tresor](#vault) von Shellglow, oder verschieben Sie Ihre SSH-Logins in einen der oben genannten Manager.
- **Keeper**: Der Secrets Manager von Keeper, aus dem Apps lesen, gibt es nur für Keeper-Business-Konten, und ein Administrator muss ihn zuerst einrichten. Für diese Konten kann er später kommen.

@index: LastPass; Keeper; Keeper Secrets Manager

## Beim Verbinden angebotene Logins {#managers-logins}

Wenn ein Host fragt, als wer Sie sich anmelden, sucht Shellglow in Ihren verbundenen Passwort-Managern nach Logins, die für die Adresse dieses Hosts gespeichert sind. Findet es welche, zeigt die Anmeldefrage sie an, zum Beispiel **Von Passbolt: Webserver (admin)**, wobei Logins für den Benutzernamen des Hosts zuerst stehen.

- Wählen Sie einen aus, um sich damit anzumelden. Das Passwort wird gelesen und an die Verbindung übergeben, ohne angezeigt zu werden.
- Schalten Sie **Diesen Host mit dem gewählten Login verknüpfen** ein, damit der Host ihn beim nächsten Mal selbst verwendet. Gespeichert wird nur, wo das Passwort liegt, nie das Passwort.
- Oder geben Sie Benutzernamen und Passwort selbst ein, unter **Oder geben Sie sie ein:**.

Adressen werden nur nach Hostname oder IP-Adresse verglichen: Benutzername, Port und Pfad in der gespeicherten Adresse spielen keine Rolle, und 10.0.0.1 passt nie zu 10.0.0.10.

1Password, Passbolt und Bitwarden können ihre Logins auflisten; Proton Pass kann es nicht. KeePassXC wird, wie oben beschrieben, nur nach der eigenen Adresse des Hosts gefragt. Listen enthalten nur Namen, werden höchstens eine Minute lang aufbewahrt und verworfen, wenn Shellglow sperrt.

@index: Logins; mit einem Passwort-Manager anmelden; Diesen Host mit dem gewählten Login verknüpfen; passende Logins; Von Passbolt

## Einen Manager in einem Host verwenden {#managers-hosts}

Im Host-Editor (siehe [Einen Host hinzufügen](#hosts-add)) kann ein Host ohne Passwort eines aus einem Passwort-Manager beziehen:

- Klicken Sie auf **Login aus einem Passwort-Manager verwenden**. Die für die Adresse des Hosts gespeicherten Logins werden aufgelistet. Um einen anderen zu finden, tippen Sie in **Alle Logins nach Namen durchsuchen**. Wählen Sie einen aus und speichern Sie dann den Host.
- Oder geben Sie unter **Weg zum Host** eine Referenz in **Referenz im Passwort-Manager** ein, etwa **op://vault/item/password** für 1Password oder **pass://share/item/field** für Proton Pass.

Von da an meldet sich der Host selbst mit diesem Login an. Ändern Sie das Passwort im Manager, verwendet Shellglow beim nächsten Mal das neue.

Von Ihrer Organisation verwaltete Hosts können nicht verknüpft werden. Ihre Organisation kann für Hosts auch nur bestimmte Manager erlauben.

@index: Referenz im Passwort-Manager; Login aus einem Passwort-Manager verwenden; Alle Logins nach Namen durchsuchen; Host-Passwort; Referenz
