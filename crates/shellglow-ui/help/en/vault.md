# The vault {#vault}

The vault is where Shellglow keeps your secrets: the passwords you choose to remember, the private parts of your keys, and what Shellglow needs to sign in to a password manager for you. Everything in it is encrypted, and it opens only with your **master password**.

The vault is one file, kept in your own account's data folder:

- On Windows: **%APPDATA%\Shellglow\vault.sgv**.
- On Linux: **~/.local/share/shellglow/vault.sgv** (or the shellglow folder in **$XDG_DATA_HOME**, when that is a folder inside your home folder).
- On macOS: **~/Library/Application Support/Shellglow/vault.sgv**.

There is no way to point Shellglow at another vault file, and a portable copy of Shellglow keeps only its settings beside it, never your secrets.

#### Tied to your account

The vault is tied to the account you are signed in to on the computer. Part of what opens it is kept by the system for your account alone (on Windows by Windows itself, on macOS by the login keychain, on Linux by systemd or your keyring: GNOME Keyring, KWallet or KeePassXC). So a copy of the file taken to another account or another computer won't open with the master password alone, and Shellglow never asks for the password of a vault that belongs to someone else.

On macOS, that part is an item named **Shellglow vault binding** in your login keychain. After each update of Shellglow, macOS asks once for your login password before Shellglow may read it: type it and choose **Always Allow**. If you choose **Deny**, the vault stays shut; quit Shellglow and open it again to be asked again.

