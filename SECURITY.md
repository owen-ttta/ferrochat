# Security

## Current security model — please read

FerroChat is young software intended for **trusted networks** (home/office LAN, a VPN
such as Tailscale/WireGuard, or behind a reverse proxy that terminates TLS).

Known limitations (tracked as issues, contributions welcome):

* **No TLS yet.** The app speaks plain `ws://` and `http://`. Passwords and messages
  are readable by anyone who can sniff the network. Don't expose port 7878 directly to
  the internet; put it behind a TLS reverse proxy (e.g. Caddy) or a VPN.
* **Sessions don't expire**, and logging out only forgets the token locally.
* **No rate limiting** on login, messages or uploads.
* **Attachments are public by URL**: anyone who knows the (random, 128-bit) file URL can
  download it without logging in.
* Passwords are hashed with **argon2** (default parameters).

## Reporting a vulnerability

Please **do not** open a public issue for security problems.
Use GitHub's private reporting instead:
<https://github.com/owen-ttta/ferrochat/security/advisories/new>

Include steps to reproduce and the impact. We'll acknowledge within a few days and
credit you in the fix unless you prefer otherwise.
