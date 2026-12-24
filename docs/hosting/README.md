# Running Mercury on a server

On your Mac, Mercury works for one person on one computer. Some things need a copy that is always on and that other people can reach.

## What a server is for

- Inviting people, and joining a workspace somebody else made.
- Rooms, files and knowledge that several people share.
- Using Mercury from your phone.
- Schedules that run while your Mac sleeps.

## Try one on your Mac

Open Settings, then Workspace, and press Start next to "Try a server on this Mac". Nothing else has to be installed. Only your Mac can reach it, it is kept apart from your own notes, agents and chats, and it stops when you quit Mercury. Open the one-time link to become its owner. To try two people, use a private window for the second.

## Where it stands

It is being built. The source has a `deploy` folder with files for Render, for Fly and for a machine of your own with Caddy. None of them has been tried on a host yet, so do not put real company data on one.

## Backups

On the server, open Settings, then This server. A backup is made every night, and once a week the newest one is restored into an empty folder and counted. Press "Show the key once" and keep the key somewhere that is not the server: without it a backup cannot be opened. A new, empty server offers "Restore from a backup" on the page its owner link opens.