This also means that copying the vault file is not a backup on its own. Keep the [recovery code](#vault-recovery) safe as well.

#### The master password

Choose it when the vault is made: at least 10 characters (your organisation may ask for more). A vault whose master password is shorter still opens; only a new or changed one needs 10. No one can recover it for you, so pick one you will remember, or keep the recovery code. You can change it later in **Settings**, **Vault**: see [Vault settings](#vault-settings).

@index: vault; master password; encrypted; secrets; vault.sgv; tied to your account; backup

## Making the vault {#vault-create}

Shellglow works without a vault: hosts simply ask for their password each time. You need a vault to have passwords remembered.

To make one:

1. Open **Settings**, then **Vault**. The first line reads **No vault yet**. Press **Set up**.
2. Type a master password in **Choose a master password** and press **Continue**.
3. Type it again in **Type the master password again** and press **Create vault**.
4. Shellglow shows **Your recovery code**. Write it down or keep it in a password manager, then press **I've saved it**. See [The recovery code](#vault-recovery).
5. Shellglow offers **Unlock with a PIN**. Choose one, or close the question to go without. See [The PIN](#vault-pin).

When a password is to be saved and there is no vault yet, the message says so and has a **Set up** button that takes you through the same steps. What you typed stays in the form.

Pressing **Lock** when there is no vault yet also takes you through these steps, then locks.

On Linux, if the computer has no way to tie the vault to your account, Shellglow says so: install GNOME Keyring, KWallet or KeePassXC (with its Secret Service turned on), then try again.

@index: make a vault; set up the vault; Create vault; No vault yet

## The PIN {#vault-pin}

A PIN is a short code that unlocks Shellglow instead of the long master password. It is optional, and it belongs to your account on this computer.

- It needs at least 4 characters (letters, digits or both), or more if your organisation asks for more (up to 12). It can't be the same as the master password.
- You type it twice. If the two don't match, Shellglow asks again.
- The PIN itself is never saved. What checks it is kept inside the vault, so it can only be read once the vault is open, and it keeps working after Shellglow restarts.

Shellglow offers a PIN right after the vault is first made: **Unlock with a PIN**. You can also choose one at any time in **Settings**, **Vault**, on the **PIN** line, with **Turn on**. With a PIN, the **PIN** line has **Change**, and **Turn the PIN off** ends it straight away. All of these need the vault open.

#### When the master password is asked instead

- The first time Shellglow opens, while **Ask for the master password the first time Shellglow opens** is on (it is at first). Turned off, the PIN also opens Shellglow at start-up.
- After the hours in **Ask for the master password again after (hours)** have passed since you last typed the master password (12 at first). Typing the PIN doesn't restart them. Turn on **Never expire** to keep the PIN working; the hours are greyed out while it is on.
- After too many wrong PINs in a row (5 unless your organisation sets fewer). The screen says **Too many wrong PINs: type the master password.** Closing Shellglow doesn't give more tries.
- When the PIN is turned off, or your organisation doesn't allow one.

When the PIN can open Shellglow at start-up, Shellglow keeps a file beside the vault that only your account on this computer can use. Someone who could act as your account could try PINs against it without limit, so a longer PIN is safer. With the master password asked first, that file isn't kept.

@index: PIN; quick unlock; Unlock with a PIN; Ask for the master password again after; Never expire; Ask for the master password the first time Shellglow opens; wrong PIN; Turn on; Turn the PIN off; Change

## Unlock with your account {#vault-account}

The account you are signed in to on this computer can open the vault when Shellglow starts, so you don't type the master password. It is off until you turn it on: **Settings**, **Vault**, **Unlock with your account**, **Turn on**. Shellglow asks for the master password once more to do it.

- When Shellglow starts, the lock screen has the button **Unlock with your account**.
- After Shellglow locks, by itself or because you locked it, that button isn't there: type the PIN or the master password. After your account opened the vault, the PIN works once you have typed the master password.
- The master password always works too, and you still need it. Keep it safe.

Whoever can use your account on this computer can then start Shellglow and use what the vault holds. So can a program running as you, even while Shellglow is locked or closed. Leave it off if others use the same account, or if you leave the computer signed in and unlocked.

If your account can't open the vault any more (the computer's security chip was cleared, or your keyring was emptied), Shellglow says so and asks for the master password. Then turn **Unlock with your account** off and on again. **Turn off** ends it straight away and removes what the system kept for it. Older copies of the vault file, such as backups, can still open with your account.

The line is only there where the vault is tied to your account. It is locked where your organisation doesn't allow it, or wants the master password each time Shellglow opens.

@index: Unlock with your account; account unlock; DPAPI; keyring; start without the master password

## The lock screen {#vault-lock}

When Shellglow is locked, every window is covered by the lock screen, which says **Shellglow is locked**. Nothing behind it can be seen, typed into or reached with the keyboard or a screen reader. If you open the help from the lock screen, it starts on this page.

#### Locking

- Shellglow locks itself after a time without use: **Lock the vault after (minutes)** in **Settings**, **Vault** (15 at first, or **Never**). Only what you do counts: connections reading a password don't keep it open.
- To lock now, choose **Lock** in **Go to or run…** (**Ctrl+K**), or **Lock** in the tray menu.
- Locking your computer doesn't lock Shellglow: its own time goes on counting. To have both locked, lock Shellglow first or choose a shorter time.

Locking wipes the open vault, and passwords read from password managers, from memory.

#### Unlocking

Type your **PIN** or **Master password** in the field and press **Unlock** (or Enter). When the field asks for a PIN, **Use the master password** switches to the master password. If you forgot the master password, **Forgot it? Use the recovery code**: see [The recovery code](#vault-recovery). Wrong tries make you wait a little longer each time.

#### What carries on while locked

Connections, forwarding and servers that are already running keep running. AI programs are refused everything until you unlock. Remote screens in their own windows are covered too. What the command line asked Shellglow to open waits until you are back in.

#### Leaving the lock screen

The title bar's buttons still work, so the window can be moved, made smaller or closed. Where the vault can't be opened here, or there is no tray, the lock screen shows **Quit Shellglow**. If something is still running, **Quit Shellglow**, on the lock screen or in the tray, has to be chosen twice; the first time, the lock screen says: **Something is still running: select Quit Shellglow again to end it.** Anything **Close Shellglow?** would list counts as running (see [The system tray and closing](#start-tray)), and so do documents with changes that aren't saved. Port forwards and local servers don't count: they stop when Shellglow quits. With unsaved changes, the message instead says to unlock to save them, or to select **Quit Shellglow** again to lose them. Choosing it in the tray while something is running also shows the button on the lock screen. Closing the window never asks while Shellglow is locked. With **Quit** in **When the window is closed**, or without a tray, Shellglow quits; if something is still running, the window is made smaller instead. Otherwise the window goes to the tray.

At start-up only, if the vault can't be checked yet (for example, your keyring is still locked), **Continue without saved passwords** lets you in without it. **Lock** tries the vault again later.

@index: lock screen; lock; unlock; auto-lock; Lock the vault after; Quit Shellglow; locked; Continue without saved passwords

## The recovery code {#vault-recovery}

The recovery code is your way back into the vault if you forget the master password, or if what tied the vault to your account is lost (a new computer, a reset Windows password, a lost profile). It is 52 letters and digits, and it opens the vault on any computer.

#### When it is shown

Shellglow shows **Your recovery code** once, when the vault is made, and again whenever you make a new one. It is never shown again and Shellglow never saves it. The window closes only with **I've saved it**, so a stray click or key can't lose it.

Keep it on paper, somewhere safe, or in a password manager. Shellglow doesn't offer to save it to a file: anyone with that file and a copy of your vault could open it. There is no Copy button either, because the clipboard is shared with every program.

#### Using it on the lock screen

1. Press **Forgot it? Use the recovery code**.
2. Type the code in **Recovery code** and press **Continue**. Spaces, dashes and letter case don't matter.
3. Choose a **New master password**, then type it again in **New master password again**.

The vault opens, tied to this account again, with the new master password. **Back** returns to the master password. A recovery left half done is forgotten after two minutes.

Where the vault can't be opened (it belongs to a different account, for example), **Restore from a recovery code** does the same from the message Shellglow shows.

#### Making a new one

In **Settings**, **Vault**, press **New code** on the **Recovery code** line and type the master password. The old code stops working, and the vault's contents are encrypted again under a new key, so an old copy of the file with the old code can't read what you keep from now on.

Your organisation may turn recovery codes off. Then none is shown, and a lost master password can't be recovered.

@index: recovery code; forgot master password; I've saved it; New code; restore; Restore from a recovery code

## Vault settings {#vault-settings}

Open **Settings**, then **Vault**. With the vault open, the page starts with:

- **Master password**, with **Change**: type the master password you use now, then the new one twice. The new one replaces the old straight away.
- **Recovery code**, with **New code**: see [The recovery code](#vault-recovery).
- **PIN**, with **Turn on**, or **Change** and **Turn the PIN off**: see [The PIN](#vault-pin).

Below them:

- **Lock the vault after (minutes)**: how long without use before Shellglow locks itself, or **Never**.
- **Ask for the master password again after (hours)**: how long after the master password the PIN keeps working, and **Never expire** to keep it working.
- **Ask for the master password the first time Shellglow opens**: on at first. Off, the PIN also opens Shellglow at start-up.
- **Keep passwords from password managers**: see [Password managers](#managers).
- **Save passwords**: whether passwords typed when connecting are saved in the vault: **Ask each time**, **Always** or **Never**. When asked, the sign-in question shows **Remember this sign-in**.

A setting your organisation decides shows that it is set by them and can't be changed. Where it enforces a lock time, **Never** isn't offered.

@index: vault settings; change master password; Lock the vault after; Save passwords; Remember this sign-in

## When the vault can't be opened {#vault-problems}

Shellglow checks the vault before it asks for anything. When something is wrong, it says what, keeps the file as it is, and shows the ways forward.

- **This vault belongs to a different account**: it was made for another account or on another computer, or what tied it to your account was reset. Shellglow never asks for its password. Choose **Restore from a recovery code** to open it here, or **Create a new vault**. A new vault never deletes the old one: it is set aside, and its recovery code can still bring it back later.
- **The vault file can't be read**: it was changed or damaged. The same two choices are offered.
- **This vault was made by a newer Shellglow**: update Shellglow to open it.
- **The vault couldn't be checked**: on Linux your keyring may still be locked; on Windows, the system couldn't answer just then. Unlock the keyring, then type the master password or press **Try again** in **Settings**, **Vault**.
- On macOS, the same message can mean the login keychain didn't let Shellglow in, for example after **Deny**: quit Shellglow, open it again, and choose **Always Allow** when macOS asks. On any system it can also mean the vault file couldn't be read, for example because the disk it's on gave an error; reopening won't help then, so check that disk.
- **The vault's file is gone** while Shellglow was locked: put it back, then type the master password, or use the recovery code.

If the problem stays, see [Troubleshooting](#trouble).

@index: different account; vault damaged; vault can't be checked; newer Shellglow; keyring locked; vault problems
