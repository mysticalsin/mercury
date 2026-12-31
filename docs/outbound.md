# Outside addresses

Every `https` and `wss` address written into Mercury's source, what contacts it, what is sent and how to stop it.
CI runs `scripts/outbound.py`, which fails when a host appears in the source that is not on this page. The check
reads Mercury's own source and the vendored Hover engine. It does not read the code of other Rust crates and npm
packages, and it cannot see an address that is put together while Mercury runs.

Mercury has no analytics, no crash reporting and no update check. Saved diagnostics stay on the Mac until a person
shares them.

## What On-device only covers

The setting is under Mercury's mind, Connections, Models. It is **on** for a new installation. An organization can
hold it on with `onDeviceOnly` ([admin.md](admin.md)), and then nothing below is asked: it is refused.

It counts as off only when the notes folder and this Mac both remember that the person allowed cloud models. After
this version is first opened, or when a folder is opened that says so without a yes on this Mac, Mercury asks once.
Until there is an answer the setting is on.

**Air-Gapped** (Mercury mind, Enterprise, Policy & Quotas) holds it on too, for every tenant that has it, and without
an exception: nothing below is asked, it is refused. An owner or admin of the tenant switches it off, on a company
server only the owner. Mercury names who holds the setting wherever it stops something. Models and servers at
addresses that the starter of the server named count as on this computer and stay allowed. On a server with several
tenants, runs of agents follow the rule of the server's own notes folder and not that of a tenant. The status bar says
Air-Gapped only while both are locked.

