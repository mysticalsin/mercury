# Running Mercury on a server

On your Mac, Mercury works for one person on one computer. A server is a second copy that is always on and that other people can reach. You need one for:

- inviting people, and rooms, files and knowledge that several people share
- Mercury on your phone
- schedules that run while your Mac sleeps

Your Mac stays as it is. Nothing moves to the server unless you send it.

## Which way

- **On your Mac.** Free, two minutes, for trying it out. Only your Mac can reach it.
- **At a host, with Render.** About 10 US dollars a month, half an hour. For a first real server.
- **At Fly, or on a machine of your own.** For somebody who has used a terminal before. The steps are in `other-hosts.md`.

This page and the three it names (`other-hosts.md`, `what-to-do.md` and `questions.md`) are in the folder `docs/hosting` of the source. Save a copy of `what-to-do.md` on your own computer now: you need it when the server cannot be reached.

None of the hosts has been tried with Mercury yet. The files for them are written and checked against their documentation. Start with invented data, and put real company data on a server only after a restore has worked once (last part of this page).

## On your Mac

1. Open Settings, Workspace. Press **Start** next to "Try a server on this Mac".
2. Open the one-time link. It makes you the owner of that server.
3. To try a second person, invite one and open their link in a private window.

It is kept apart from your own notes, agents and chats, and it stops when you quit Mercury.

## At a host, with Render

What you need: an account at render.com with a way to pay, and access to the source of Mercury on GitHub. Only you can do these two; nobody should do them for you.

The size in the file is enough for about 25 people. In a test with 25 people at work at the same time, on a Mac, the server used 173 MB of its 512 MB of memory and answered in a few hundredths of a second. For more people, or many large files, choose a larger plan in the settings of the service.

1. In Render, press **New**, then **Blueprint**, and connect the repository of Mercury.
2. In **Blueprint Path**, write `deploy/render.yaml`. Leave the field for `MERCURY_PUBLIC_URL` empty. Press **Deploy Blueprint** and wait until the service is live.
3. Open the service, then **Environment**. Copy the value of `MERCURY_SECRET_KEY` into your password manager. Without it, saved keys and sign-ins cannot be opened again. Write down beside it every setting you add here yourself later, such as `MERCURY_PUBLIC_URL`: a backup does not hold them.
4. Open **Logs** and look for the line "Open this link within one hour to become the owner of this server:". The link stands on the line under it. Open it. If the hour is over, restart the service and a new link is written.
5. Enter your email address, your name and a password of at least 12 characters, and press **Join**. Then press **Create a workspace**, give it a name and press **Create workspace**. A short setup follows: answer it or press **Skip setup**.

An address of your own, such as mercury.example.com: in Render, open **Settings**, **Custom Domains**, add it, and make the entry Render shows you at the company where you bought the name. When it is verified, set `MERCURY_PUBLIC_URL` to the full address under **Environment**, for example `https://mercury.example.com`.

## The first hour on a new server

1. **The backup key.** Open Settings, This server, and press **Show the key once**. Press **Copy** and keep it in your password manager or on paper, but not on the server. No backup can be opened without it. Keep the key and the backup files apart: whoever has both can read everything, saved keys of model providers included.
2. **Models.** Agents need one. Open Settings, Models and keys. A new server sends nothing to another computer, so first switch off **On-device only** at the top of that page.
   - For a provider in the cloud, press **Add key** next to its name.
   - For a model server of your own, press **Add a server** and enter its address. If it is in the same private network as Mercury, name that address at the host first, as `MERCURY_INSIDE`, for example `http://10.0.0.5:11434`.
   - When the model works, the same page asks whether to give it to your agents. Press **Yes, use it**, then send Mercury a message to see that it answers.
3. **Limits.** Go back to Settings, Models and keys. **Change limits** says how many runs a person and the whole server may start in a day, and how many at once. **Stop all agents** stops everything, for everybody, until you press **Let agents work again**.
4. **People.** Open Settings, Workspace, and press **Invite**. No mail is sent: you get a link that works once, and you send it yourself.
5. **Your Mac.** On the server, open Settings, Devices, and press **Get a code**. On your Mac, choose **Connect to a company** in the list of workspaces (or open Settings, Workspace, and press **Connect…**), and enter the address and the code. The company opens in a window of its own.
6. **A copy at home.** On your Mac, in the same place, switch on the copy of the backups. Once a day your Mac fetches the newest one into a folder you choose.
7. **Your phone.** Open the address in Safari, sign in, press Share, then Add to Home Screen.
8. **Your first backup.** When your first things are in, open Settings, This server, press **Back up now**, then **Download**, and keep the file somewhere that is not the server and not beside the backup key.

## New versions

Nothing is updated by itself. When you want a new version:

1. In Mercury, open Settings, This server, press **Back up now**, then **Download**, and keep the file.
2. In Render, press **Manual Deploy**, then **Deploy latest commit**. The server is away for less than a minute.
3. If something is wrong, use **Rollback** on the Deploys page. That brings back the program, not the data. For the data, take the file from step 1 and follow "The server is gone" in `what-to-do.md`: a running server is never restored over itself.

## Before real company data

- Restore a backup once, on a second server that you delete afterwards:
  1. On the first server, open Settings, This server, press **Back up now**, then **Download**.
  2. In Render, press **New**, then **Blueprint**, and choose the same repository and the same Blueprint Path again. Render makes a second service with a disk of its own and adds something to its name. Look at the list before you press **Deploy Blueprint**: it has to say that a new service is made, not that the first one is changed. The second one costs money while it exists.
  3. Open the owner link of the second server, press **Restore from a backup**, choose the file and enter the backup key. People, chats, files and notes come back, and everybody signs in again.
  4. Schedules rest on the restored server. On this practice one, do not press **Start the schedules**.
  5. Delete the second service in Render. Look at its name and its address before you do.
- Go through `questions.md` with the person who looks after data protection at your company.
- Decide who else can sign in at the host. Whoever can, can read everything on the disk.

What to do when something goes wrong is on a page of its own, `what-to-do.md`.
