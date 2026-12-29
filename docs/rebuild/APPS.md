# Apps a person can connect

The directory is `crates/app-directory/data/apps.json`: 83 apps with 89 ways to connect. The 27 apps marked as coming in the source list are not in it.

| How a person connects | Apps |
|---|---|
| Press Connect and sign in | 48 |
| Paste a key, a token or client credentials | 26 |
| Sign in with an app or client they registered at the vendor | 9 |

GitLab, Metabase, Greenhouse and HiBob also offer a key as a second way in, and Shopify offers two kinds of credential.

## What was checked, and what was not

Checked on 22 December 2026 with `cargo run -p app-directory --example live_check`. It uses the same directory and the same client as Mercury, sends no real credential and never registers a client. A second reader compared every address with the pages of its vendor: 76 of the 89 ways in show it word for word, and the others were checked on further pages of the same vendor or are listed below.

- For a sign-in: the server refuses a call without a token, and its metadata has a matching issuer, PKCE with S256 and a registration address. Apps that need your own client are not expected to register one.
- For a key: the request that proves a credential is refused without one.

Not checked, because it needs an account at each vendor: registering a client, signing in, renewing access, and the real answers of tools and APIs. These steps are proven against two other kinds of server:

- the mock vendor in `crates/app-directory/tests`, which can also misbehave on purpose;
- the servers published by the authors of the protocol, `@modelcontextprotocol/server-everything` 1.0.0 (over HTTP and as a local program) and the sign-in example in `@modelcontextprotocol/sdk` 1.32.3, which registers the client and accepts only tokens issued for its own address. The two tests for them are ignored by default and say how to run them.

Two apps have no result:

- **GitHub** was not asked. The network of the build machine adds a GitHub sign-in to every request, so the check would have run with a credential.
- **BambooHR** is not proven. It answers 404 for every company name that is not a customer, so the refusal can only be seen with a real one. The address and the key format come from its documentation.

Apps at a person's own address were checked against a public address of the vendor. GitLab (self-managed) was checked on gitlab.com, which runs the same software.

Documentation that did not open for an automated reader. The facts come from excerpts in search results and from the live answers below: Superhuman, Coda (now called Superhuman Docs), Recharge, Salesforce and Kustomer. Recharge also published its address in the MCP registry under its own domain. The ActiveCampaign page confirms a remote server and shows its own customers an address in Settings > Developer. The address here comes from the entry ActiveCampaign published in the MCP registry under its own domain and from its sign-in metadata. The PostHog page was read as the source file in its repository.

## What the vendor asks for first

- **An administrator has to allow it:** ActiveCampaign, Ashby, Braze, Customer.io, GitLab (depending on the group), GitLab (self-managed), Greenhouse, HiBob, incident.io, Klaviyo, Kustomer, Mixpanel (accounts created before August 2026), Pendo, Salesforce and Teamtailor. Atlassian organizations can limit which clients may connect. Datadog has a list of allowed redirect addresses and does not say whether an address on this computer needs an entry.
- **Known clients only:** HiBob lists ChatGPT, Claude and Cursor as supported. Its metadata offers registration to anyone, but nobody has signed in with Mercury yet. The API service user is the other way in.
- **A certain plan or program:** Superhuman (Business), Luma (Plus), Greenhouse (Core, Plus or Pro), Instantly (Outbound or Bundle), incident.io (Team, Pro or Enterprise), Recharge (early adopters).
- **A registered client:** Gmail, Google Calendar, Google Drive, Google Search Console, Google Analytics, Outlook, X and Salesforce have no way for an app to register itself. Dropbox has one, but its documentation admits only the clients it knows and sends everyone else to their own app.
- **Slack** only returns a sign-in to an https address, so it takes a token.
- **Vercel, Asana, BambooHR, HubSpot, Front, Gong and Lattice** have MCP servers too, but none lets an app register itself. A key or token is the shorter way.
- **Crisp, Gorgias, Instantly, Intercom and Workable** list their tools to anyone who sends any token. A list proves nothing there, so Mercury also runs one tool that only reads.
- **Luma and Loops** have MCP servers that identify a client by a public web address it owns. Mercury has none, so they take a key.

Apps on a private network address, such as GitLab on 10.0.0.5, are refused. The security rules block private addresses for every outgoing request.

