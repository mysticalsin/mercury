# Lane setup

Branch `tony/x-setup`, worktree `target/swarm/polish`.

LANE: setup and what every agent knows about the company. Goal: the first five minutes feel personal, short and honest.
Files: apps/desktop/src/shell/{first-run,websites}.js and its style, crates/crew-core/src/first_run.rs, a new module crates/crew-core/src/company.rs, the place where an agent's instructions are assembled (model_run.rs), apps/desktop/src/shell/brain.js for the company page.
DECISIONS
- One question at a time in a small card that drops from the top centre of the window, with the lead's face, a short sentence in Mercury's voice, progress dots, Back, Skip and Continue. It stays inside the main window, so it works on every display. Existing choices, resume after a restart, "Set up again" and keyboard use keep working. Reduce Motion removes the drop.
- Steps: your name, what agents call you, and your role; your website and company; what Mercury learned; how agents think (only choices that work, taken from the existing list of models; F24 of docs/rebuild/ontology/README.md: never call a cloud model "on this computer"); apps you use; Mac permissions, each with its reason and asked only on a press, with a last look at what is still missing; suggested first agents with the reason for each; the first task. A new member of a workspace gets a shorter version.
- Company profile (new module): facts under what the company offers, prices, customers, market, tone and people, each with the page it came from. Built from pages the person agreed to have read, by the chosen model; without a model only what stands literally on the page (name, description, contact lines) and the screen says so. Shown as "Here is what I learned" with correct and remove; reading continues in the background. The person's own edits always win over a later "Read again".
- A short brief made from the profile (at most 1,500 characters, tone included) is given to every agent at the start of its instructions, marked as information and passed through defense. Private notes never enter it. The person can see and edit exactly what agents are told.
- Agents are told the name and role the person gave (mac-44, mac-45).

## Behaviours

### mac-106 (partly, size M)
Behaviour: First run is a series of small cards dropping from the notch, one question at a time from the lead.
Mercury today: Setup is a dialog inside the app window, not notch cards.

### mac-107 (partly, size M)
Behaviour: Setup offers no-cost models that need no account, or linking an existing Claude or ChatGPT subscription through a web sign-in.
Mercury today: Setup says Claude or ChatGPT plans are not available and offers no connect button.

### mac-108 (partly, size M)
Behaviour: Give a website and company name; the lead reads it once, the notch counting pages, then shows what it learned to confirm or fix.
Mercury today: Website is saved or read for later review; no notch page count or confirm-the-summary step.

### mac-x3 (missing, size S)
Behaviour: Before any workspace is open, a small window already offers the Mac-level switches.
Mercury today: No such window; the Mac switches live only inside the workspace settings.

### company-171 (partly, size M)
Behaviour: After the website, setup shows what was learned about the company and people, correctable, while reading continues.
Mercury today: Only save or read-for-review status; no step presenting what was learned.

### company-172 (partly, size L)
Behaviour: Setup asks which model source to use: a no-cost one that works at once, or an existing Claude or ChatGPT subscription.
Mercury today: Claude and ChatGPT plans are shown as not available. The engine has adapters for those command-line programs (crates/agent-engine/src/cli.rs), but no screen or route adds them. No free cloud model is ready out of the box.

### brain-9 (missing, size M)
Behaviour: Every agent reads a short company brief before it says anything, so the business is never re-explained.
Mercury today: Agents only get passages matching the request; no standing company brief is injected.

### brain-11 (missing, size L)
Behaviour: A profile of offer, pricing, audience, market and voice is assembled from the website and Brain, each fact with its origin.
Mercury today: Company profile is only links to areas plus add buttons; nothing builds or keeps a profile.

### brain-12 (missing, size M)
Behaviour: A Read the Brain again button rebuilds the company profile, and your own edits always win over it.
Mercury today: No profile generation or refresh exists.

### brain-38 (missing, size L)
Behaviour: People the agents discover and proposed company profile changes are listed for confirmation.
Mercury today: To review holds added items, changed web text and agent-suggested facts, but nothing discovers people or proposes changes to a company profile.

### brain-x1 (missing, size M)
Behaviour: Whatever is saved about tone and style is applied by every agent to all of its writing, not only when a request happens to mention it.
Mercury today: The instructions sent to a model hold the agent and room rules only; Voice items appear only if word search matches the request.

### brain-x6 (partly, size S)
Behaviour: A new member can sign in to their work apps during the welcome steps.
Mercury today: The app step only records which apps are used and connects nothing; connecting happens later in settings.

### agents-56 (partly, size L, needs owner decision)
Behaviour: A model on the person's own plan finds any repeated job and writes a tailored agent with the rules they kept giving.
Mercury today: Fixed keyword match to 15 catalog jobs and 8 canned rules; nothing bespoke is written.

### changelog-298 (partly, size M)
Behaviour: One switch turns Mac control on, and a guided setup requests every permission, with Finish setup showing what is missing.
Mercury today: Single switch and per-permission buttons; no guided sweep.
