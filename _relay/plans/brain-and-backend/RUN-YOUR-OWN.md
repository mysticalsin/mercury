# Run your own Mercury server

Written for somebody who never ran a server. The commands and files named here come with tickets S9, S10 and S13 of [SERVER.md](SERVER.md); until those are done this page is the plan for them, not a working guide. Prices are list prices in US dollars, read on 23 December 2026, before tax. Look again before you pay.

## What a server is, in this case

A small computer that is always on, with one program (Mercury) and one folder with your data (`/data`). You reach it at an address like `https://mercury.yourcompany.com`. You need one of them, not several.

## Choose a way

| Way | For | Cost | Work for you |
| --- | --- | --- | --- |
| A. On this Mac | Trying it out, today | 0 | One command |
| B. Render, in the browser | A company of 1 to 50 people, data may be in the EU or the USA | about 7.25 a month with 1 GB of storage, about 9.50 with 10 GB | About half an hour, no command line |
| B2. Railway, in the browser | The same, a little cheaper | about 5 a month | The same, but you must switch on backups yourself, and the small plan ends at 5 GB |
| C. Fly.io in Toronto | Data must stay in Canada | about 5 to 8 a month (the exact Toronto price was not shown) | One script, run in Terminal |
| D. Own machine | Your IT runs it, or a Mac mini in the office | your machine and power | Your IT, or steady care by you |

My recommendation: A now. Then B in Frankfurt, unless your data has to stay in Canada, then C. Render makes a snapshot of the disk every day and keeps it for 7 days, allows only one running copy when a disk is attached (which is what Mercury needs), and everything is set up in the browser. Azure is not used for Mercury: that is Tony's rule.

Not suited: any host that offers only shared network folders for storage. The database file can be damaged there ([sqlite.org/useovernet.html](https://sqlite.org/useovernet.html)).

## Way A: try it on this Mac

1. Open Terminal and run the command below. It prints a link.
2. Open the link, enter your name, a password and the name of your company.
3. Press Invite, copy the link for a second person, and open it in a private window. You are now two people.
4. Press Control C in Terminal to stop it. Your data stays in the folder.

```bash
local-brain server --data ~/Mercury-Server --public-url http://localhost:47300
```

Nobody else can reach it: it listens on this Mac only.

## Way B: Render

You do steps 1, 2, 5 and 6 yourself, because they are about your account, your money and your keys.

1. Make an account at render.com with your work mail and switch on two-step sign-in. Set a spending alert if it offers one.
2. Connect GitHub and allow **only** the repository `mysticalsin/mercury`, read only. Render builds the program from it. (If you do not want a host to read the code, the finished image can be built on GitHub instead, and Render only fetches that. Say so and it is set up that way.)
3. Press New, Blueprint, and choose the repository. The file `deploy/render.yaml` fills in the rest: region Frankfurt, one copy, a 10 GB disk at `/data`, the health check, and a random secret key.
4. Wait until it says Live. The first build is slow (my guess: 10 to 20 minutes, measured in S9).
5. Open Logs. There is a line with a one-time link. Open it within an hour, choose your password, name the company. You are the owner.
6. Go to Settings, Company, Models and paste the key of your AI provider. Set the monthly limit.
7. Your own address: Settings of the service, Custom Domains, enter `mercury.yourcompany.com`, and add the line it shows where your domain is managed (your IT does this in a minute). The certificate comes by itself.
8. Settings, Company, Backup: write down the backup key and keep it somewhere else, for example in your password manager. Without it a backup cannot be opened. Then switch on "Keep a copy on my Mac".
9. Invite people: Settings, People, Invite, copy the link, send it to them.

## Way C: Fly.io, Toronto

Steps 1, 5, 6, 8 and 9 are the same. In place of 2 to 4 you run one script in the project's folder. It asks for the name and the region, makes a disk, pins the service to one copy that never sleeps, makes the secret key and starts it. The finished image is handed to the host, not the code. It has to be built for another kind of processor than the one in your Mac, so it is built on GitHub or takes a while here (decided in S9).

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
| At an update | Press Deploy. Mercury makes a backup first and goes back by itself when the new version does not start |
| Somebody leaves | Settings, People, Remove. It ends their sessions, stops their agents and hands over what is shared |
| A lost laptop | Settings, Devices, Sign out |
| Something is broken | `docs/hosting/what-to-do.md`: symptom, button or command, what you should see |

## Mail, phone app, company sign-in

None of them is needed to start. Invitations are links that you send yourself. If Mercury should send mail later, a mail service with an own domain is needed (Resend is free up to 3,000 mails a month). A phone app in the App Store needs the Apple Developer Program, 99 dollars a year; the browser on the phone needs nothing. Company sign-in needs a registration that your IT makes.

## Sources for the prices and limits

[Render prices](https://render.com/pricing), [Render disks](https://render.com/docs/disks), [Railway plans](https://docs.railway.com/pricing/plans), [Railway volumes](https://docs.railway.com/reference/volumes), [Fly.io prices](https://docs.fly.io/about/pricing), [Fly.io regions](https://docs.fly.io/reference/regions), [Fly.io volumes](https://docs.fly.io/volumes/overview), [Resend prices](https://resend.com/pricing), [Cloudflare tunnel](https://developers.cloudflare.com/tunnel/get-started/), [Apple Developer Program](https://developer.apple.com/help/account/membership/program-enrollment).
