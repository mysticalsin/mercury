//! Seeds a realistic, Rain-branded starter vault on first launch when the folder is empty.
//! Includes linked notes, deliberate unlinked mentions for 1-click linking, unified tasks,
//! 3 Autonomous Orbs, 2 Rainmaker Skills, and 4 pinned GenUI views.

use std::path::Path;

use chrono::{Duration, Utc};

use crate::format::{FormatError, atomic_write};

pub fn seed_starter_vault(root: &Path, workspace_name: &str) -> Result<bool, FormatError> {
    let manifest_path = root.join(".noura/workspace.yaml");
    if manifest_path.exists() {
        return Ok(false);
    }

    let now = Utc::now();
    let now_iso = now.to_rfc3339();
    let due_soon = (now + Duration::days(3)).format("%Y-%m-%d").to_string();
    let due_week = (now + Duration::days(6)).format("%Y-%m-%d").to_string();
    let today = now.format("%Y-%m-%d").to_string();

    let files: Vec<(&str, String)> = vec![
        (
            ".noura/workspace.yaml",
            format!(
                concat!(
                    "# Noura Workspace Format v1 manifest (Rain Local Brain)\n",
                    "id: \"rain-local-brain\"\n",
                    "name: \"{name}\"\n",
                    "format_version: 1\n",
                    "created: \"{now}\"\n",
                    "updated: \"{now}\"\n",
                    "department: \"Rain Reservoir\"\n",
                    "enabled_plugins:\n",
                    "  - \"rain-local-brain\"\n",
                    "  - \"rain-genui\"\n",
                    "  - \"noura-orbs\"\n",
                    "  - \"noura-tasks\"\n",
                    "  - \"universal-mcp\"\n",
                    "ignore: []\n"
                ),
                name = workspace_name.replace('"', ""),
                now = now_iso
            ),
        ),
        (
            "Notes/Rain Reservoir Strategy.md",
            format!(
                concat!(
                    "---\n",
                    "id: \"note_rain_strategy\"\n",
                    "type: \"note\"\n",
                    "title: \"Rain Reservoir Strategy\"\n",
                    "category: \"strategy\"\n",
                    "department: \"Executive\"\n",
                    "author: \"Rainmaker Lead\"\n",
                    "tags:\n  - strategy\n  - rain\n  - reservoir\n",
                    "aliases:\n  - \"Reservoir Strategy\"\n",
                    "created: \"{now}\"\n",
                    "updated: \"{now}\"\n",
                    "---\n\n",
                    "# Rain Reservoir Strategy\n\n",
                    "Rain falls. Expertise rises. Every company has internal Rainmakers whose hard-won playbooks evaporate when they change teams or get overloaded.\n\n",
                    "## Core Architecture\n",
                    "- **Local-first ownership:** Every note, task, skill, and Orb lives as plain Markdown in Noura Workspace Format v1 on disk.\n",
                    "- **Universal LLM bridge:** Connect [[Claude & Universal MCP Bridge]] in one click so Claude Desktop, Claude Code, Cursor, or Ollama read and update this vault natively.\n",
                    "- **GenUI visualization:** Turn raw institutional memory into live interactive canvases instead of burying insights in folders.\n\n",
                    "## Alignment\n",
                    "Commercial proposals must follow the Sovereign RFP Playbook and respect the Q4 DORA Margin Guardrail.\n"
                ),
                now = now_iso
            ),
        ),
        (
            "Notes/Sovereign RFP Playbook.md",
            format!(
                concat!(
                    "---\n",
                    "id: \"note_rfp_playbook\"\n",
                    "type: \"note\"\n",
                    "title: \"Sovereign RFP Playbook\"\n",
                    "category: \"playbook\"\n",
                    "department: \"Bid & Pre-sales\"\n",
                    "author: \"Head of Bid\"\n",
                    "tags:\n  - rfp\n  - bid\n  - dora\n",
                    "aliases:\n  - \"RFP Playbook\"\n",
                    "created: \"{now}\"\n",
                    "updated: \"{now}\"\n",
                    "---\n\n",
                    "# Sovereign RFP Playbook\n\n",
                    "Standard methodology for Tier-1 European financial institutions and sovereign public-sector tenders.\n\n",
                    "## Mandatory Controls\n",
                    "1. Cite [[Q4 DORA Margin Guardrail]] before quoting fixed-price migration phases.\n",
                    "2. Guarantee EU data residency with zero external telemetry.\n",
                    "3. Attach a live executive GenUI architecture view derived from [[Rain Reservoir Strategy]].\n\n",
                    "## Reusable Delivery Pattern\n",
                    "Engineering leads should also reference the Rust Local-First Architecture when pitching air-gapped or desktop deployments.\n"
                ),
                now = now_iso
            ),
        ),
        (
            "Notes/Q4 DORA Margin Guardrail.md",
            format!(
                concat!(
                    "---\n",
                    "id: \"note_dora_margin\"\n",
                    "type: \"note\"\n",
                    "title: \"Q4 DORA Margin Guardrail\"\n",
                    "category: \"directive\"\n",
                    "department: \"Finance\"\n",
                    "author: \"Finance Controller\"\n",
                    "tags:\n  - finance\n  - dora\n  - directive\n",
                    "created: \"{now}\"\n",
                    "updated: \"{now}\"\n",
                    "---\n\n",
                    "# Q4 DORA Margin Guardrail\n\n",
                    "- **Minimum Floor:** 485k EUR deal floor for Tier-1 DORA modernization tracks.\n",
                    "- **Gross Margin:** Minimum 28% gross margin required; anything below triggers executive review.\n",
                    "- **SLA Window:** Standard 20-day implementation kickoff after signed MSA.\n\n",
                    "Aligned with [[Sovereign RFP Playbook]] and monitored daily by Bid Desk Sentinel.\n"
                ),
                now = now_iso
            ),
        ),
        (
            "Notes/Rust Local-First Architecture.md",
            format!(
                concat!(
                    "---\n",
                    "id: \"note_rust_arch\"\n",
                    "type: \"note\"\n",
                    "title: \"Rust Local-First Architecture\"\n",
                    "category: \"architecture\"\n",
                    "department: \"Engineering\"\n",
                    "author: \"Principal Engineer\"\n",
                    "tags:\n  - rust\n  - local-first\n  - tauri\n",
                    "created: \"{now}\"\n",
                    "updated: \"{now}\"\n",
                    "---\n\n",
                    "# Rust Local-First Architecture\n\n",
                    "Rain Local Brain follows the open local-first principle pioneered by Noura: plain YAML+Markdown files on disk, atomic temp-file writes, embedded SQLite FTS5 indexing, and native Rust performance.\n\n",
                    "## Key Subsystems\n",
                    "- **workspace-core:** Markdown parser, prose-only unlinked mention scanner, Memory Defense scrubber, and GenUI compiler.\n",
                    "- **orbs-runtime:** Explicit allowlisted autonomous agents with quiet HEARTBEAT_OK runs and immutable `Runs/*.md` receipts.\n",
                    "- **mcp-server:** Native stdio and Streamable HTTP JSON-RPC server powering [[Claude & Universal MCP Bridge]].\n"
                ),
                now = now_iso
            ),
        ),
        (
            "Notes/Claude & Universal MCP Bridge.md",
            format!(
                concat!(
                    "---\n",
                    "id: \"note_mcp_bridge\"\n",
                    "type: \"note\"\n",
                    "title: \"Claude & Universal MCP Bridge\"\n",
                    "category: \"integration\"\n",
                    "department: \"Platform\"\n",
                    "author: \"Platform Architect\"\n",
                    "tags:\n  - mcp\n  - claude\n  - ollama\n  - llm\n",
                    "created: \"{now}\"\n",
                    "updated: \"{now}\"\n",
                    "---\n\n",
                    "# Claude & Universal MCP Bridge\n\n",
                    "Plug-and-play MCP connectivity for every LLM client without manual JSON wrestling.\n\n",
                    "## Supported Clients\n",
                    "- **Claude Desktop & Claude Code:** 1-click config injection via the Plug & Play Hub.\n",
                    "- **Cursor, Windsurf & VS Code:** Local stdio or `http://127.0.0.1:47200/mcp` endpoint.\n",
                    "- **Ollama & LM Studio:** Local open-weights models power GenUI synthesis with zero cloud calls.\n\n",
                    "Also supports 1-click `.zip` synchronization with Secondary Enterprise Cloud following the Rain Reservoir Strategy.\n"
                ),
                now = now_iso
            ),
        ),
        (
            "Notes/Frankfurt Bank Account Brief.md",
            format!(
                concat!(
                    "---\n",
                    "id: \"note_frankfurt_bank\"\n",
                    "type: \"note\"\n",
                    "title: \"Frankfurt Bank Account Brief\"\n",
                    "category: \"account\"\n",
                    "department: \"Client Accounts\"\n",
                    "author: \"Account Partner\"\n",
                    "tags:\n  - account\n  - frankfurt\n  - dora\n",
                    "created: \"{now}\"\n",
                    "updated: \"{now}\"\n",
                    "---\n\n",
                    "# Frankfurt Bank Account Brief\n\n",
                    "Strategic European banking client evaluating an enterprise knowledge reservoir for 1,200 risk and compliance analysts.\n\n",
                    "## Current Priorities\n",
                    "- Demonstrate local-first desktop sovereignty using Rust Local-First Architecture.\n",
                    "- Validate pricing against the Q4 DORA Margin Guardrail prior to steering committee.\n",
                    "- Show live GenUI visualization of [[Rain Reservoir Strategy]] in next week's executive demo.\n"
                ),
                now = now_iso
            ),
        ),
        (
            "Tasks/Verify Frankfurt DORA pricing floor.md",
            format!(
                concat!(
                    "---\n",
                    "id: \"tsk_frankfurt_floor\"\n",
                    "type: \"task\"\n",
                    "title: \"Verify Frankfurt Bank proposal against Q4 DORA Margin Guardrail\"\n",
                    "status: \"in-progress\"\n",
                    "priority: \"urgent\"\n",
                    "assignee: \"Head of Bid\"\n",
                    "due: \"{due}\"\n",
                    "source: \"[[Frankfurt Bank Account Brief]]\"\n",
                    "orb: \"orb_bid_sentinel\"\n",
                    "tags:\n  - dora\n  - finance\n",
                    "created: \"{now}\"\n",
                    "updated: \"{now}\"\n",
                    "---\n\n",
                    "Confirm the 485k EUR minimum floor and 28% gross margin guardrail before exporting the final proposal package.\n"
                ),
                due = due_soon,
                now = now_iso
            ),
        ),
        (
            "Tasks/Connect Claude Desktop MCP.md",
            format!(
                concat!(
                    "---\n",
                    "id: \"tsk_connect_claude\"\n",
                    "type: \"task\"\n",
                    "title: \"Connect Claude Desktop & Cursor to Local Brain MCP in 1 click\"\n",
                    "status: \"todo\"\n",
                    "priority: \"high\"\n",
                    "assignee: \"You\"\n",
                    "due: \"{due}\"\n",
                    "source: \"[[Claude & Universal MCP Bridge]]\"\n",
                    "orb: \"orb_personal_chief\"\n",
                    "tags:\n  - mcp\n  - setup\n",
                    "created: \"{now}\"\n",
                    "updated: \"{now}\"\n",
                    "---\n\n",
                    "Open the Plug & Play Connect tab and click Auto-Install for Claude Desktop or Cursor so your LLM can query and update this local vault.\n"
                ),
                due = due_soon,
                now = now_iso
            ),
        ),
        (
            "Tasks/Link unlinked architecture mentions.md",
            format!(
                concat!(
                    "---\n",
                    "id: \"tsk_link_mentions\"\n",
                    "type: \"task\"\n",
                    "title: \"Convert unlinked mentions across Strategy and Account Brief into wikilinks\"\n",
                    "status: \"todo\"\n",
                    "priority: \"medium\"\n",
                    "assignee: \"Principal Engineer\"\n",
                    "due: \"{due}\"\n",
                    "source: \"[[Rust Local-First Architecture]]\"\n",
                    "orb: \"orb_arch_guardian\"\n",
                    "tags:\n  - graph\n  - knowledge\n",
                    "created: \"{now}\"\n",
                    "updated: \"{now}\"\n",
                    "---\n\n",
                    "Use the GenUI Canvas or Notes Studio 1-click linker to connect plain-text references into canonical [[wikilinks]].\n"
                ),
                due = due_week,
                now = now_iso
            ),
        ),
        (
            "Tasks/Sync Secondary Noura zip snapshot.md",
            format!(
                concat!(
                    "---\n",
                    "id: \"tsk_sync_secondary\"\n",
                    "type: \"task\"\n",
                    "title: \"Import latest Secondary Enterprise Brain Noura v1 .zip snapshot\"\n",
                    "status: \"done\"\n",
                    "priority: \"medium\"\n",
                    "assignee: \"Rainmaker Lead\"\n",
                    "due: \"{today}\"\n",
                    "source: \"[[Rain Reservoir Strategy]]\"\n",
                    "orb: \"orb_personal_chief\"\n",
                    "tags:\n  - sync\n  - secondary\n",
                    "created: \"{now}\"\n",
                    "updated: \"{now}\"\n",
                    "---\n\n",
                    "Verified round-trip compatibility between Secondary Enterprise Cloud and Rain Local Brain.\n"
                ),
                today = today,
                now = now_iso
            ),
        ),
        (
            "Orbs/Bid Desk Sentinel/Bid Desk Sentinel.md",
            format!(
                concat!(
                    "---\n",
                    "id: \"orb_bid_sentinel\"\n",
                    "type: \"orb\"\n",
                    "name: \"Bid Desk Sentinel\"\n",
                    "avatar: \"target\"\n",
                    "color: \"#16232A\"\n",
                    "effort: \"high\"\n",
                    "tools:\n  - \"notes__search\"\n  - \"links__scan_unlinked\"\n  - \"tasks__list\"\n  - \"tasks__create\"\n  - \"skills__list\"\n  - \"noura__remember\"\n",
                    "reads:\n  - \"Notes\"\n  - \"Tasks\"\n  - \"Skills\"\n",
                    "memory: \"[[Memory]]\"\n",
                    "triggers:\n  - \"schedule 0 8 * * 1-5\"\n  - \"event notes.updated\"\n",
                    "paused: false\n",
                    "created: \"{now}\"\n",
                    "updated: \"{now}\"\n",
                    "---\n\n",
                    "# Bid Desk Sentinel\n\n",
                    "Watch RFP playbooks, DORA margin directives, and account briefs. Detect unlinked mentions and urgent open commitments before proposals ship.\n"
                ),
                now = now_iso
            ),
        ),
        (
            "Orbs/Bid Desk Sentinel/Memory.md",
            "# Bid Desk Sentinel Memory\n\n- Tracking Q4 DORA 485k EUR floor and 28% gross margin compliance across active bids.\n".into(),
        ),
        (
            "Orbs/Bid Desk Sentinel/Heartbeat.md",
            "Check open urgent bid tasks and unlinked directive mentions. Reply HEARTBEAT_OK if clean.\n".into(),
        ),
        (
            "Orbs/Architecture Guardian/Architecture Guardian.md",
            format!(
                concat!(
                    "---\n",
                    "id: \"orb_arch_guardian\"\n",
                    "type: \"orb\"\n",
                    "name: \"Architecture Guardian\"\n",
                    "avatar: \"cpu\"\n",
                    "color: \"#243842\"\n",
                    "effort: \"medium\"\n",
                    "tools:\n  - \"notes__search\"\n  - \"links__scan_unlinked\"\n  - \"tasks__create\"\n  - \"noura__remember\"\n",
                    "reads:\n  - \"Notes\"\n  - \"Skills\"\n",
                    "memory: \"[[Memory]]\"\n",
                    "triggers:\n  - \"schedule 0 9 * * 1-5\"\n",
                    "paused: false\n",
                    "created: \"{now}\"\n",
                    "updated: \"{now}\"\n",
                    "---\n\n",
                    "# Architecture Guardian\n\n",
                    "Monitor local-first Rust design notes, detect orphan knowledge pages, and keep wikilink topology tight.\n"
                ),
                now = now_iso
            ),
        ),
        (
            "Orbs/Architecture Guardian/Memory.md",
            "# Architecture Guardian Memory\n\n- Verified atomic file writes, SQLite FTS5 indexing, and zero-telemetry local mode.\n".into(),
        ),
        (
            "Orbs/Architecture Guardian/Heartbeat.md",
            "Inspect orphan notes and unlinked architecture mentions. Emit HEARTBEAT_OK when clean.\n".into(),
        ),
        (
            "Orbs/Personal Chief of Staff/Personal Chief of Staff.md",
            format!(
                concat!(
                    "---\n",
                    "id: \"orb_personal_chief\"\n",
                    "type: \"orb\"\n",
                    "name: \"Personal Chief of Staff\"\n",
                    "avatar: \"spark\"\n",
                    "color: \"#5B6B70\"\n",
                    "effort: \"low\"\n",
                    "tools:\n  - \"notes__search\"\n  - \"tasks__list\"\n  - \"tasks__create\"\n  - \"noura__remember\"\n",
                    "reads:\n  - \"Notes\"\n  - \"Tasks\"\n",
                    "memory: \"[[Memory]]\"\n",
                    "triggers:\n  - \"schedule 0 8 * * 1-5\"\n",
                    "paused: false\n",
                    "created: \"{now}\"\n",
                    "updated: \"{now}\"\n",
                    "---\n\n",
                    "# Personal Chief of Staff\n\n",
                    "Synthesize daily focus, surface overdue commitments, and keep your private second brain calm and actionable.\n"
                ),
                now = now_iso
            ),
        ),
        (
            "Orbs/Personal Chief of Staff/Memory.md",
            "# Personal Chief of Staff Memory\n\n- Private local vault initialized and ready for Claude, Cursor, and Ollama MCP.\n".into(),
        ),
        (
            "Orbs/Personal Chief of Staff/Heartbeat.md",
            "Review open commitments and overdue items. Stay quiet with HEARTBEAT_OK if clear.\n".into(),
        ),
        (
            "Skills/bid-rfp-sovereign-brand-engine/SKILL.md",
            concat!(
                "---\n",
                "name: \"RFP Sovereign Response & Brand Engine\"\n",
                "slug: \"bid-rfp-sovereign-brand-engine\"\n",
                "version: \"2.1.0\"\n",
                "department: \"Bid & Pre-sales\"\n",
                "rainmaker: \"Head of Bid\"\n",
                "status: \"validated\"\n",
                "description: \"Draft executive-ready European RFP responses grounded in Rain Reservoir brand voice and DORA margin guardrails.\"\n",
                "---\n\n",
                "# RFP Sovereign Response & Brand Engine\n\n",
                "## Mandatory Steps\n",
                "1. Recall [[Q4 DORA Margin Guardrail]] and verify minimum deal floor (485k EUR) and gross margin (>= 28%).\n",
                "2. Apply Rain Reservoir voice: concrete controls (rights, versions, budget, receipts), never hype.\n",
                "3. Attach a GenUI executive overview generated from the live local or enterprise brain.\n"
            ).into(),
        ),
        (
            "Skills/rust-local-first-review/SKILL.md",
            concat!(
                "---\n",
                "name: \"Rust Local-First & MCP Security Review\"\n",
                "slug: \"rust-local-first-review\"\n",
                "version: \"1.4.0\"\n",
                "department: \"Engineering\"\n",
                "rainmaker: \"Principal Engineer\"\n",
                "status: \"validated\"\n",
                "description: \"Audit local-first Markdown engines, ZIP importers, and MCP tool allowlists against path traversal, secret leaks, and prompt injection.\"\n",
                "---\n\n",
                "# Rust Local-First & MCP Security Review\n\n",
                "## Checklist\n",
                "1. Verify every file write uses atomic temp-file rename and `safe_join` workspace containment.\n",
                "2. Confirm Memory Defense scrubs credentials before disk write or ZIP export.\n",
                "3. Confirm Orb tool lists reject wildcards and schedule crons reject sub-5-minute cadences.\n"
            ).into(),
        ),
        (
            "Views/executive-overview.yaml",
            format!(
                "id: \"view_exec_overview\"\nslug: \"executive-overview\"\ntitle: \"Executive Second Brain Overview\"\nprompt: \"Visualize my entire Second Brain\"\nlens: \"executive_overview\"\ncreated: \"{now}\"\n",
                now = now_iso
            ),
        ),
        (
            "Views/knowledge-graph-bridges.yaml",
            format!(
                "id: \"view_graph_bridges\"\nslug: \"knowledge-graph-bridges\"\ntitle: \"Knowledge Graph & Unlinked Bridges\"\nprompt: \"Map my knowledge graph and unlinked mentions\"\nlens: \"graph_and_links\"\ncreated: \"{now}\"\n",
                now = now_iso
            ),
        ),
        (
            "Views/commitments-radar.yaml",
            format!(
                "id: \"view_commitments\"\nslug: \"commitments-radar\"\ntitle: \"Commitments & Blocker Radar\"\nprompt: \"Show urgent tasks and commitments\"\nlens: \"commitments\"\ncreated: \"{now}\"\n",
                now = now_iso
            ),
        ),
        (
            "Views/orbs-skills-telemetry.yaml",
            format!(
                "id: \"view_orbs_skills\"\nslug: \"orbs-skills-telemetry\"\ntitle: \"Autonomous Orbs & Rainmaker Skills\"\nprompt: \"Visualize my autonomous orbs and rainmaker skills\"\nlens: \"orbs_and_skills\"\ncreated: \"{now}\"\n",
                now = now_iso
            ),
        ),
        (
            "Meetings/2026-12-20 Frankfurt Bank DORA Steering Sync.md",
            format!(
                concat!(
                    "---\n",
                    "id: \"mtg_frankfurt_dora\"\n",
                    "type: \"meeting\"\n",
                    "title: \"Frankfurt Bank DORA Steering Sync\"\n",
                    "date: \"{today}\"\n",
                    "duration_minutes: 35\n",
                    "department: \"Bid & Pre-sales\"\n",
                    "attendees:\n  - \"Claire Martin\"\n  - \"Marc Dupont\"\n  - \"Principal Engineer\"\n",
                    "summary: \"Confirmed 485k EUR deal floor, 28% gross margin guardrail, and 48h DORA incident SLA for Frankfurt Bank.\"\n",
                    "created: \"{now}\"\n",
                    "updated: \"{now}\"\n",
                    "---\n\n",
                    "# Frankfurt Bank DORA Steering Sync\n\n",
                    "## Summary\n\n",
                    "Confirmed 485k EUR deal floor, 28% gross margin guardrail, and 48h DORA incident SLA for Frankfurt Bank.\n\n",
                    "## Decisions\n",
                    "- Decision: Hold the 485k EUR deal floor and 28% gross margin guardrail on all DORA migration tracks.\n",
                    "- Decision: Ship local-first desktop demo with zero cloud audio upload and AES-256-GCM locked notes.\n\n",
                    "## Action Items\n",
                    "- [ ] @claire will send the final DORA addendum redline by {due}.\n",
                    "- [ ] @marc will prepare the Frankfurt Bank executive architecture slide deck.\n\n",
                    "## Risks\n",
                    "- Risk: German legal review of sub-processor annexes could slip Q1 signature by 10 days.\n\n",
                    "## Transcript\n\n",
                    "Attendees: Claire Martin, Marc Dupont, Principal Engineer\n",
                    "Account: Frankfurt Bank AG\n",
                    "Claire Martin: Reviewing the DORA modernization bid ahead of steering committee.\n",
                    "Decision: Hold the 485k EUR deal floor and 28% gross margin guardrail on all DORA migration tracks.\n",
                    "Decision: Ship local-first desktop demo with zero cloud audio upload and AES-256-GCM locked notes.\n",
                    "Action: @claire will send the final DORA addendum redline by {due}.\n",
                    "Action: @marc will prepare the Frankfurt Bank executive architecture slide deck.\n",
                    "Risk: German legal review of sub-processor annexes could slip Q1 signature by 10 days.\n"
                ),
                today = today,
                due = due_soon,
                now = now_iso
            ),
        ),
    ];

    for (rel, content) in files {
        let p = root.join(rel);
        atomic_write(&p, content.as_bytes())?;
    }
    Ok(true)
}
