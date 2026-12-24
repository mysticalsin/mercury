# Other places for a Mercury server

What happens after the first start is the same everywhere: see "The first hour on a new server" in `README.md`.

## Fly, for example in Toronto

You need an account at fly.io and a terminal. Each command asks before it costs anything.

1. Install their program: `brew install flyctl`. Sign in: `fly auth login`.
2. In the folder with the source of Mercury, run `deploy/fly.sh`. It asks for a name and a region (`yyz` is Toronto) and makes the app, a disk of 10 GB and the secret key.
3. Run `fly logs --app NAME` and open the link that makes you the owner.

The secret key cannot be read again at Fly. Make one yourself if you want to keep it: `openssl rand -hex 32`, then `fly secrets set MERCURY_SECRET_KEY=… --app NAME` before anybody has signed in.

An address of your own: `fly certs add mercury.example.com --app NAME`, make the entry it shows, then `fly certs check mercury.example.com --app NAME`. Set `MERCURY_PUBLIC_URL` with `fly secrets set`.

A new version: press **Back up now** in Mercury, then run `deploy/fly.sh` again. The one before: `fly releases --app NAME --image`, then `fly deploy --app NAME --image …` with the image of the earlier release.

## A machine of your own

You need a machine that is always on, with Docker, and a name on the internet that leads to it, with ports 80 and 443 open.

```
cd deploy
printf 'MERCURY_DOMAIN=mercury.example.com\nMERCURY_SECRET_KEY=%s\n' "$(openssl rand -hex 32)" > .env
docker compose up -d --build
docker compose logs mercury
```

The last command shows the link that makes you the owner. Keep `.env` in your password manager too. Caddy, which runs beside Mercury, gets the certificate by itself.

A new version: press **Back up now** in Mercury, get the new source, then `docker compose up -d --build`.

You look after this machine yourself: its updates, its firewall, and a copy of the backups somewhere else.

## Commands on the server

At Render: the page of the service, **Shell**. At Fly: `fly ssh console --app NAME`. On your own machine: put `docker compose exec mercury` in front.

- `local-brain admin people --data /data` lists who has an account.
- `local-brain admin link EMAIL --data /data` makes a link for a new password.
- `local-brain admin owner --data /data` makes a new owner link, as long as nobody is the owner.
- `local-brain admin disable EMAIL --data /data` switches somebody off, and `enable` on again.
- `local-brain admin sign-out-all --data /data` signs out every device.
- `local-brain backup now --data /data`, and `list` or `verify` in place of `now`.