| While it is on | |
|---|---|
| Stopped | Models that are not on this Mac, including Ollama's cloud models and the command line programs Claude Code, Codex, Gemini CLI and OpenCode; connected apps, tool servers and programs under Settings, Connections; account sign-ins and syncs; websites read by agents, `/browse` and schedules; agent browser windows, which are also closed when it is switched on; on a Mac, the network of commands that start afterwards |
| Asked first, once for each address | What a person does by hand: reading, refreshing or checking a page, downloading a speech or search model (the file may come from the publisher's delivery servers, which the same yes covers), contacting the company server (before notes or meetings are sent, the question says how many and to which server) |
| Not stopped | Links you open in your own browser; what a command or a local server on this Mac passes on by itself |

## How to block at the network

- Block by host name at your DNS or firewall. Mercury's own requests do not use the proxy set in macOS System
  Settings. Agent browser windows are macOS web views and follow the Mac's network settings.
- Blocking everything outbound leaves notes, meetings, search, speech recognition with a model already on the Mac,
  and a model on the Mac (Ollama, LM Studio) working.

## Talking

Nothing. Speech is recognized with Apple's on-device recognition only, and spoken with voices on the Mac. What is
said becomes a chat message, which goes wherever that chat's model is, like a typed one.

## Models

Contacted only when a person has added that provider with a key, or picked it: to check the key and list models,
and then for each answer. Sent: the key, the conversation, the agent's instructions, and the text of notes, files,
pages and tool results used for that answer.

| Provider | Host |
|---|---|
| Anthropic | `api.anthropic.com` |
| OpenAI | `api.openai.com` |
| Google Gemini | `generativelanguage.googleapis.com` |
| OpenRouter | `openrouter.ai` |
| xAI | `api.x.ai` |
| Groq | `api.groq.com` |
| DeepSeek | `api.deepseek.com` |
| Mistral | `api.mistral.ai` |

A "Custom" provider is whatever address the person types. A command line program used as a model talks to its own
maker's servers, which are not listed here.

## Model downloads

Only after a person asks for the model. Sent: an ordinary download request, no content of yours. The download may be
redirected to Hugging Face's file servers.

| What | Host |
|---|---|
| Whisper speech models, and the search model | `huggingface.co` |

## Account sign-ins and syncs (Mercury's mind, Connections)

Only after a person signs in to the account, then again on the schedule they chose. Sent: the sign-in and requests to
read. What comes back is saved as notes on this Mac.

| Account | Hosts |
|---|---|
| Google (Gmail, Calendar, Drive) | `accounts.google.com`, `oauth2.googleapis.com`, `www.googleapis.com`, `gmail.googleapis.com` |
| Microsoft 365 | `login.microsoftonline.com`, `graph.microsoft.com` |
| GitHub | `github.com`, `api.github.com` |
| Linear | `linear.app`, `api.linear.app` |
| Slack | `slack.com` |
| Notion | `api.notion.com` |

## Department server

Only after a person signs in under Mercury's mind, Enterprise, with a token. Sent: the token, the notes and meetings
the person chooses to send, searches of the department's memory, and requests for its skills and lists. No address is
built into Mercury: the person types their company's address, or the organization sets it with `enterpriseServer`.
It must use `https`, or be a server on this Mac. Before a token goes to a server that the organization did not name,
Mercury shows the address and asks. The sign-in page is `/settings` at the same address.

## Outside agents (Settings, Connected agents)

Only an agent a person added, after a yes to its address on a card. Sent: a request for the description the address
publishes, and the messages the person writes to it, each with the key pasted for that agent, if it asks for one.
The key is stored sealed, goes to that address alone and follows no redirect. No history, files or Brain go with a
message. On-device only asks before anything goes to another computer, and each request and message is in the record.

## Web pages

| What | Triggered by | Sent | Hosts |
|---|---|---|---|
| Reading a public page | A person reading or watching a website, an agent asked to read one, on schedule for watched pages | A GET with the address and the agent name `MercuryLocal/1.0`. No cookies, no sign-in | Any public `https` host |
| Agent browser window (off while on-device only is on) | The person, who opens an address in it; or an agent with Browser on, in its owner's own private chat | What a browser sends, with that agent's own cookies. An agent types and sends only as [security.md](security.md) describes | The person: any public `http` or `https` host. An agent opens `https` websites only, within the websites the workspace allows. Private, local and numeric addresses are refused to agents |
| Links you open | A click | Your default browser does it | Any |

Addresses typed by a person or built from them appear in the source as `{url}`, `{raw}`, `{value}`, `{host}`,
`{address}`, `{}` and `{}.{}`.

## Connected apps (Settings, Connections)

Nothing is contacted until a person connects an app.
When the person also switches on "Look for things that need me" for an account, Mercury reads it at most once an hour
and on "Check now", on the hosts of that app below. Connecting, checking it and each approved tool call send the
credential and the arguments of the call to the hosts in "Contacted". "Help pages" are links that open in your
browser when clicked, or are written down as the source of the connection. The person can also add their own tool
server (any `https` address) or a program on this Mac, which can reach whatever it likes. Where a row shows a part in
braces, or says "none fixed", the person types it. In the source, `{region}` stands for the choice of data region,
and those choices are the hosts in the rows.

| App | Contacted | Help pages |
|---|---|---|
| HubSpot | `api.hubapi.com` | `developers.hubspot.com` |
| Slack | `slack.com` | `docs.slack.dev` |
| Outlook | `graph.microsoft.com`, `login.microsoftonline.com` | `learn.microsoft.com` |
| Superhuman | `mcp.mail.superhuman.com` | `help.superhuman.com` |
| Gmail | `gmail.googleapis.com`, `accounts.google.com`, `oauth2.googleapis.com`, `www.googleapis.com` | `developers.google.com` |
| Notion | `mcp.notion.com` | `developers.notion.com` |
| Google Calendar | `www.googleapis.com`, `accounts.google.com`, `oauth2.googleapis.com` | `developers.google.com` |
| Stripe | `mcp.stripe.com` | `docs.stripe.com` |
| Linear | `mcp.linear.app` | `linear.app` |
| Intercom | `mcp.intercom.com`, `mcp.eu.intercom.com` | `developers.intercom.com` |
| Google Drive | `www.googleapis.com`, `accounts.google.com`, `oauth2.googleapis.com` | `developers.google.com` |
| GitHub | `api.github.com` | `docs.github.com` |
| X (Twitter) | `api.x.com` | `docs.x.com` |
| LinkedIn | `api.linkedin.com` | `learn.microsoft.com` |
| Jira | `mcp.atlassian.com` | `support.atlassian.com` |
| Jira Data Center | none fixed | `confluence.atlassian.com`, `docs.atlassian.com` |
| Confluence | `mcp.atlassian.com` | `support.atlassian.com` |
| Asana | `app.asana.com` | `developers.asana.com` |
| Attio | `mcp.attio.com` | `docs.attio.com` |
| Dropbox | `mcp.dropbox.com` | `www.dropbox.com`, `help.dropbox.com` |
| Airtable | `mcp.airtable.com` | `support.airtable.com` |
| Gong | `{company}.api.gong.io` | `us-12345.api.gong.io`, `help.gong.io` |
| Fireflies | `api.fireflies.ai` | `guide.fireflies.ai` |
| Granola | `mcp.granola.ai` | `docs.granola.ai` |
| Freshdesk | `{subdomain}.freshdesk.com` | `developers.freshdesk.com` |
| Coda | `docs.superhuman.com` | `help.superhuman.com` |
| Ashby | `mcp.ashbyhq.com` | `docs.ashbyhq.com` |
| Apollo | `mcp.apollo.io` | `docs.apollo.io` |
| Klaviyo | `mcp.klaviyo.com` | `developers.klaviyo.com` |
| SendGrid | `api.sendgrid.com`, `api.eu.sendgrid.com` | `www.twilio.com` |
| Instantly | `mcp.instantly.ai` | `help.instantly.ai` |
| Kustomer | `server.mcp.kustomerapp.com` | `help.kustomer.com` |
| Mixpanel | `mcp.mixpanel.com`, `mcp-eu.mixpanel.com`, `mcp-in.mixpanel.com` | `docs.mixpanel.com` |
| Amplitude | `mcp.amplitude.com`, `mcp.eu.amplitude.com` | `amplitude.com` |
| PostHog | `mcp.posthog.com` | `github.com` |
| Metabase | none fixed | `www.metabase.com` |
| Datadog | `mcp.datadoghq.com`, `mcp.us3.datadoghq.com`, `mcp.us5.datadoghq.com`, `mcp.datadoghq.eu`, `mcp.ap1.datadoghq.com`, `mcp.ap2.datadoghq.com`, `mcp.uk1.datadoghq.com` | `docs.datadoghq.com` |
| Expensify | `integrations.expensify.com` | `www.expensify.com` |
| Make | `mcp.make.com` | `developers.make.com` |
| Cal.com | `mcp.cal.com` | `cal.com` |
| Shortcut | `mcp.shortcut.com` | `www.shortcut.com` |
| Luma | `public-api.luma.com` | `luma.com`, `docs.luma.com` |
| Twilio | `api.twilio.com` | `www.twilio.com` |
| Discourse | none fixed | `meta.discourse.org`, `docs.discourse.org` |
| Chargebee | `{subdomain}.chargebee.com` | `apidocs.chargebee.com` |
| WooCommerce | none fixed | `woocommerce.com`, `woocommerce.github.io` |
| Recharge | `api.rechargeapps.com`, `mcp.rechargeapps.com` | `developer.rechargepayments.com`, `support.getrecharge.com` |
| Greenhouse | `mcp.greenhouse.io`, `harvest.greenhouse.io`, `auth.greenhouse.io` | `support.greenhouse.io`, `harvestdocs.greenhouse.io` |
| HiBob | `mcp.hibob.com`, `api.hibob.com` | `apidocs.hibob.com` |
| Lattice | `api.latticehq.com` | `developers.lattice.com` |
| Teamtailor | `mcp.teamtailor.com` | `support.teamtailor.com` |
| Workable | `mcp.workable.com` | `workable.readme.io` |
| Salesforce | `api.salesforce.com` | `developer.salesforce.com` |
| Calendly | `mcp.calendly.com` | `developer.calendly.com` |
| GitLab | `gitlab.com` | `docs.gitlab.com` |
| GitLab (self-managed) | none fixed | `docs.gitlab.com` |
| Front | `api2.frontapp.com` | `dev.frontapp.com` |
| SHOPLINE | `{store}.myshopline.com` | `developer.shopline.com` |
| Shopify | `{store}.myshopify.com` | `shopify.dev` |
| Brevo | `mcp.brevo.com` | `developers.brevo.com` |
| Braze | `mcp.braze.com`, `mcp.braze.eu` | `www.braze.com` |
| Customer.io | `mcp.customer.io`, `mcp-eu.customer.io` | `docs.customer.io` |
| Loops | `app.loops.so` | `loops.so` |
| Canny | `api.canny.io` | `help.canny.io` |
| Plain | `mcp.plain.com` | `help.plain.com` |
| Crisp | `api.crisp.chat` | `docs.crisp.chat` |
| Pendo | `app.pendo.io`, `us1.app.pendo.io`, `app.eu.pendo.io`, `app.jpn.pendo.io`, `app.au.pendo.io` | `support.pendo.io` |
| Grafana | `mcp.grafana.com` | `grafana.com` |
| Cloudflare | `mcp.cloudflare.com` | `developers.cloudflare.com` |
| Vercel | `api.vercel.com` | `vercel.com` |
| incident.io | `mcp.incident.io` | `docs.incident.io` |
| Telegram | `api.telegram.org` | `core.telegram.org` |
| Paddle | `mcp.paddle.com` | `developer.paddle.com` |
| Google Search Console | `www.googleapis.com`, `accounts.google.com`, `oauth2.googleapis.com` | `developers.google.com` |
| Google Analytics | `analyticsadmin.googleapis.com`, `accounts.google.com`, `oauth2.googleapis.com`, `www.googleapis.com` | `developers.google.com` |
| ActiveCampaign | `mcp.app-us1.com` | `developers.activecampaign.com` |
| Gorgias | `mcp.gorgias.com` | `docs.gorgias.com` |
| Lever | `api.lever.co` | `hire.lever.co` |
| BambooHR | `{subdomain}.bamboohr.com` | `documentation.bamboohr.com` |
| Copper | `api.copper.com` | `developer.copper.com` |
| PandaDoc | `mcp.pandadoc.com`, `mcp.pandadoc.eu` | `developers.pandadoc.com` |
| Supabase | `mcp.supabase.com` | `supabase.com` |
| Jotform | `mcp.jotform.com` | `www.jotform.com` |

## Hover

Hover sends the words it reads only to the model chosen for it (see Models). The Hover engine inside Mercury also
holds addresses of services that Mercury does not switch on: Mercury starts it without keys, in text mode, with a web
client that points at a closed port on this Mac, and its rules open no web address. This comes from reading the code;
the tests use a stand-in for the Mac.

| Unused in Mercury | Hosts |
|---|---|
| Research and web answers | `api.firecrawl.dev` |
| Voice | `api.fish.audio`, `docs.fish.audio` |
| Model sign-up help | `ollama.com`, `code.claude.com`, `developers.openai.com` |
| Opening sites by name | `calendar.google.com`, `docs.google.com`, `drive.google.com`, `mail.google.com`, `www.google.com`, `studio.youtube.com`, `www.youtube.com`, `www.linkedin.com`, `www.reddit.com`, `x.com`, `www.amazon.{suffix}`, `www.bestbuy.ca` |

## Not contacted

`schema.tauri.app` is the name of a file format in a build setting.
