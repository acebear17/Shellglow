# Port forwarding {#forwards}

Port forwarding sends network traffic through an SSH connection. It lets you **reach a service on the far side as if it were here**: a database only the server can see, a web page on an internal network, or the other way round.

On the **Forwarding** page, each forward is kept as a rule, ready to start with one click. Choose **New rule** to make one. The rule asks for:

- the kind of forward: **Local**, **Remote** or **Dynamic** (explained in the next pages);
- a **Name**, so you can recognise it;
- **Through**: the SSH host the traffic goes through;
- the addresses and ports, which depend on the kind;
- **Start with Shellglow**, to start it by itself (see [Starting automatically](#forwards-auto)).

Choose **Save**. The rule appears in the list, described in a short line such as **localhost:8080 → web → db.internal:5432**.

Click **Start** to open the tunnel. Shellglow connects to the host if it isn't connected yet, asking for a password if it needs one. While a forward runs, it has a green dot and says **Listening on port** followed by the port. Click **Stop** to close it. A forward also stops when its connection to the host ends.

Each rule also has **Duplicate** and **Remove** buttons. Click a rule to change it.

You can also make forwards while connecting: quick connect understands **-L**, **-R** and **-D**, as in **ssh -L 8080:db.internal:5432 anna@web**.

@index: port forwarding; tunnel; SSH tunnel; forwarding rule; New rule; Start; Stop

## Local forwarding {#forwards-local}

Choose **Local: open a far service here** when a service can be reached from the server but not from your computer.

For example, a database at **db.internal**, port 5432, is only reachable from the server **web**:

1. Choose **New rule**, then **Local: open a far service here**.
2. Under **Through**, choose **web**.
3. Under **Address on this computer**, leave the address empty and type a free **Port**, such as 5432 or 15432.
4. Under **Goes to**, type **db.internal** and its **Port**, 5432.
5. Choose **Save**, then **Start**.

Now point your program at **localhost** and the port you chose in step 3. Shellglow carries the traffic through **web** to the database.

When **Address on this computer** is empty, only this computer can use the forward. Typing another address of this computer would let other computers on your network use it too, and your organisation may not allow that (see [What your organisation may limit](#forwards-policy)).

@index: local forwarding; -L; reach a database; localhost; Goes to; Address on this computer

## Remote forwarding {#forwards-remote}

Choose **Remote: open a service here to the far side** to do the opposite: let the server reach a service on your side.

For example, to let the server **web** reach a test web site running on your computer at port 3000:

1. Choose **New rule**, then **Remote: open a service here to the far side**.
2. Under **Through**, choose **web**.
3. Under **Address on the server**, leave the address empty and type the **Port** the server should listen on, such as 8080. A port of 0 lets the server choose one.
4. Under **Goes to**, type **localhost** and **3000**.
5. Choose **Save**, then **Start**.

Programs on the server can now open **localhost:8080** and reach your web site.

With **Address on the server** left empty, the port is only open to the server itself. Whether other computers can reach it also depends on how the SSH server is set up.

@index: remote forwarding; reverse tunnel; -R; Address on the server; expose a local service

## Dynamic forwarding {#forwards-dynamic}

Choose **Dynamic: a SOCKS proxy** to make a proxy on your computer that sends every connection through the server. It is useful to browse an internal network as if you were sitting at the server.

1. Choose **New rule**, then **Dynamic: a SOCKS proxy**.
2. Under **Through**, choose the host.
3. Under **Address on this computer**, leave the address empty and type a **Port**, such as 1080.
4. Choose **Save**, then **Start**.

There is no **Goes to** here: each program decides where it goes. Set your browser or other program to use a SOCKS5 proxy at **localhost**, port 1080. Names are looked up on the far side, so internal names work too.

A program that connects to the proxy and then says nothing is let go after a few seconds.

@index: dynamic forwarding; SOCKS proxy; SOCKS5; -D; browse through server

## Starting automatically {#forwards-auto}

Turn on **Start with Shellglow** in a rule, and that forward starts by itself every time Shellglow starts. If it can't start, for example because the host can't be reached, Shellglow tells you with a message naming the rule.

Forwards keep running while the window is closed if Shellglow stays in the system tray (see [The system tray and closing](#start-tray)).

A forward needs its connection to the host. If the host asks for a password each time, Shellglow asks you when the forward starts. To start without being asked, keep the password in [the vault](#vault), or use a key (see [Signing in](#hosts-sign-in)).

Your organisation can stop forwards from starting by themselves. Then you start them with **Start** as usual.

@index: start automatically; Start with Shellglow; auto start; forwards at start-up

## What your organisation may limit {#forwards-policy}

If your organisation manages Shellglow, it can limit port forwarding (see [Company policies](#policies)):

- It can turn port forwarding off. Starting a forward then says that your organisation turned port forwarding off.
- It can allow forwards only on this computer's own address. A rule that listens on any other address is refused, saying your organisation only allows forwards on this computer's own address. Leave the address empty, or use 127.0.0.1, and it works.
- It can stop forwards from starting by themselves with Shellglow.

AI programs may also start and stop forwards, but only if you allow them to act (see [AI access](#ai)).

@index: policy; organisation; forwarding turned off; loopback only; managed settings
