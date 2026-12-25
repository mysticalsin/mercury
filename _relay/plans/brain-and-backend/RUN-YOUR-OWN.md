# Run your own Mercury server

Written for somebody who never ran a server. The commands and files named here come with tickets S9, S10 and S13 of [SERVER.md](SERVER.md); until those are done this page is the plan for them, not a working guide. Prices are list prices in US dollars, read on 23 December 2026, before tax. Look again before you pay.

## What a server is, in this case

A small computer that is always on, with one program (Mercury) and one folder with your data (`/data`). You reach it at an address like `https://mercury.yourcompany.com`. You need one of them, not several.

The company that rents it to you can technically read everything on it: notes, chats, and the keys of your AI provider and connected apps. So can anybody who gets into your account there. Only locked notes stay closed, and only until you unlock one on the server. So use two-step sign-in for the host and for GitHub.

## Choose a way

| Way | For | Cost | Work for you |
| --- | --- | --- | --- |
| A. On this Mac | Trying it out first | 0 | One button |
| B. Render, in the browser | A company of 1 to 50 people, data may be in the EU or the USA | about 7.25 a month with 1 GB of storage, about 9.50 with 10 GB | About half an hour, no command line |
| B2. Railway, in the browser | The same, a little cheaper | about 5 a month | The same, but you must switch on backups yourself, and the small plan ends at 5 GB |
| C. Fly.io in Toronto | Data must stay in Canada | about 5 to 8 a month (the exact Toronto price was not shown) | A tool to install and one script, both in Terminal. Take somebody who is used to it, or choose B |
| D. Own machine | Your IT runs it, or a Mac mini in the office | your machine and power | Your IT, or steady care by you |

My recommendation: A now. Then B in Frankfurt, unless your data has to stay in Canada, then C. Render makes a snapshot of the disk every day and keeps it for 7 days, allows only one running copy when a disk is attached (which is what Mercury needs), and everything is set up in the browser. Azure is not used for Mercury: that is Tony's rule.

