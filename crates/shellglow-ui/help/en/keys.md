# Keys and sign-ins {#keys}

The **Keys** page, called **Keys and sign-ins** at the top, gathers everything Shellglow uses to prove who you are, and the servers it has learnt to recognise. Open it from the bar on the left.

It has four parts:

- **Keys**: your SSH keys. A key signs you in without a password. See [Making a key](#keys-make) and [Importing a key](#keys-import).
- **Sign-ins**: saved user names with their passwords, which several hosts can share. See [Sign-ins](#keys-signins).
- **Known servers**: the servers whose identity you have accepted. See [Known servers](#keys-known).
- **Password managers**: whether the password managers you use are reachable. See [Password managers on this page](#keys-managers).

Secret parts, such as private keys and passwords, stay in Shellglow's encrypted vault or in your password manager. They are never shown on this page. See [The vault](#vault).

@index: keys; SSH keys; sign-ins; Keys and sign-ins; known servers; identities

## Making a key {#keys-make}

To make a new SSH key:

1. Press **New key** at the top of the **Keys** page.
2. Type a **Name**, so you can recognise it later (for example, Work laptop).
3. Pick a **Kind**: **Ed25519** (the first, and a good choice for almost everyone), **ECDSA P-256**, **ECDSA P-384**, **ECDSA P-521** or **RSA 4096**. Choose RSA only for an old server that accepts nothing else.
4. If you like, type a **Passphrase (optional)**. It locks the key, so a copy of it is useless without the passphrase.
5. Press **Make key**.

The new key appears in the **Keys** list, with its kind and its fingerprint (a short code that identifies it). Its private part goes into the vault; only the public part is kept in the open.

Next, put the key on the servers you want to sign in to: see [Putting a key on a host](#keys-send). Then choose it in the host's **Key** field: see [Adding a host](#hosts-add).

To delete a key, press **Remove** beside it. A message offers to undo this for a few moments.

@index: new key; make key; generate key; Ed25519; RSA; ECDSA; passphrase; fingerprint

## Importing a key {#keys-import}

If you already have an SSH private key file, for example one made with ssh-keygen, you can bring it in.

1. Press **Import key** at the top of the **Keys** page.
2. Choose the private key file (not the one ending in .pub).

The key takes the file's name, and its private part is stored in the vault. The original file is left where it was.

A key protected by a passphrase stays protected: Shellglow asks for the passphrase when the key is used. Because the key is locked, Shellglow can't read its public part when importing it, so its line in the list shows no fingerprint, and copying or putting its public key on a host won't work. For such a key, use the .pub file that came with it.

@index: import key; private key file; ssh-keygen; id_ed25519; id_rsa; passphrase

## Copying the public key {#keys-copy}

The public part of a key is safe to share: it is what a server needs to let the key in.

To copy it, press **Copy public key** beside the key, or simply click the key's line. The public key is now on the clipboard as one line of text, ready to paste into a server's authorized_keys file, a web control panel, or a message to the person who looks after the server.

To have Shellglow put the key on a server for you instead, see [Putting a key on a host](#keys-send).

@index: copy public key; public key; authorized_keys; clipboard; share key

## Putting a key on a host {#keys-send}

Shellglow can add a key to a server for you, so you can sign in with it from then on.

1. Press **Put on a host** beside the key.
2. In the box that opens (called **Connect**), type the name of a saved host, exactly as it appears in your host list, or its address.
3. Press OK.

Shellglow connects to that host the usual way (with its password, for example) and adds the public key to the file .ssh/authorized_keys in your home folder there. It creates the folder and file if needed, with permissions only you can read, and doesn't add the key twice. When it's done, you see **Key added to** followed by the host's name.

If the name doesn't match any saved host, nothing happens. This works for servers that use a Unix-like shell, such as Linux, BSD or macOS.

@index: put on a host; install key; copy key to server; ssh-copy-id; authorized_keys

## Sign-ins {#keys-signins}

A sign-in is a user name with its password, saved once and used by as many hosts as you like. When the password changes, you change it in one place.

To add one, press **New sign-in** and fill in:

- **Name**: what it is called in lists. If left empty, the user name is used.
- **Username**: the name to sign in with.
- **Password, or a reference such as op://vault/item/password**: either the password itself, which goes into Shellglow's vault, or a reference to where it lives in your password manager. You can leave it empty.

Press **Save**. The sign-in appears under **Sign-ins**, showing its user name. To use it, choose it in a host's **Sign-in** field (see [Adding a host](#hosts-add)).

Press **Remove** beside a sign-in to delete it; a message offers to undo. For password managers, see [Password managers](#managers).

@index: sign-ins; new sign-in; identities; saved password; username; password reference

## Known servers {#keys-known}

The first time you connect to a server, Shellglow shows its fingerprint and asks whether to trust it. When you say yes, the server is added to **Known servers**, with its name and fingerprint. Next time, Shellglow checks that the server still has the same key, which protects you from someone pretending to be it.

If a known server's key changes, Shellglow warns you and doesn't connect unless you agree. A key can change for a good reason (the server was reinstalled) or a bad one, so check with whoever runs it. See [Problems connecting](#trouble-connect).

Press **Forget** beside a server to remove it from the list; a message offers to undo. The next connection then asks again, as on the first visit. Do this when you know a server was rebuilt and its key changed.

@index: known servers; known hosts; server key; host key; fingerprint; forget server

## Password managers on this page {#keys-managers}

The **Password managers** panel at the bottom right shows each password manager that is turned on, with a tick when Shellglow can reach it and a warning sign when it can't, plus a short note saying why.

If none is set up, it says **None is set up.** and offers **Set one up in Settings**. Otherwise the button reads **Change in Settings**. Both open the password manager settings.

How to connect 1Password, Bitwarden, Passbolt and others is explained in [Password managers](#managers).

@index: password managers; 1Password; Bitwarden; Passbolt; Change in Settings
