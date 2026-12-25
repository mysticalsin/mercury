# When something is wrong

## I cannot reach the server

1. Look at the page of the host. Does it say the service runs? If not, restart it there and read the last lines of its log: a start that is refused says why, in a sentence.
2. Is the disk full? See "The disk is running full" below.
3. Nothing helps: go to "The server is gone".

## I forgot my password

The owner opens Settings, This server, and presses **New link** next to your name. You choose a new password with it, and all your devices are signed out. If the owner forgot theirs: `local-brain admin link EMAIL --data /data` on the server.

## I lost a phone or a laptop

Open Settings, Devices, and press **Sign out** next to it. If you are not sure which one it is, press **Change password**: that signs out every other device.

The owner can end everything at once: Settings, This server, **Sign out everywhere** next to their own name. Every other device and every key for AI tools ends; the window you use and your password stay.

Did an AI tool on it, such as Claude Code, have a key for Mercury? Remove that key too: Settings, Connections, next to "Manage AI tools".

## Somebody leaves the company

The owner opens Settings, This server, and presses **Switch off** next to their name. They are signed out at once, their runs and schedules stop, and their apps are disconnected. Their private things are deleted after 30 days. Their notes folder stays on the server until you delete it. Take them out of the workspace too: Settings, Workspace, the menu next to their name.

Somebody who deletes their own account (Settings, Privacy) takes their notes folder on the server with it. Backups made before still hold it until they are removed.

## An agent does something I do not want

Press Stop in its chat. For all of them at once, the owner opens Settings, Models and keys, and presses **Stop all agents**. Settings, Privacy shows what Mercury did.

## It costs too much

Settings, Models and keys, **Change limits**. Ask your model provider for a monthly limit on their side too: that one holds even if everything else fails.

## Somebody may have seen something they should not

1. The owner runs `local-brain admin sign-out-all --data /data` on the server. Everybody has to sign in again.
2. Everybody changes their password.
3. Make new keys at your model providers and connected services, and take back the old ones there.
4. Keep the log of the host and a backup from before and after. Do not delete anything yet.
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

You need the newest backup (from the folder your Mac copies them to, or one you downloaded) and the backup key.

1. Make a new, empty server the way you made the first one.
2. Open the link that makes you the owner and press **Restore from a backup**.
3. Choose the file, enter the backup key and press **Restore**. The server starts again by itself.
4. Sign in with your old password. Everybody else does the same. Links and codes made before do not work any more.
5. Look at three things you know: a chat, a file, a note. Then connect your Mac again.

What happened after that backup is lost. That is why it is made every night. If somebody left or deleted their account after it, do that again: the new server does not know about it.

## I lost the backup key

As long as the server runs, open Settings, This server, and press **Make a new key**. Older backups can only be opened with the old key.

## I lost the secret key of the server

As long as the server runs, the host still has it: look under Environment. If it is lost with the server, a restore brings back people, chats, files and notes, and the keys of model providers and apps have to be entered again.

## Regularly

- **Every week:** look at Settings, This server. Is the last backup from last night? Is there room on the disk?
- **Every three months:** restore a backup on a second, empty server, then delete that one. Look through the people: does everybody still need access?
- **Every year:** go through `questions.md` again.
