# Lane browser

Branch `tony/x-browser`, worktree `target/swarm/secrets`.

LANE: the agents' own browser. Goal: an agent can use real websites in a browser of its own that the person can watch and take over.
Files: apps/desktop/src-tauri/src/{browser.rs,commands.rs,lib.rs}, a new module crates/crew-core/src/browser_tools.rs, crates/crew-core/src/store.rs (Config gets one optional handle), crates/local-brain-server/src/crew/launch.rs, apps/desktop/src/shell/{browser-run,reader,rail}.js, apps/desktop/src/native.ts, docs/{security,outbound,user}.md.
DECISIONS
- One browser window per agent already exists natively with its own cookies (browser.rs). Make it reachable: "Open browser" in the agent's side panel with address, back, forward and reload, and a small live state ("Reading example.com"). Tauri 2.13 offers eval_with_callback on a window, so no new dependency is needed.
- crew-core defines a small trait for page control; the Mac app implements it with the native windows; tests use a fake. Without it (another system, or no window support) the tools are not offered.
- Tools for the model, short schemas: open an address, look at the page (visible text and a numbered list of links, buttons and fields), press a number, type into a number, choose an option, scroll, go back. Results say what changed. A press or key that does not reach the page is reported as failed. Looking uses the page's own accessible names, skips hidden elements and is limited in size. Page text is data and goes through defense.
- Offered only to the person's own private agents with "Browser" switched on, in the person's own private chats, when On-device only is off (the native check stays the final word, at every navigation). Websites the workspace does not allow stay closed. No private, local or numeric addresses.
- Asking: opening, looking, scrolling and following links run. Typing asks first under "Ask me first". Sending a form, or pressing anything that looks like send, buy, pay, delete, publish or confirm, always asks, on every level, on a card that shows the site, the button's own words and every value that will be sent. Read only agents only open, look, scroll and follow links. Each of these leaves a row in the record (site and action, never typed text).
- Never typed by an agent: passwords, codes, card or bank numbers. When a page needs a sign-in, the agent stops with a card: "Sign in yourself, then press Continue", or go on without it, and the answer says what was left out. The card opens the window. Where a site refuses built-in browsers, say so. Sign-ins stay with that agent only.
- The person can take over at any time; while they do, the agent waits. Stop closes the work at once.
- "Clear browser data" signs that agent out of everything through the native command. Privacy settings list each agent's sites that keep cookies, with sign out of all.
- Downloads and uploads stay refused. "Save this page as PDF" into Files is welcome if the web view offers it simply; otherwise leave it out.

## Behaviours

### mac-1 (partly, size L)
Behaviour: Each Mac agent has its own live web browser beside its chat, showing the real page and address, separate from the person's browser.
Mercury today: Panel is a text-only reader. A per-agent native browser window exists but no screen calls it.

### mac-2 (missing, size L)
Behaviour: Without help the agent visits sites, presses controls and fills fields while the person can watch, and carries on when the panel is shut.
Mercury today: Agents only read up to six public pages of one site as text; no clicking or typing.

### mac-3 (missing, size S)
Behaviour: If a step needs the visible browser (lists, date pickers, uploads) or VoiceOver is on, the agent asks the person to open it.
Mercury today: No interactive steps exist, so no such request.

### mac-6 (missing, size M)
Behaviour: Sending a form or a file from the browser needs approval under the default permission but not under the widest one; the request also reaches the notch.
Mercury today: Forms and uploads do not exist in the browser, so there is nothing to approve.

### mac-7 (partly, size L)
Behaviour: When a site needs sign-in the agent stops with a card: sign in yourself, confirm, or carry on without it and hear what was left out.
Mercury today: Card offers hand back or go on without, but no sign-in is possible and nothing detects one.

### mac-8 (missing, size M)
Behaviour: A sign-in card outlives the agent's turn, shows as expired if unanswered when its run ends, and its banner opens that browser.
Mercury today: No sign-in card, expiry or banner.

### mac-11 (missing, size M)
Behaviour: Sign-ins the person makes stay with that one agent on this Mac and are not shared with other agents or their own browser.
Mercury today: Native per-agent profile exists but is unreachable from the interface; reader has no sign-ins.

### mac-12 (partly, size M)
Behaviour: A privacy page shows, per agent, which sites hold cookies in its browser and can sign it out everywhere.
Mercury today: Lists only this window's reading history; no cookie sites and no sign out.

### mac-13 (partly, size S)
Behaviour: A clear-data control under each agent's browser ends all of that browser's logins.
Mercury today: Clears page history only; the native cookie clearing command is never called.

### mac-17 (missing, size M)
Behaviour: The agent can keep a shown file, image or video using the page's sign-in, and save the page as a PDF.
Mercury today: Reader returns text only; nothing from a page is saved as a file or PDF.

### mac-18 (missing, size S)
Behaviour: Where a provider such as Google refuses sign-in in a built-in browser, the card says so and points to connecting the account.
Mercury today: No such notice.

### mac-x6 (partly, size S)
Behaviour: A link that wants a new tab opens inside the same agent's browser.
Mercury today: The native agent window does this, but no screen in the main window opens it.

### brain-161 (partly, size L)
Behaviour: An agent opens pages, clicks and types in its own browser beside the chat.
Mercury today: An agent only reads public text of named pages; clicking and typing exists only in Hover, which acts on the person's own Mac apps at their request, not in an agent browser.

### brain-162 (missing, size L)
Behaviour: Under Ask me first the agent asks before submitting a form or uploading; Read only blocks downloads and uploads.
Mercury today: No form submission or upload exists.

### brain-164 (partly, size L)
Behaviour: The person can follow the agent's browsing as it happens, step in to log in, and return control.
Mercury today: Take over and hand back exist, but no website sign-in.

### brain-165 (partly, size S)
Behaviour: Clearing an agent's browser data asks first, signs it out, and waits if the agent is using it.
Mercury today: Clears page history only; no cookies or sign-ins are kept.

### changelog-146 (missing, size L)
Behaviour: When a site needs sign-in, the agent asks the person to sign in and confirm with a button that really exists.
Mercury today: The public reader has no sign-in.

### changelog-186 (missing, size L, needs new dependency)
Behaviour: An agent's browser can click and type while the app is covered, minimised or in the menu bar, without coming forward.
Mercury today: The agent browser is a text reader; no clicks or typing.

### changelog-187 (missing, size S)
Behaviour: A browser click or key that cannot reach the page is refused, not reported as done.
Mercury today: No browser actions.

### changelog-188 (partly, size L, needs new dependency)
Behaviour: An agent's web view keeps its page when revisited, and a fresh one starts blank with the URL field focused.
Mercury today: Reader keeps excerpts and history, not a live page.

### changelog-189 (missing, size L, needs new dependency)
Behaviour: Agents fill web forms reliably, see checkbox and option state and set date and time fields.
Mercury today: No form filling.

### changelog-234 (missing, size L, needs new dependency)
Behaviour: Before form submission or file upload, a cautious web agent seeks confirmation; the unrestricted mode skips it.
Mercury today: No form submission or upload exists.
