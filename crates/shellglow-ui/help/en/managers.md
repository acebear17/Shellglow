# Password managers {#managers}

If you already keep your passwords in a password manager, Shellglow can sign in to your hosts with them. It works with **1Password**, **Proton Pass**, **Passbolt**, **Bitwarden** and **KeePassXC**. LastPass and Keeper can't be connected yet: see [LastPass and Keeper](#managers-others).

- Matching logins are offered when you connect to a host, and a host can be linked to one. See [Logins offered when connecting](#managers-logins).
- Passwords are read only when they are needed, are never shown, and never reach AI programs.
- A host linked to a password manager keeps only where the password is (a reference), never the password itself.

#### Turning one on

Open **Settings**, then **Password managers** (just below **Vault**). Each manager has a switch and a line saying how it is:

- **Ready. Its logins are offered when you connect to a host they are for.**: it works.
- **Not installed**: its command-line program wasn't found. Install it, then come back.
- **Installed, but not signed in**: sign in with that program, then come back.
- **Not connected yet**: Passbolt and Bitwarden need your account, and KeePassXC your approval. Press **Connect**.

The pages below say what each one needs. A manager that is turned off is left alone: Shellglow starts none of its programs, reaches none of its servers and reads none of its files.

#### How long passwords are kept

**Keep passwords from password managers** in **Settings**, **Vault** is how many seconds a password read from a manager stays in memory, so it isn't asked for again. At 0 (the first setting) it is read each time. It is wiped when Shellglow locks or closes, and never written anywhere.

Your organisation may choose which managers can be used, or require one.

@index: password managers; 1Password; Proton Pass; Passbolt; Bitwarden; KeePassXC; Keep passwords from password managers

## 1Password {#managers-1password}

Shellglow reads from 1Password through 1Password's own command-line program, **op**, which you install from 1Password. Shellglow doesn't sign in for you: 1Password does.

1. Install the 1Password command-line program (op).
2. In the 1Password app, open **Settings**, **Developer**, and turn on **Integrate with 1Password CLI**. Or run **op signin** in a terminal.
3. In Shellglow, open **Settings**, **Password managers** and turn on **1Password**.

When the line says **Ready**, 1Password's logins are offered when you connect to a host whose address they hold. A host can also be given a reference by hand, such as **op://vault/item/password**.

1Password may show its own approval when Shellglow reads a password. Shellglow keeps nothing of your 1Password account. Your organisation can limit which 1Password accounts and vaults may be used.

Shellglow can't bring op with it: 1Password's terms don't allow its tools to be passed on, and its SDK needs a part from the 1Password app that isn't open source. So op comes from 1Password, and the line in **Settings** says what is missing.

@index: 1Password; op; Integrate with 1Password CLI; op signin; op://

## Proton Pass {#managers-protonpass}

Shellglow reads from Proton Pass through its command-line program, **pass-cli**, which you install from Proton.

1. Install the Proton Pass command-line program (pass-cli).
2. Run **pass-cli login** in a terminal and sign in.
3. In Shellglow, open **Settings**, **Password managers** and turn on **Proton Pass**.

Proton Pass's program can't list its logins, so they aren't offered when you connect. Its line says **Ready. It can't list its logins: give a host its reference (pass://…).** Type the reference in the host's **Password manager reference** field: see [Using a manager in a host](#managers-hosts).

Shellglow keeps nothing of your Proton Pass account. Your organisation can limit which vaults may be used.

#### When pass-cli isn't found

Shellglow looks for pass-cli on its PATH, in the folders Proton's installer uses (**%LOCALAPPDATA%\Programs\ProtonPass** on Windows, **~/.local/bin** or **/usr/local/bin** on Linux), and on the PATH as your account keeps it now, so a program installed after Shellglow started is found without restarting it.

If you turn on Proton Pass and pass-cli isn't found, **Install Proton Pass's program** opens. It shows Proton's own command for this computer, as its [installation page](https://protonpass.github.io/pass-cli/get-started/installation/) gives it:

- Windows: **Invoke-WebRequest -Uri https://proton.me/download/pass-cli/install.ps1 -OutFile install.ps1; .\install.ps1**
- Linux: **curl -fsSL https://proton.me/download/pass-cli/install.sh | bash**

**Copy the command** copies it, and **Installation page** opens Proton's page in your browser. **Install it for me** asks first, then opens a new terminal tab that runs exactly that command (in Windows PowerShell on Windows, in your own shell on Linux), so you see everything it does and answer anything it asks. It downloads Proton's installer from proton.me and runs it with your account's rights. Shellglow never runs it unseen. When the tab's command ends, Shellglow looks for pass-cli again; **Check again** does the same at any time. While pass-cli is missing, Proton Pass's line has **Install** to open this again.

Your organisation can hide **Install it for me**; the command and the page are still shown.

@index: Proton Pass; pass-cli; pass-cli login; pass://; reference; install pass-cli; Install it for me; pass-cli not found

## Passbolt {#managers-passbolt}

Passbolt needs nothing installed: Shellglow signs in to your Passbolt server itself.

1. In **Settings**, **Password managers**, turn on **Passbolt**, then press **Connect**.
2. In **Connect Passbolt**, choose **Passbolt Cloud** or **Self-hosted**, and type the **Address** you open Passbolt at in your browser (it starts with https://). If your organisation set the address, it is filled in already.
3. Choose your private key file with **Choose file**: **passbolt-recovery-kit.asc** (downloaded when you set up Passbolt) or **passbolt_private.asc** (downloaded from your profile's keys). Not the account kit.
4. Type the **Passphrase of that key** and press **Connect**. Pressing it again while it works stops it.

The key and its passphrase are kept in Shellglow's encrypted [vault](#vault), never anywhere else. The sign-in lasts only while Shellglow is open and unlocked. Nothing is written to your Passbolt server.

Accounts that ask for a second step (MFA) when signing in aren't supported yet. **Change account** connects another one.

@index: Passbolt; Connect Passbolt; private key; passphrase; passbolt-recovery-kit.asc; MFA

## Bitwarden {#managers-bitwarden}

Shellglow reads from Bitwarden through Bitwarden's own command-line program, **bw**. If it isn't installed, **Get the program** in the dialog opens Bitwarden's page about it.

1. In **Settings**, **Password managers**, turn on **Bitwarden**, then press **Connect**.
2. In **Connect Bitwarden**, choose **Bitwarden cloud (US)**, **Bitwarden cloud (EU)** or **Self-hosted**. For your own server, type its **Address** (starting with https://).
3. Type both parts of your personal API key in **API key: client_id** and **API key: client_secret**. You find them in Bitwarden's web vault, under Account settings > Security > Keys > API key.
4. Type your Bitwarden **Master password** and press **Connect**.

The API key and the master password are kept in Shellglow's encrypted [vault](#vault). The key that opens your Bitwarden vault stays in memory only and is wiped when Shellglow locks.

If you also use bw yourself: connecting signs it out of any other account and points it at this server.

@index: Bitwarden; bw; API key; client_id; client_secret; Connect Bitwarden; self-hosted

## KeePassXC {#managers-keepassxc}

KeePassXC needs nothing more installed: Shellglow talks to the KeePassXC app on this computer the way its browser extension does, and KeePassXC asks you before anything is given.

1. In KeePassXC, open **Tools > Settings > Browser Integration** and turn on **Enable browser integration**. No browser needs to be ticked.
2. In Shellglow, open **Settings**, **Password managers** and turn on **KeePassXC**. Connecting starts at once.
3. KeePassXC opens its own window asking whether to allow a new connection. Give it a name, such as Shellglow, and allow it.

When the line says **Ready**, KeePassXC entries whose **URL** is a host's address are offered when you connect to that host: **ssh://10.0.0.5** for port 22, or **ssh://10.0.0.5:2222** for another port. KeePassXC may ask once more, in its own **Browser Access Request** window, before it gives an entry; it can remember your answer. Shellglow waits for that answer while the sign-in is open, and stops waiting when you close the sign-in or its tab.

- KeePassXC must be open. If its database is locked, the logins aren't listed and the sign-in says **KeePassXC is locked: unlock it to see its logins**; when a host linked to an entry needs its password, KeePassXC asks you to unlock it.
- Pressing **Connect** again while Shellglow is already connected only checks the connection: KeePassXC isn't asked for a second one.
- KeePassXC can't list all its entries, so they can't be searched by name: they are asked for one host at a time.
- What KeePassXC gave Shellglow to recognise it is kept in Shellglow's encrypted [vault](#vault), nowhere else. Turning **KeePassXC** off forgets it. To take Shellglow's access away in KeePassXC too, remove the connection in KeePassXC's database settings, under **Browser Integration**.

KeePassXC can also hand SSH keys to your computer's SSH agent (its **SSH Agent** settings). Shellglow uses those keys without being connected to KeePassXC: turn on **Use the SSH agent** for the host. See [Signing in](#hosts-sign-in).

@index: KeePassXC; Browser Integration; Enable browser integration; ssh://; SSH Agent; KeePassXC locked

## LastPass and Keeper {#managers-others}

These can't be connected yet.

- **LastPass**: LastPass's interface for apps manages a company's users, not the logins in its vaults. LastPass's own command-line program reads logins, but not on Windows. Meanwhile, give a host its password in Shellglow's [vault](#vault), or move your SSH logins to a manager above.
- **Keeper**: Keeper's Secrets Manager, which apps read from, is only for Keeper Business accounts, and an administrator must set it up first. It may come later for those accounts.

@index: LastPass; Keeper; Keeper Secrets Manager

## Logins offered when connecting {#managers-logins}

When a host asks who to sign in as, Shellglow looks in your connected password managers for logins kept for that host's address. If it finds some, the sign-in question shows them, for example **From Passbolt: Web server (admin)**, with logins for the host's user name first.

- Pick one to sign in with it. The password is read and handed to the connection without being shown.
- Turn on **Link this host to the login I pick** to have the host use it by itself next time. Only where the password is kept is saved, never the password.
- Or type the user name and password yourself, below **Or type them:**.

Addresses are compared by host name or IP address alone: the user name, port and path in the saved address don't matter, and 10.0.0.1 never matches 10.0.0.10.

1Password, Passbolt and Bitwarden can list their logins; Proton Pass can't. KeePassXC is asked for the host's own address only, as above. Lists hold names only, are kept for a minute at most, and are forgotten when Shellglow locks.

@index: logins; sign in with a password manager; Link this host to the login I pick; matching logins; From Passbolt

## Using a manager in a host {#managers-hosts}

In the host editor (see [Adding a host](#hosts-add)), a host that has no password can take one from a password manager:

- Press **Use a login from a password manager**. The logins kept for the host's address are listed. To find another, type in **Search every login by name**. Pick one, then save the host.
- Or, under **Getting there**, type a reference in **Password manager reference**, such as **op://vault/item/password** for 1Password or **pass://share/item/field** for Proton Pass.

From then on the host signs in with that login by itself. If you change the password in the manager, Shellglow uses the new one next time.

Hosts managed by your organisation can't be linked. Your organisation may also allow only some managers for hosts.

@index: Password manager reference; Use a login from a password manager; Search every login by name; host password; reference
