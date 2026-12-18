# Tools {#tools}

The **Tools** page holds small network checks and file helpers. Open it from the bar on the left. The tools are listed on the left; click one to use it.

Most tools work the same way:

1. Fill in the field or fields at the top. The grey text in each field says what it wants.
2. Press **Start** (or Enter in a field).
3. Read the answer in the big box underneath, where **Results appear here.**

While a tool is working, the button reads **Stop**: press it to give up. Starting another tool also stops the one before. You can select and copy the results like any text.

A few tools work differently: [Subnet calculator](#tools-subnet) has its own **Calculate** button, and [Compare files](#tools-compare-files) and [Compare folders](#tools-compare-folders) have a **Compare** button and can reach files on your servers.

Your organisation can turn off the port scanner, the network scanner and Wake-on-LAN. If it has, the tool is refused with a message. See [Rules from your organisation](#policies).

Scan only computers and networks that are yours or that you have permission to check.

@index: tools; network tools; file tools; Tools page; Stop; Start

## Port scan {#tools-ports}

**Port scan** finds which ports on a computer accept connections, that is, which services it offers.

- In the first field, type the **Host**: a name or an address.
- In the second, type the ports to try. Leave it empty to try all of them (1-65535), or give a list such as 22,80,443 or a range such as 8000-8100. You can mix both: 22,80,8000-8100.

The answer starts with the address and how long it took, then how many ports were **open**, **closed** or **silent** (silent means nothing answered, usually because a firewall drops the attempt). Then each open port is listed with the usual name of its service, when known, and how quickly it answered.

A full scan of every port can take a while; press **Stop** if you have seen enough.

@index: port scan; open ports; port scanner; services; scan host

## Network scan {#tools-network}

**Network scan** looks for the computers and devices that are switched on in a network.

Type the addresses to look through, such as:

- a whole network: 192.168.1.0/24;
- a range: 10.0.0.1-10.0.0.50, or the short form 10.0.0.1-50;
- a single address, or several of these separated by commas.

Up to 65,536 addresses can be covered at once. To find who is there, Shellglow pings each address with your system's own ping and, at the same time, tries a handful of common ports (such as 22, 80, 443, 445 and 3389). A computer that answers either way is **up**, even if it refuses the connection: a refusal also proves it is there.

Next to the addresses, choose the **Scan type**:

- **Ping scan**: only finds which computers are up. No ports are tried.
- **Fast scan**: also tries the 100 most common TCP ports on each computer found, quickly.
- **Regular scan** (the one chosen at first): tries 1,000 common TCP ports on each computer found, at a normal pace.
- **Intense scan**: tries every TCP port (1-65535) quickly, asks 13 common UDP services (such as DNS, NTP, SNMP, NetBIOS, SSDP and mDNS), reads what each open port says about itself, and guesses the system each computer runs. A small warning under the addresses reminds you that it can take a long time.

The answer says how many addresses answered, then lists each one with its hardware (MAC) address and the maker of its network card when these are known. Except for a ping scan, each computer's open ports follow, with the usual name of the service, and how many ports were **closed** or **silent**. While a scan works, the results box shows how far it has got; press **Stop** at any time.

About UDP: Shellglow sends each UDP service a question it normally answers. A port is called **open** only when an answer comes back. When the computer says nothing listens there, the port is closed and not listed. When nothing comes back at all, the port is listed as **open|filtered (no answer)**: it may be open, or a firewall may have dropped the question. Other UDP ports are not tried, because without an answer they can't be told apart.

The guess at the system comes from the ping answer (Linux and macOS usually answer with a time-to-live of 64, Windows with 128, many routers and printers with 255) or, without one, from ports only Windows opens. It is a hint, not proof.

@index: network scan; find devices; IP range; subnet scan; MAC address; who is on the network; ping scan; fast scan; regular scan; intense scan; UDP scan; scan type

## Reach test {#tools-reach}

**Reach test** checks whether a computer can be reached on a particular port, and how quickly it answers.

- In the first field, type the **Host**.
- In the second, type the port. Leave it empty to use 443 (secure web pages); use 22 to test SSH.

Shellglow tries to connect four times, a second apart. A connection that the computer refuses still counts as an answer: it means the computer is there. The answer says how many tries were answered, and the fastest, average and slowest times in milliseconds.

This test uses ordinary connections rather than the ping messages some networks block, so it works even where ping doesn't.

@index: reach test; ping; latency; is the server up; response time

## Name lookup {#tools-lookup}

**Name lookup** asks the name system (DNS) about a name or an address.

Type a **Name or address** and press **Start**.

- For a name, such as example.org, you see the addresses it points to, followed by other records it has: aliases (CNAME), mail servers (MX), name servers (NS), text records (TXT) and the zone's details (SOA). Each comes with its time to live, in seconds.
- For an address, you see the name it belongs to (PTR), if it has one.

The questions go to the first DNS server this computer is set to use.

@index: name lookup; DNS; nslookup; dig; MX record; reverse lookup

## Web timing {#tools-web}

**Web timing** measures how long a web server takes to answer, step by step.

Type an address such as http://example.org (or just example.org) and press **Start**. Shellglow asks four times, and each line shows:

- the answer's status code (200 means all is well);
- **lookup**: time to find the server's address;
- **connect**: time to connect;
- **first byte**: time until the server started answering;
- **total**: the whole time.

For addresses starting with https://, only finding and connecting to the server are timed.

@index: web timing; HTTP; response time; website speed; first byte

## Whois {#tools-whois}

**Whois** tells you who a domain name or an address is registered to, and when, as the registries record it.

Type a **Domain**, such as example.org, or an address, and press **Start**. The answer shows the text each whois server returned, under a line starting with # that names the server. Some lookups pass through more than one server, so you may see several parts.

What a registry shows varies a lot: many hide the owner's personal details.

@index: whois; domain owner; registrar; domain registration

## Wake a computer {#tools-wake}

**Wake a computer** sends a Wake-on-LAN message to switch on a computer that is asleep or off, if it is set up to allow this.

- In the first field, type the computer's hardware (MAC) address, such as AA:BB:CC:DD:EE:FF.
- In the second, you may type the network's broadcast address, such as 192.168.1.255. Leave it empty to use 255.255.255.255.

Press **Start**. The answer confirms where the message went. Shellglow can't tell whether the computer actually woke up: try a [Reach test](#tools-reach) a minute later.

The computer must have Wake-on-LAN switched on in its own settings, and usually has to be on the same network as you.

@index: wake on LAN; WOL; wake computer; magic packet; MAC address; switch on remotely

## Subnet calculator {#tools-subnet}

**Subnet calculator** works out the details of a network from its address.

- In **IP address or CIDR**, type an address with its size, such as 10.0.0.0/22, or just an address.
- If you typed a size after the slash, **Subnet mask** fills itself in and is greyed out. Otherwise type the mask, such as 255.255.252.0.

Press **Calculate**. The answer lists the network in CIDR form, its subnet mask, the network address, the first and last addresses that devices can use, the broadcast address, and how many usable addresses it has. Very small networks (a single address or a pair) show only what applies to them.

IPv6 addresses work too.

@index: subnet calculator; CIDR; subnet mask; netmask; broadcast address; IP range

## Open ports here {#tools-listening}

**Open ports here** lists the network connections of this computer, including the ports it is listening on.

There is nothing to fill in: press **Start**. Each line shows the protocol (TCP or UDP), the local address and port, the other end's address for a live connection, the connection's state, and the number of the program that owns it.

To find which program a number belongs to, look it up with [Programs running](#tools-programs).

@index: open ports here; netstat; listening ports; connections; local ports

## Programs running {#tools-programs}

**Programs running** lists the programs running on this computer.

Type part of a name in **Filter** to see only matching programs, or leave it empty to see them all, then press **Start**. Each line shows the program's number (its process id), its name, how much memory it uses, and the user it runs as.

This shows programs on this computer only. To see a server's, use its terminal.

@index: programs running; processes; task list; process id; memory use

## This computer {#tools-computer}

**This computer** shows a summary of the computer Shellglow is running on. Press **Start**; there is nothing to fill in.

You see its name, the operating system and its version, the kind of machine, the processor, the memory (with how much is free), and how long it has been running since it was last started, followed by more details the system reports.

It's handy when someone helping you asks what computer you have.

@index: this computer; system information; hardware; processor; memory; uptime

## Compare files {#tools-compare-files}

**shellglow --compare-files "a 1" "b 2"** · **shellglow --compare-folders a b**

Both paths are local and start in the folder where you ran the command unless absolute. **--compare-files** shows the two files side by side in a tab (see [Comparing files](#files-compare)); **--compare-folders** opens [Compare folders](#tools-compare-folders).

**Compare files** shows the differences between two text files, which can be on this computer or on your servers.

For each side:

1. Choose where the file is in the list above its field: **This computer**, or one of your saved SSH, SFTP, FTP, S3, WebDAV, Azure Blob Storage or Google Cloud Storage hosts.
2. Type the file's path, or press **Browse** (the folder button) to pick it.

Press **Compare**. If the files are the same, the answer is a single =. Otherwise you see the changed lines in the usual unified form: lines starting with - are only in the first file, lines with + only in the second, with a few unchanged lines around each change for context.

Files up to 16 MB can be compared. When files differ too much, a note says that some changes are shown as bigger blocks than they really are.

**Side by side** opens the same two files in a tab, one beside the other, with the lines that differ marked and keys to go from change to change. See [Comparing files](#files-compare).

@index: compare files; diff; differences; text comparison; file on server; side by side

## Compare folders {#tools-compare-folders}

**Compare folders** shows which files differ between two folders, on this computer or on your servers.

Choose a place and a folder for each side, as in [Compare files](#tools-compare-files), and press **Compare**. Each file that isn't the same on both sides is listed with a mark:

- ≠ the file is in both folders but differs;
- ← it is only in the first folder;
- → it is only in the second folder;
- ? Shellglow couldn't tell.

Files that are the same aren't listed. If everything matches, the answer is a single =.

To see what changed inside a file, compare it with [Compare files](#tools-compare-files).

@index: compare folders; folder differences; sync check; missing files

## Duplicated files {#tools-duplicates}

**Duplicated files** finds files with exactly the same content inside a folder and its subfolders, even when their names differ.

Type the **Folder** (on this computer), or press **Browse** (the folder button) to pick it, and press **Start**. Each group of identical files is shown with its size, followed by the files in it, one per line.

Empty files and anything inside .git folders are left out. Shellglow only lists the duplicates: it never deletes anything. Decide yourself which copies to keep.

@index: duplicated files; duplicate files; find duplicates; identical files; free disk space

## Find in files {#tools-find}

**Find in files** searches the text of every file in a folder and its subfolders.

- In the first field, type the **Folder** on this computer, or press **Browse** (the folder button) to pick it.
- In the second, type the **Text** to look for.

Press **Start**. Each match is shown as the file's path and line number, followed by the line itself. Upper and lower case don't matter, and the text is matched as typed (it isn't a pattern).

@index: find in files; search text; grep; search folder

## Convert text {#tools-convert}

**Convert text** shows a piece of text in several forms at once. Type the **Text** and press **Start** to see:

- **base64**: the text encoded in Base64. If what you typed was already Base64, the line below it shows it decoded;
- **hex**: each byte as two hexadecimal digits;
- **url**: the text made safe for a web address;
- **md5**, **sha1** and **sha256**: checksums of the text;
- **uuid**: a new random unique identifier, different every time.

@index: convert text; base64; hex; URL encode; checksum; SHA-256; MD5; UUID
