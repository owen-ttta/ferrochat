# Production deploy

`ferrochat-server` runs on the production host as the systemd unit
`ferrochat-server` (port 7878, localhost only) and is published through a
Cloudflare tunnel. Clients connect to `ferrochat.owenx.shop:443`
(WebSocket `wss://ferrochat.owenx.shop/ws`).

## CI/CD

`.github/workflows/deploy.yml` runs after the `CI` workflow succeeds on a push
to `main` (or manually via *Run workflow*). It builds the server in a
`rust:1-bookworm` container and pipes the gzipped binary over SSH.

Repository secrets (environment `production`):

| Secret | Value |
|---|---|
| `DEPLOY_HOST` | server address |
| `DEPLOY_USER` | SSH user |
| `DEPLOY_SSH_KEY` | private key of the deploy key |
| `DEPLOY_KNOWN_HOSTS` | `ssh-keyscan` output for the host |

On the server the deploy key is pinned to one command in `authorized_keys`:

```
command="/opt/ferrochat/deploy.sh",restrict ssh-ed25519 AAAA... ferrochat-deploy
```

so it can only upload a new binary. `remote-deploy.sh` (installed as
`/opt/ferrochat/deploy.sh`) swaps the binary, restarts the service, checks
`http://127.0.0.1:7878/` and rolls back to the previous binary if it fails.

## Server files

- `/opt/ferrochat/ferrochat-server` — binary (`.prev` = previous one)
- `/var/lib/ferrochat/` — SQLite DB and attachments (systemd `StateDirectory`)
- `/etc/systemd/system/ferrochat-server.service` — from `ferrochat-server.service`
- `/etc/ferrochat/smtp.env` — optional SMTP credentials for password-reset OTP emails

## SMTP (Forgot Password OTP)

Create `/etc/ferrochat/smtp.env` (`chmod 600`) on the server and restart `ferrochat-server`:

```env
SMTP_HOST=smtp.gmail.com
SMTP_PORT=587
SMTP_USER=your-email@gmail.com
SMTP_PASS=your-app-password
SMTP_FROM=FerroChat <your-email@gmail.com>
# Optional: starttls (default for 587), tls (default for 465), or none
SMTP_TLS=starttls
```

Logs: `journalctl -u ferrochat-server -f`
