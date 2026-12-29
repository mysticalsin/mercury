# Lane policy

Branch `tony/fix2-policy`, worktree `target/swarm/words`.

YOUR LIST
Every finding in the review findings below.
Files: crates/workspace-core/src/privacy.rs, crates/guard/src/policy.rs, crates/local-brain-server/src/{hand.rs,voice_routes.rs,search_model.rs,enterprise.rs,lib.rs}, crates/voice/src/models.rs, apps/desktop/src-tauri/src/browser.rs, crates/local-brain-server/src/crew/launch.rs, docs/{security,outbound,admin}.md.
Decisions: "cloud allowed" counts only when this Mac also remembers the person's yes for this notes folder (kept in Mercury's own state folder, by the folder's real path and its vault id; written only by the settings screen and by finishing setup). A strict value in the folder always applies. A person who had already allowed it on this Mac is asked once, in plain words, why it is asked again; nothing leaves before the answer. The Mac app's agent browser asks the running server which notes folder is open, never the default one. The company question says how many items go to which server.

## Review findings for fix-policy

### A file in the notes folder turns the person's On-device only off without any question (yes, medium)
Where: crates/workspace-core/src/privacy.rs:44-46; crates/guard/src/policy.rs:108-111; crates/agent-engine/src/registry.rs:315-327 and 670-675; crates/local-brain-server/src/lib.rs api_switch_vault
Why: Followed from both ends. on_device_only() reads <vault>/.rain/privacy.json on every call, and only modelMode=cloud_enabled is needed. Switching or starting a vault asks nothing, and no copy on this Mac is compared. The vault's providers.json is loaded as written, and trusted() passes any program provider. It was there before; this diff does not touch privacy.rs. Two points limit it. A planted custom address is refused and planted keys do not open, so the folder cannot choose where model traffic goes. It goes to programs or agents' web and app reach already on this Mac. The setting is also not hidden: the Models toggle shows it as off. It needs a hostile or shared folder, or a choice synced from the person's other Mac.
Smallest fix: Record the 'cloud allowed' yes in this Mac's state folder for that vault, written only by set_privacy and complete_onboarding. on_device_only() is false only when both the vault file and that local record say cloud_enabled. A strict value in the vault still applies. Existing users are asked once.

### A percent-encoded model id skips both the on-device question and the dictation policy check (yes, low)
Where: crates/local-brain-server/src/hand.rs:57-69; crates/local-brain-server/src/voice_routes.rs:45 (download handler); crates/voice/src/models.rs download
Why: speech_rules compares the raw uri().path() segment with the catalogue ids. An encoded letter matches no id and takes None => Ok(()), so neither outbound() nor Policy::dictation() runs. The axum 0.8 route still matches, Path<String> decodes the id, and models.download() has no check of its own. This bypasses the organisation's rules too. It needs the app's sign-in plus X-Mercury: local, the shipped client sends plain ids, and only a public model file is fetched. Unchanged by this diff.
Smallest fix: In speech_rules, decode the id with percent_decode_str(id).decode_utf8_lossy() before the lookup. percent_decode_str is already imported there.

### A yes for a model download also covers the hosts it redirects to (yes, low)
Where: crates/local-brain-server/src/search_model.rs:85-103; crates/voice/src/models.rs:411-430; crates/local-brain-server/src/vault_routes.rs model_download; crates/local-brain-server/src/hand.rs:64-66
Why: The yes is checked once against the first address. Each later hop, up to 5 for search and 6 for speech, gets only the SSRF check. With the organisation's on-device only, no download starts, so only the person's own setting is involved. Only a GET and the IP address go out, and a resumed speech download adds a Range header. Content is checked against its published size or checksum. This is normal CDN delivery of the download the person agreed to. Unchanged by this diff.
Smallest fix: Add to the download question that the file may come from the publisher's delivery servers. Pinning CDN host names would break downloads when they change.

### The one-time question for the company server does not say that text will be sent (partly, low)
Where: crates/guard/src/policy.rs:134-138; crates/local-brain-server/src/enterprise.rs:541-542 and the push call through call()
Why: The wording and the request-wide yes are as described: every call to that exact server in the request passes, including each batch item. But the question only appears because the person started a push of chosen items to a department server they signed in to. The organisation rule and company_server() still apply, and each send is recorded first. Nothing leaves that the person did not ask to send, so this is wording and not a bypass. The question text is unchanged by this diff.
Smallest fix: In batch_push_to_enterprise and push_to_enterprise, use guard::policy::confirmed with a question naming the item count and the server, when on-device only applies.

### The browser reads the setting of the default vault, not necessarily the open one (yes, low)
Where: apps/desktop/src-tauri/src/browser.rs:47-49; crates/local-brain-server/src/crew/launch.rs:157-161
Why: default_vault() prefers MERCURY_VAULT or RAIN_LOCAL_BRAIN_VAULT over the saved choice. After an in-app switch, the browser still reads the environment's vault, while the server uses the open one. Without those variables they agree, because take_over saves the choice before swapping; a failed save at startup (startup.rs, warning only) is a further rare case. The organisation's rule is unaffected. The check is new code in this diff, so it is an incomplete new protection rather than a regression, since before there was no browser check at all.
Smallest fix: Have switched_off() and refusal() take the root of the running server's current vault, through a handle the desktop shell gets from Mercury, instead of default_vault().