## Result

| App | Way in | Address asked | Answer without a credential | As documented | Documentation |
|---|---|---|---|---|---|
| HubSpot | Private app token | `https://api.hubapi.com/` | 401 | yes | <https://developers.hubspot.com/docs/api-reference/latest/account/account-information/guide> |
| Slack | App token | `https://slack.com/api` | 200 with ok = false | yes | <https://docs.slack.dev/apis/web-api/> |
| Outlook | Sign in with your own app | `https://graph.microsoft.com/v1.0` | 401 (Bearer), published sign-in addresses match | yes | <https://learn.microsoft.com/en-us/graph/auth-v2-user> |
| Superhuman | Sign in | `https://mcp.mail.superhuman.com/mcp` | 401 that names its metadata, sign-in at mcp.auth.mail.superhuman.com, PKCE S256, registers clients | yes | <https://help.superhuman.com/hc/en-us/articles/49810745762067> |
| Gmail | Sign in with your own client | `https://gmail.googleapis.com/` | 401 (Bearer), published sign-in addresses match | yes | <https://developers.google.com/workspace/gmail/api/reference/rest/v1/users/getProfile> |
| Notion | Sign in | `https://mcp.notion.com/mcp` | 401 that names its metadata, sign-in at mcp.notion.com, PKCE S256, registers clients | yes | <https://developers.notion.com/guides/mcp/get-started-with-mcp> |
| Google Calendar | Sign in with your own client | `https://www.googleapis.com/` | 401 (Bearer), published sign-in addresses match | yes | <https://developers.google.com/workspace/calendar/api/v3/reference/calendarList/list> |
| Stripe | Sign in | `https://mcp.stripe.com/` | 401 that names its metadata, sign-in at access.stripe.com/mcp, PKCE S256, registers clients | yes | <https://docs.stripe.com/mcp> |
| Linear | Sign in | `https://mcp.linear.app/mcp` | 401 that names its metadata, sign-in at mcp.linear.app, PKCE S256, registers clients | yes | <https://linear.app/docs/mcp> |
| Intercom | Sign in | `https://mcp.intercom.com/mcp` | 401 that names its metadata, sign-in at mcp.intercom.com, PKCE S256, registers clients | yes | <https://developers.intercom.com/docs/guides/mcp> |
| Intercom | Sign in | `https://mcp.eu.intercom.com/mcp` | 401 that names its metadata, sign-in at mcp.eu.intercom.com, PKCE S256, registers clients | yes | <https://developers.intercom.com/docs/guides/mcp> |
| Google Drive | Sign in with your own client | `https://www.googleapis.com/` | 401 (Bearer), published sign-in addresses match | yes | <https://developers.google.com/workspace/drive/api/reference/rest/v3/about/get> |
| GitHub | Personal access token | `https://api.github.com/` | Not asked, see below | not checked | <https://docs.github.com/en/rest/users/users> |
| X (Twitter) | Sign in with your own app | `https://api.x.com/mcp` | 401 that names its metadata, sign-in at api.x.com, PKCE S256, your own client id | yes | <https://docs.x.com/tools/mcp> |
| LinkedIn | Access token | `https://api.linkedin.com/` | 401 | yes | <https://learn.microsoft.com/en-us/linkedin/consumer/integrations/self-serve/sign-in-with-linkedin-v2> |
| Jira | Sign in | `https://mcp.atlassian.com/v2/mcp` | 401 that names its metadata, sign-in at auth.atlassian.com/VCeDsk8ZHncYF1g234fKtc4lNipbBhu3, PKCE S256, registers clients | yes | <https://support.atlassian.com/atlassian-ai-gateway/docs/get-started-with-the-atlassian-remote-mcp-server/> |
| Jira Data Center | Personal access token | `https://jira.atlassian.com/` | 401 (OAuth) | yes | <https://docs.atlassian.com/software/jira/docs/api/REST/9.12.0/> |
| Confluence | Sign in | `https://mcp.atlassian.com/v2/mcp` | 401 that names its metadata, sign-in at auth.atlassian.com/VCeDsk8ZHncYF1g234fKtc4lNipbBhu3, PKCE S256, registers clients | yes | <https://support.atlassian.com/atlassian-ai-gateway/docs/get-started-with-the-atlassian-remote-mcp-server/> |
| Asana | Personal access token | `https://app.asana.com/api/1.0` | 401 | yes | <https://developers.asana.com/docs/personal-access-token> |
| Attio | Sign in | `https://mcp.attio.com/mcp` | 401 that names its metadata, sign-in at app.attio.com, PKCE S256, registers clients | yes | <https://docs.attio.com/mcp/overview> |
| Dropbox | Sign in with your own app | `https://mcp.dropbox.com/mcp` | 401 that names its metadata, sign-in at www.dropbox.com, PKCE S256, your own client id | yes | <https://help.dropbox.com/integrations/connect-dropbox-mcp-server> |
| Airtable | Sign in | `https://mcp.airtable.com/mcp` | 401 that names its metadata, sign-in at airtable.com/oauth2/v1, PKCE S256, registers clients | yes | <https://support.airtable.com/articles/9897799762-using-the-airtable-mcp-server> |
| Gong | API key | `https://us-12345.api.gong.io/` | 401 (Basic) | yes | <https://help.gong.io/apidocs/gong-api-overview> |
| Fireflies | Sign in | `https://api.fireflies.ai/mcp` | 401 that names its metadata, sign-in at api.fireflies.ai, PKCE S256, registers clients | yes | <https://guide.fireflies.ai/articles/8272956938> |
| Granola | Sign in | `https://mcp.granola.ai/mcp` | 401 that names its metadata, sign-in at mcp-auth.granola.ai, PKCE S256, registers clients | yes | <https://docs.granola.ai/help-center/sharing/integrations/mcp> |
| Freshdesk | API key | `https://support.freshdesk.com/` | 401 | yes | <https://developers.freshdesk.com/api/> |
| Coda | Sign in | `https://docs.superhuman.com/apis/mcp` | 401 that names its metadata, sign-in at id.superhuman.com, PKCE S256, registers clients | yes | <https://help.superhuman.com/hc/en-us/articles/46210076980365-Connect-to-the-Superhuman-Docs-MCP> |
| Ashby | Sign in | `https://mcp.ashbyhq.com/mcp/v1` | 401 that names its metadata, sign-in at mcp-auth.ashbyhq.com/oidc, PKCE S256, registers clients | yes | <https://docs.ashbyhq.com/ashby-mcp-server-beta> |
| Apollo | Sign in | `https://mcp.apollo.io/mcp` | 401 that names its metadata, sign-in at mcp.apollo.io, PKCE S256, registers clients | yes | <https://docs.apollo.io/docs/apollo-mcp> |
| Klaviyo | Sign in | `https://mcp.klaviyo.com/mcp` | 401 that names its metadata, sign-in at mcp.klaviyo.com, PKCE S256, registers clients | yes | <https://developers.klaviyo.com/en/docs/connect_to_the_klaviyo_mcp_server> |
| SendGrid | API key | `https://api.sendgrid.com/` | 401 | yes | <https://www.twilio.com/docs/sendgrid/api-reference/api-key-permissions/retrieve-a-list-of-scopes-for-which-this-user-has-access> |
| SendGrid | API key | `https://api.eu.sendgrid.com/` | 401 | yes | <https://www.twilio.com/docs/sendgrid/api-reference/api-key-permissions/retrieve-a-list-of-scopes-for-which-this-user-has-access> |
| Instantly | Sign in | `https://mcp.instantly.ai/` | 401 that names its metadata, sign-in at api.instantly.ai, PKCE S256, registers clients | yes | <https://help.instantly.ai/en/articles/12980002-instantly-mcp-model-context-protocol> |
| Kustomer | Sign in | `https://server.mcp.kustomerapp.com/mcp` | 401 that names its metadata, sign-in at server.mcp.kustomerapp.com, PKCE S256, registers clients | yes | <https://help.kustomer.com/en_us/kustomer-mcp-server-HJsPzR56ee> |
| Mixpanel | Sign in | `https://mcp.mixpanel.com/mcp` | 401 that names its metadata, sign-in at auth.mixpanel.com, PKCE S256, registers clients | yes | <https://docs.mixpanel.com/docs/mcp> |
| Mixpanel | Sign in | `https://mcp-eu.mixpanel.com/mcp` | 401 that names its metadata, sign-in at auth.mixpanel.com, PKCE S256, registers clients | yes | <https://docs.mixpanel.com/docs/mcp> |
| Mixpanel | Sign in | `https://mcp-in.mixpanel.com/mcp` | 401 that names its metadata, sign-in at auth.mixpanel.com, PKCE S256, registers clients | yes | <https://docs.mixpanel.com/docs/mcp> |
| Amplitude | Sign in | `https://mcp.amplitude.com/mcp` | 401 that names its metadata, sign-in at mcp.amplitude.com, PKCE S256, registers clients | yes | <https://amplitude.com/docs/amplitude-ai/amplitude-mcp> |
| Amplitude | Sign in | `https://mcp.eu.amplitude.com/mcp` | 401 that names its metadata, sign-in at mcp.eu.amplitude.com, PKCE S256, registers clients | yes | <https://amplitude.com/docs/amplitude-ai/amplitude-mcp> |
| PostHog | Sign in | `https://mcp.posthog.com/mcp` | 401 that names its metadata, sign-in at oauth.posthog.com, PKCE S256, registers clients | yes | <https://github.com/PostHog/posthog/blob/master/services/mcp/README.md> |
| Metabase | Sign in | `https://stats.metabase.com/api/metabase-mcp` | 401 that names its metadata, sign-in at stats.metabase.com, PKCE S256, registers clients | yes | <https://www.metabase.com/docs/latest/ai/mcp> |
| Metabase | API key | `https://stats.metabase.com/` | 401 | yes | <https://www.metabase.com/docs/latest/api> |
| Datadog | Sign in | `https://mcp.datadoghq.com/v1/mcp` | 401 that names its metadata, sign-in at mcp.datadoghq.com/v1/mcp, PKCE S256, registers clients | yes | <https://docs.datadoghq.com/mcp_server/setup/> |
| Datadog | Sign in | `https://mcp.us3.datadoghq.com/v1/mcp` | 401 that names its metadata, sign-in at mcp.us3.datadoghq.com/v1/mcp, PKCE S256, registers clients | yes | <https://docs.datadoghq.com/mcp_server/setup/> |
| Datadog | Sign in | `https://mcp.us5.datadoghq.com/v1/mcp` | 401 that names its metadata, sign-in at mcp.us5.datadoghq.com/v1/mcp, PKCE S256, registers clients | yes | <https://docs.datadoghq.com/mcp_server/setup/> |
| Datadog | Sign in | `https://mcp.datadoghq.eu/v1/mcp` | 401 that names its metadata, sign-in at mcp.datadoghq.eu/v1/mcp, PKCE S256, registers clients | yes | <https://docs.datadoghq.com/mcp_server/setup/> |
| Datadog | Sign in | `https://mcp.ap1.datadoghq.com/v1/mcp` | 401 that names its metadata, sign-in at mcp.ap1.datadoghq.com/v1/mcp, PKCE S256, registers clients | yes | <https://docs.datadoghq.com/mcp_server/setup/> |
| Datadog | Sign in | `https://mcp.ap2.datadoghq.com/v1/mcp` | 401 that names its metadata, sign-in at mcp.ap2.datadoghq.com/v1/mcp, PKCE S256, registers clients | yes | <https://docs.datadoghq.com/mcp_server/setup/> |
| Datadog | Sign in | `https://mcp.uk1.datadoghq.com/v1/mcp` | 401 that names its metadata, sign-in at mcp.uk1.datadoghq.com/v1/mcp, PKCE S256, registers clients | yes | <https://docs.datadoghq.com/mcp_server/setup/> |
| Expensify | Partner credentials | `https://integrations.expensify.com/Integration-Server/ExpensifyIntegrations` | 200 with responseCode = 403 | yes | <https://integrations.expensify.com/Integration-Server/doc/> |
| Make | Sign in | `https://mcp.make.com/v2` | 401 that names its metadata, sign-in at www.make.com/mcp-openai, PKCE S256, registers clients | yes | <https://developers.make.com/mcp-server> |
| Cal.com | Sign in | `https://mcp.cal.com/mcp` | 401 that names its metadata, sign-in at mcp.cal.com, PKCE S256, registers clients | yes | <https://cal.com/docs/mcp-server> |
| Shortcut | Sign in | `https://mcp.shortcut.com/mcp` | 401 that names its metadata, sign-in at api.app.shortcut.com, PKCE S256, registers clients | yes | <https://www.shortcut.com/help/integrations/mcp-server/> |
| Luma | API key | `https://public-api.luma.com/` | 400, 401 to a made-up key | yes | <https://docs.luma.com/reference/getting-started-with-your-api> |
| Twilio | API key | `https://api.twilio.com/` | 401 (Basic) | yes | <https://www.twilio.com/docs/usage/requests-to-twilio> |
| Discourse | API key | `https://meta.discourse.org/` | 403 | yes | <https://docs.discourse.org/> |
| Chargebee | API key | `https://acme-test.chargebee.com/` | 401 (Basic) | yes | <https://apidocs.chargebee.com/docs/api/auth> |
| WooCommerce | API key | `https://woocommerce.com/` | 401 | yes | <https://woocommerce.github.io/woocommerce-rest-api-docs/> |
| Recharge | Sign in | `https://mcp.rechargeapps.com/mcp` | 401 that names its metadata, sign-in at recharge-auth.rechargeapps.com, PKCE S256, registers clients | yes | <https://support.getrecharge.com/hc/en-us/articles/43339934359319-Recharge-Analytics-MCP-Early-Adopter-Program> |
| Greenhouse | Sign in | `https://mcp.greenhouse.io/mcp` | 401 that names its metadata, sign-in at auth.greenhouse.io, PKCE S256, registers clients | yes | <https://support.greenhouse.io/hc/en-us/articles/52096319906971-Set-up-Greenhouse-MCP-with-supported-AI-tools> |
| Greenhouse | Harvest V3 credentials | `https://harvest.greenhouse.io/` | 401, token address refuses an unknown client | yes | <https://harvestdocs.greenhouse.io/docs/authentication> |
| HiBob | Sign in | `https://mcp.hibob.com/mcp/public` | 401 that names its metadata, sign-in at mcp.hibob.com, PKCE S256, registers clients | yes | <https://apidocs.hibob.com/docs/hibob-mcp-connector> |
| HiBob | API service user | `https://api.hibob.com/v1` | 401 | yes | <https://apidocs.hibob.com/reference/authorization> |
| Lattice | API key | `https://api.latticehq.com/` | 401 (Bearer) | yes | <https://developers.lattice.com/reference/authentication> |
| Teamtailor | Sign in | `https://mcp.teamtailor.com/mcp` | 401 that names its metadata, sign-in at mcp.teamtailor.com, PKCE S256, registers clients | yes | <https://support.teamtailor.com/en/articles/15842409> |
| Workable | Sign in | `https://mcp.workable.com/mcp` | 401 that names its metadata, sign-in at mcp.workable.com, PKCE S256, registers clients | yes | <https://workable.readme.io/reference/workable-mcp-server> |
| Salesforce | Sign in with your own app | `https://api.salesforce.com/platform/mcp/v1/platform/sobject-all` | 401, sign-in at login.salesforce.com, PKCE S256, your own client id | yes | <https://developer.salesforce.com/docs/platform/hosted-mcp-servers/guide/client-connection-overview.html> |
| Salesforce | Sign in with your own app | `https://api.salesforce.com/platform/mcp/v1/sandbox/platform/sobject-all` | 401, sign-in at test.salesforce.com, PKCE S256, your own client id | yes | <https://developer.salesforce.com/docs/platform/hosted-mcp-servers/guide/client-connection-overview.html> |
| Calendly | Sign in | `https://mcp.calendly.com/` | 401 that names its metadata, sign-in at calendly.com, PKCE S256, registers clients | yes | <https://developer.calendly.com/docs/mcp/calendly-mcp-server> |
| GitLab | Sign in | `https://gitlab.com/api/v4/mcp` | 401 that names its metadata, sign-in at gitlab.com, PKCE S256, registers clients | yes | <https://docs.gitlab.com/user/model_context_protocol/mcp_server/> |
| GitLab | Access token | `https://gitlab.com/api/v4` | 401 | yes | <https://docs.gitlab.com/api/rest/authentication/> |
| GitLab (self-managed) | Sign in | `https://gitlab.com/api/v4/mcp` | 401 that names its metadata, sign-in at gitlab.com, PKCE S256, registers clients | yes | <https://docs.gitlab.com/user/model_context_protocol/mcp_server/> |
| GitLab (self-managed) | Access token | `https://gitlab.com/api/v4` | 401 | yes | <https://docs.gitlab.com/api/rest/authentication/> |
| Front | API token | `https://api2.frontapp.com/` | 401 | yes | <https://dev.frontapp.com/reference/api-token-details> |
| SHOPLINE | Private app token | `https://open001.myshopline.com/admin/openapi/v20260901` | 401 | yes | <https://developer.shopline.com/docs/admin-rest-api/store/query-store-information> |
| Shopify | App client ID and secret | `https://hydrogen-preview.myshopify.com/admin` | 401 (Basic), token address refuses an unknown client | yes | <https://shopify.dev/docs/apps/build/authentication-authorization/client-credentials-grant> |
| Shopify | Existing custom app token | `https://hydrogen-preview.myshopify.com/admin` | 401 (Basic) | yes | <https://shopify.dev/docs/apps/build/authentication-authorization/access-tokens/generate-app-access-tokens-admin> |
| Brevo | Sign in | `https://mcp.brevo.com/v1/brevo/mcp` | 401 that names its metadata, sign-in at mcp.brevo.com/oauth, PKCE S256, registers clients | yes | <https://developers.brevo.com/docs/mcp-protocol> |
| Braze | Sign in | `https://mcp.braze.com/mcp` | 401 that names its metadata, sign-in at dashboard.braze.com, PKCE S256, registers clients | yes | <https://www.braze.com/docs/user_guide/brazeai/mcp_server> |
| Braze | Sign in | `https://mcp.braze.eu/mcp` | 401 that names its metadata, sign-in at dashboard.braze.com, PKCE S256, registers clients | yes | <https://www.braze.com/docs/user_guide/brazeai/mcp_server> |
| Customer.io | Sign in | `https://mcp.customer.io/mcp` | 401 that names its metadata, sign-in at mcp.customer.io, PKCE S256, registers clients | yes | <https://docs.customer.io/ai/mcp/get-started/> |
| Customer.io | Sign in | `https://mcp-eu.customer.io/mcp` | 401 that names its metadata, sign-in at mcp-eu.customer.io, PKCE S256, registers clients | yes | <https://docs.customer.io/ai/mcp/get-started/> |
| Loops | API key | `https://app.loops.so/api/v1` | 401 | yes | <https://loops.so/docs/api-reference/api-key> |
| Canny | Sign in | `https://api.canny.io/api/mcp/v1` | 401 that names its metadata, sign-in at api.canny.io, PKCE S256, registers clients | yes | <https://help.canny.io/en/articles/13063190-canny-mcp-server> |
| Plain | Sign in | `https://mcp.plain.com/mcp` | 401 that names its metadata, sign-in at signin.auth.plain.com, PKCE S256, registers clients | yes | <https://help.plain.com/article/mcp-server> |
| Crisp | MCP server token | `https://api.crisp.chat/mcp/` | Lists 44 tools, refuses `get_website_information` | yes | <https://docs.crisp.chat/guides/mcp-server/quickstart/> |
| Pendo | Sign in | `https://app.pendo.io/mcp/v0/shttp` | 401 that names its metadata, sign-in at app.pendo.io, PKCE S256, registers clients | yes | <https://support.pendo.io/hc/en-us/articles/41102236924955-Connect-to-the-Pendo-MCP-server> |
| Pendo | Sign in | `https://us1.app.pendo.io/mcp/v0/shttp` | 401 that names its metadata, sign-in at us1.app.pendo.io, PKCE S256, registers clients | yes | <https://support.pendo.io/hc/en-us/articles/41102236924955-Connect-to-the-Pendo-MCP-server> |
| Pendo | Sign in | `https://app.eu.pendo.io/mcp/v0/shttp` | 401 that names its metadata, sign-in at app.eu.pendo.io, PKCE S256, registers clients | yes | <https://support.pendo.io/hc/en-us/articles/41102236924955-Connect-to-the-Pendo-MCP-server> |
| Pendo | Sign in | `https://app.jpn.pendo.io/mcp/v0/shttp` | 401 that names its metadata, sign-in at app.jpn.pendo.io, PKCE S256, registers clients | yes | <https://support.pendo.io/hc/en-us/articles/41102236924955-Connect-to-the-Pendo-MCP-server> |
| Pendo | Sign in | `https://app.au.pendo.io/mcp/v0/shttp` | 401 that names its metadata, sign-in at app.au.pendo.io, PKCE S256, registers clients | yes | <https://support.pendo.io/hc/en-us/articles/41102236924955-Connect-to-the-Pendo-MCP-server> |
| Grafana | Sign in | `https://mcp.grafana.com/mcp` | 401 that names its metadata, sign-in at mcp.grafana.com/mcp, PKCE S256, registers clients | yes | <https://grafana.com/docs/grafana-cloud/ai-tools/mcp-servers/cloud-mcp/> |
| Cloudflare | Sign in | `https://mcp.cloudflare.com/mcp` | 401 that names its metadata, sign-in at mcp.cloudflare.com, PKCE S256, registers clients | yes | <https://developers.cloudflare.com/agents/model-context-protocol/cloudflare/servers-for-cloudflare/> |
| Vercel | Access token | `https://api.vercel.com/` | 403 | yes | <https://vercel.com/docs/rest-api/user/get-the-user> |
| incident.io | Sign in | `https://mcp.incident.io/mcp` | 401 that names its metadata, sign-in at mcp.incident.io/mcp, PKCE S256, registers clients | yes | <https://docs.incident.io/ai/remote-mcp> |
| Telegram | Bot token | `https://api.telegram.org/bot1:none` | 401 | yes | <https://core.telegram.org/bots/api> |
| Paddle | Sign in | `https://mcp.paddle.com/mcp` | 401 that names its metadata, sign-in at id.paddle.com, PKCE S256, registers clients | yes | <https://developer.paddle.com/sdks/ai/paddle-mcp/> |
| Google Search Console | Sign in with your own client | `https://www.googleapis.com/` | 401 (Bearer), published sign-in addresses match | yes | <https://developers.google.com/webmaster-tools/v1/sites/list> |
| Google Analytics | Sign in with your own client | `https://analyticsadmin.googleapis.com/` | 401 (Bearer), published sign-in addresses match | yes | <https://developers.google.com/analytics/devguides/config/admin/v1/rest/v1beta/accountSummaries/list> |
| ActiveCampaign | Sign in | `https://mcp.app-us1.com/http` | 401 that names its metadata, sign-in at mcp.app-us1.com, PKCE S256, registers clients | yes | <https://developers.activecampaign.com/page/mcp> |
| Gorgias | Sign in | `https://mcp.gorgias.com/mcp` | 401 that names its metadata, sign-in at mcp.gorgias.com, PKCE S256, registers clients | yes | <https://docs.gorgias.com/en-US/connect-your-ai-assistant-to-the-gorgias-mcp-6310546> |
| Lever | API key | `https://api.lever.co/v1` | 401 | yes | <https://hire.lever.co/developer/documentation> |
| BambooHR | API key | `https://mycompany.bamboohr.com/` | 404, 404 to a made-up key | not proven | <https://documentation.bamboohr.com/docs/getting-started> |
| Copper | API key | `https://api.copper.com/developer_api/v1` | 401 | yes | <https://developer.copper.com/introduction/requests.html> |
| PandaDoc | Sign in | `https://mcp.pandadoc.com/v1/mcp` | 401 that names its metadata, sign-in at app.pandadoc.com, PKCE S256, registers clients | yes | <https://developers.pandadoc.com/docs/pandadoc-mcp> |
| PandaDoc | Sign in | `https://mcp.pandadoc.eu/v1/mcp` | 401 that names its metadata, sign-in at app.pandadoc.eu, PKCE S256, registers clients | yes | <https://developers.pandadoc.com/docs/pandadoc-mcp> |
| Supabase | Sign in | `https://mcp.supabase.com/mcp` | 401 that names its metadata, sign-in at api.supabase.com, PKCE S256, registers clients | yes | <https://supabase.com/docs/guides/ai-tools/mcp> |
| Jotform | Sign in | `https://mcp.jotform.com/` | 401, sign-in at oauth2.jotform.com, PKCE S256, registers clients | yes | <https://www.jotform.com/developers/mcp/> |
