# When something is wrong

Where a step says to type a command on the server: at Render, open the service, press **Shell** and type it there. At Fly, run `fly ssh console --app NAME` first. On a machine of your own, put `docker compose exec mercury` in front, in the folder `deploy`.

## I cannot reach the server

1. Look at the page of the host. Does it say the service runs? If not, restart it there and read the last lines of its log: a start that is refused says why, in a sentence.
2. Is the disk full? See "The disk is running full" below.
3. Nothing helps: go to "The server is gone".

## I forgot my password

The owner opens Settings, This server, and presses **New link** next to your name. You choose a new password with it, and all your devices are signed out. If the owner forgot theirs: type `local-brain admin link EMAIL --data /data` on the server, with their own address in place of EMAIL, and open the link it prints.

## I lost a phone or a laptop

Open Settings, Devices, and press **Sign out** next to it. If you are not sure which one it is, press **Change password**: that signs out every other device.

The owner can end everything at once: Settings, This server, **Sign out everywhere** next to their own name. Every other device and every key for AI tools ends; the window you use and your password stay.

Did an AI tool on it, such as Claude Code, have a key for Mercury? Remove that key too: Settings, Connected agents, press **Open** next to "Manage AI tools", and remove the key there.

## Somebody leaves the company

The owner opens Settings, This server, and presses **Switch off** next to their name. They are signed out at once, their runs and schedules stop, and their apps are disconnected. Their private things are deleted after 30 days. Take them out of the workspace too: Settings, Workspace, the menu next to their name.

Their notes folder stays on the server, and Mercury has no button that deletes it. Whoever can type commands on the server can: `local-brain admin people --data /data` shows the folder beside everybody who is switched off, for example "notes in people/3f0c". `rm -r /data/people/3f0c` deletes that one for good. Read the address on the same line twice before you press Enter: only a backup brings the folder back.

Somebody who deletes their own account (Settings, Privacy) takes their notes folder on the server with it. Backups made before still hold it until they are removed.

## An agent does something I do not want

Press Stop in its chat. For all of them at once, the owner opens Settings, Models and keys, and presses **Stop all agents**. Nothing runs for anybody until the owner presses **Let agents work again** there. Settings, Privacy shows what Mercury did.

## It costs too much

Settings, Models and keys, **Change limits**. Ask your model provider for a monthly limit on their side too: that one holds even if everything else fails.

## Somebody may have seen something they should not

1. The owner runs `local-brain admin sign-out-all --data /data` on the server. Everybody has to sign in again.
2. Everybody changes their password: Settings, Devices, **Change password**.
3. Make new keys at your model providers and connected services, and take back the old ones there. Enter the new keys of models under Settings, Models and keys, with **Replace**. For a connected app, open it under Settings, Connections, press **Disconnect**, and connect it again. A key you saved under Settings, Secrets gets its new value with **Edit**.
4. Keep the log of the host. Under Settings, This server, press **Download** for a backup from before, and after the changes press **Back up now** and **Download** again. Do not delete anything yet.
5. Tell the person who looks after data protection the same day. In many countries there is a deadline of 72 hours.

## The disk is running full

Mercury keeps room for the next backup and 500 MB more. When a file would not leave that room free, it is refused and nothing else changes. With less than 200 MB free, nobody can add or change anything, and every page says so at the top. Signing in, deleting and emptying the trash still work.

1. Make the disk bigger at the host. That always helps.
2. Or delete files and empty the trash. Settings, Models and keys, **Room used** shows the owner how much each person takes, and **Change limits** can set the most for each person.

Settings, This server, says early when the next update would have no room for the backup it makes first. Make the disk bigger before you press Deploy.

**To be told without looking:** set `MERCURY_ALERT_URL` at the host, where the other settings are, to an address that takes a message (most chat and monitoring tools give one). Mercury sends it one short line when a backup or its check fails, and when room runs short, at most once a day each. The line holds no names and nothing of what is kept.

`/healthz` keeps answering while the disk is full, with "ok, disk low", so a host does not restart the server again and again.

## The last backup is old, or its check failed

Open Settings, This server. It says what happened. Press **Back up now**, then **Check now**. If it says there is too little room, make the disk bigger.

## The server is gone

You need the newest backup (from the folder your Mac copies them to, or one you downloaded) and the backup key. A running server is never restored over itself: you always restore onto a new, empty one, or with the server stopped (below).

1. Make a new server with steps 1 to 4 of "At a host, with Render" in the first page of this guide (`README.md`), with a new, empty disk. Do not press **Join**. If somebody already pressed it, delete that server and make another. Set again what you had set at the host yourself, such as `MERCURY_PUBLIC_URL`, `MERCURY_ALERT_URL` or `MERCURY_INSIDE`: a backup does not hold these.
2. On the page of the owner link, press **Restore from a backup**.
3. Choose the file, enter the backup key and press **Restore**. The server starts again by itself. The key you used is the backup key of the new server.
4. Sign in with the password you had when the backup was made. Everybody else does the same. A password changed since then is back to the old one: change it again.
5. Open Settings, This server, or Today. "Finish the restore" shows who can sign in. Press **Switch off** beside everybody who left since the backup was made.
6. Make again what did not come back: keys for AI tools, public pages, web addresses of schedules, invite links and codes.
7. Look at three things you know: a chat, a file, a note. Then press **Start the schedules**. Until you do, no schedule and no waiting work starts by itself.

People, chats, files, notes, pages, agents and schedules come back. Saved keys of model providers are inside the backup and come back too, so whoever has a backup and its key can use them. If either may have been seen, make new keys at your providers. What happened after the backup is lost. If somebody deleted their account after it, or left, do that again.

The new server may have a new address. With your own domain, point it at the new service and set `MERCURY_PUBLIC_URL` there. Then everybody connects their Mac again, adds the phone icon again, and the owner switches the copy of the backups on again.

## A restore is refused

- "That backup key does not open this backup.": check the key. A key made with **Make a new key** does not open older files.
- "A backup key has 32 letters and numbers. Check that all of it is there.": something is missing. Spaces and small letters do not matter.
- "This file is not a backup of a Mercury server, or it was cut off.": look whether you chose the file that ends in `.mercurybackup`, and whether the download was complete.
- "This backup is damaged or was changed, so nothing was taken from it.": take the file from the day before.
- "This backup was made by a newer version of Mercury. Update this server, then restore again.": put the latest version of Mercury on the new server first.

Nothing is changed on the server when a restore is refused.

## Restore with a command, on a machine of your own

On a new machine, first do "A machine of your own" in `other-hosts.md`: it gets the source and writes `.env` with a new `MERCURY_SECRET_KEY`. That may be a new one. Do not press **Join**.

The server has to be stopped for this, and the command asks for the backup key. In the folder `deploy`, with the backup file in it (write its name instead of FILE):

```
docker compose stop mercury
docker compose run --rm -v "$PWD:/in" mercury restore --data /data /in/FILE
docker compose up -d
```

What was on the server before is kept in the folder `before-restore` of the data. At Render and Fly, restore through the page of a new server as above.

## I lost the backup key

As long as the server runs, open Settings, This server, and press **Make a new key**. Older backups can only be opened with the old key.

## I lost the secret key of the server

As long as the server runs, the host still has it where its settings are (at Render: **Environment**). A restore does not need the old one: the new server has its own, and saved keys come back with the backup.

## Regularly

- **Every week:** look at Settings, This server. Is the last backup from last night? Is there room on the disk?
- **Every three months:** restore a backup on a second, empty server, leave its schedules resting, then delete that one. Look through the people: does everybody still need access?
- **Every year:** go through `questions.md` again.