Not suited: any host that offers only shared network folders for storage. The database file can be damaged there ([sqlite.org/useovernet.html](https://sqlite.org/useovernet.html)).

## Way A: try it on this Mac

1. In Mercury open Settings, Workspace, and press **Try a server on this Mac**.
2. Press Start. A one-time link appears. Open it, enter your name, a password and the name of your company.
3. Press Invite, copy the link for a second person, and open it in a private window. You are now two people.
4. Press Stop when you are done. Your data stays in the folder shown there.

No Terminal is needed, and nobody else can reach it: it listens on this Mac only.

## Way B: Render

You do steps 1, 2, 6 and 7 yourself, because they are about your account, your money and your keys.

1. Make an account at render.com with your work mail and switch on two-step sign-in. Set a spending alert if it offers one.
2. Connect GitHub and allow **only** the repository `mysticalsin/mercury`, read only. Render builds the program from it. (If you do not want a host to read the code, the finished image can be built on GitHub instead, and Render only fetches that. Say so and it is set up that way.)
3. Press New, Blueprint, and choose the repository. The file `deploy/render.yaml` fills in the rest: region Frankfurt, one copy, a 10 GB disk at `/data`, the health check, and a random secret key.
4. Wait until it says Live. The first build is slow (my guess: 10 to 20 minutes, measured in S9).
5. Your own address, if you want one. Do this now, before you invite anybody: Settings of the service, Custom Domains, enter `mercury.yourcompany.com`, and add the line it shows where your domain is managed (your IT does this in a minute). The certificate comes by itself. Then open Environment, set `MERCURY_PUBLIC_URL` to `https://mercury.yourcompany.com`, save, and wait for Live again. Without this step Mercury uses the address that Render gives. If you change the address later, everybody signs in again and old links stop working.
6. Open Logs. There is a line with a one-time link. Open it within an hour, choose your password, name the company. You are the owner. Is the link too old? Press Manual Deploy, Restart service, and open Logs again: as long as there is no owner, every start prints a new one.
7. Go to Settings, Company, Models and paste the key of your AI provider. Set the monthly limit. Or use a model of your own that runs beside the server, so that nothing leaves it: start the server with `--inside http://10.0.0.5:11434` (or `MERCURY_INSIDE`), then add it there as another server.
8. Settings, Company, Backup: write down the backup key and keep it somewhere else, for example in your password manager. Without it a backup cannot be opened. Then switch on "Keep a copy on my Mac".
9. Invite people: Settings, People, Invite, copy the link, send it to them. Make one colleague an admin, so that somebody can help when you cannot.

## Way C: Fly.io, Toronto

Steps 1 and 5 to 9 are nearly the same. In place of 2 to 4: download the project's folder, install Fly's tool and sign in with it (S9 puts the exact commands here), then run one script in that folder. It asks for the name and the region, makes a disk, pins the service to one copy that never sleeps, makes the secret key and starts it. The finished image is handed to the host, not the code. It has to be built for another kind of processor than the one in your Mac, so it is built on GitHub or takes a while here (decided in S9).

```bash
./deploy/fly.sh
```

## Way D: an own Linux machine or a Mac mini

`deploy/compose.yaml` starts two containers: Mercury, and Caddy, which looks after the certificate. The machine needs a public name, ports 80 and 443, an encrypted disk, and somebody who installs its updates. A Mac mini in the office can be reached through a tunnel; the free Cloudflare one limits an upload to 100 MB.

## What you do yourself, and only you

- Decide where the data may live, and ask your IT and data protection people before real company data goes on it. I am not a lawyer.
- Make the accounts, enter the card, accept the terms, paste the keys. Never send a key by chat or mail, and never put one into the code.
- Name a second person who can bring the server back when you are away.

## Every day, week and year

| When | What |
| --- | --- |
| Never | Nothing to do each day. The status page shows a red line when something is wrong |
| Each month | Look at the status page: disk, last backup, last test of a backup, cost of the AI model |
| At an update | Press Deploy. New code never goes live by itself. Mercury makes a backup first and changes a copy of the database, so if the new version does not start, press Rollback and the old one runs with the old data |
| Somebody leaves | Settings, People, Remove. It ends their sessions, stops their agents and hands over what is shared |
| A lost laptop | On another device: Settings, Devices, Change password, which signs out every other device. The owner can also press Settings, This server, Sign out everywhere on their own row, which ends keys for AI tools and unused links too |
| You, the owner, forgot your password | Ask the second admin for a new link. Without one: on Render open your service, press Shell, type `local-brain admin link you@yourcompany.com --data /data`, press Return and open the link it prints |
| The server is gone | See below |
| Something is broken | `docs/hosting/what-to-do.md`: symptom, button or command, what you should see |

## The server is gone, or you want to move it

You need two things: the newest backup file (in the folder on your Mac that you chose) and the backup key.

1. Make a new server: way B, steps 3 to 5, with the same address as before.
2. Open the link from Logs. On the first page choose **Restore from a backup** in place of making a new company.
3. Pick the newest file and paste the backup key.
4. Wait until it says how many people, notes, chats and files came back, and compare with the numbers on the Mac's list of backups.
5. Everybody signs in again. Model keys and connected apps are in the backup too, so nothing has to be entered twice.

Try this once before real company data goes on the server. Ticket S13 is only done when a person who has nothing but this page managed it.

## Mail, phone app, company sign-in

None of them is needed to start. Invitations are links that you send yourself. If Mercury should send mail later, a mail service with an own domain is needed (Resend is free up to 3,000 mails a month). A phone app in the App Store needs the Apple Developer Program, 99 dollars a year; the browser on the phone needs nothing. Company sign-in needs a registration that your IT makes.

## Sources for the prices and limits

[Render prices](https://render.com/pricing), [Render disks](https://render.com/docs/disks), [Railway plans](https://docs.railway.com/pricing/plans), [Railway volumes](https://docs.railway.com/reference/volumes), [Fly.io prices](https://docs.fly.io/about/pricing), [Fly.io regions](https://docs.fly.io/reference/regions), [Fly.io volumes](https://docs.fly.io/volumes/overview), [Resend prices](https://resend.com/pricing), [Cloudflare tunnel](https://developers.cloudflare.com/tunnel/get-started/), [Apple Developer Program](https://developer.apple.com/help/account/membership/program-enrollment).
