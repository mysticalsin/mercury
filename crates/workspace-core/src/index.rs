//! SQLite FTS5 hybrid search + Knowledge Graph + deterministic native Rust force layout
//! + 4-axis Second Brain Health scoring.

use std::collections::{HashMap, HashSet};

use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};

use crate::format::{NoteItem, OrbItem, OrbRunItem, SkillItem, TaskItem};
use crate::links::find_unlinked_mentions;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchHit {
    pub kind: String, // note | task | orb | skill
    pub id: String,
    pub path: String,
    pub title: String,
    pub snippet: String,
    pub score: f64,
    pub tags: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GraphNode {
    pub id: String,
    pub kind: String, // note | task | orb | skill | tag
    pub label: String,
    pub path: Option<String>,
    pub group: String,
    pub degree: usize,
    pub fx: f32,
    pub fy: f32,
    pub meta: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GraphEdge {
    pub from: String,
    pub to: String,
    pub kind: String, // wikilink | unlinked_mention | task_source | orb_owner | tagged
    pub label: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KnowledgeGraph {
    pub nodes: Vec<GraphNode>,
    pub edges: Vec<GraphEdge>,
    pub layout_ms: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BrainHealth {
    pub score: u8,
    pub status: String, // healthy | attention | critical
    pub link_density_pct: u8,
    pub task_completion_pct: u8,
    pub orphan_notes: usize,
    pub unlinked_opportunities: usize,
    pub active_orbs: usize,
    pub recommendations: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MentionRecord {
    pub source_note_id: String,
    pub source_title: String,
    pub source_path: String,
    pub target_note_id: String,
    pub target_title: String,
    pub matched_text: String,
    pub excerpt: String,
}

pub struct SearchIndex {
    conn: Connection,
}

impl SearchIndex {
    pub fn build(
        notes: &[NoteItem],
        tasks: &[TaskItem],
        orbs: &[OrbItem],
        skills: &[SkillItem],
    ) -> rusqlite::Result<Self> {
        Self::build_with_meetings(notes, tasks, orbs, skills, &[])
    }

    pub fn build_with_meetings(
        notes: &[NoteItem],
        tasks: &[TaskItem],
        orbs: &[OrbItem],
        skills: &[SkillItem],
        meetings: &[crate::meetings::MeetingRecord],
    ) -> rusqlite::Result<Self> {
        let conn = Connection::open_in_memory()?;
        conn.execute_batch(
            "CREATE VIRTUAL TABLE docs_fts USING fts5(
                kind UNINDEXED,
                id UNINDEXED,
                path UNINDEXED,
                title,
                body,
                tags
            );",
        )?;

        let mut stmt = conn.prepare(
            "INSERT INTO docs_fts (kind, id, path, title, body, tags) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        )?;
        for n in notes {
            // Never leak encrypted/locked note bodies into FTS5 search index!
            let safe_body = if n.locked { "" } else { n.body.as_str() };
            stmt.execute(params![
                "note",
                n.id,
                n.path,
                n.title,
                safe_body,
                n.tags.join(" ")
            ])?;
        }
        for m in meetings {
            let mtg_text = format!(
                "{}\n{}\n{}\n{}",
                m.summary,
                m.decisions.join(" "),
                m.action_items
                    .iter()
                    .map(|a| a.text.as_str())
                    .collect::<Vec<_>>()
                    .join(" "),
                m.transcript
            );
            stmt.execute(params![
                "meeting",
                m.id,
                m.path,
                m.title,
                mtg_text,
                m.attendees.join(" ")
            ])?;
        }
        for t in tasks {
            stmt.execute(params![
                "task",
                t.id,
                t.path,
                t.title,
                t.body,
                t.tags.join(" ")
            ])?;
        }
        for o in orbs {
            stmt.execute(params![
                "orb",
                o.id,
                o.path,
                o.name,
                format!("{}\n{}", o.instructions, o.memory_md),
                o.tools.join(" ")
            ])?;
        }
        for s in skills {
            stmt.execute(params![
                "skill",
                s.id,
                s.path,
                s.name,
                format!("{}\n{}", s.description, s.body),
                s.slug
            ])?;
        }
        drop(stmt);
        Ok(Self { conn })
    }

    pub fn search(&self, raw_query: &str, limit: usize) -> Vec<SearchHit> {
        let tokens: Vec<String> = raw_query
            .split(|c: char| !c.is_alphanumeric() && c != '_' && c != '-')
            .filter(|t| !t.is_empty())
            .take(8)
            .map(|t| format!("\"{}\"*", t.replace('"', "")))
            .collect();
        if tokens.is_empty() {
            return Vec::new();
        }
        let fts_expr = tokens.join(" OR ");
        let sql = "SELECT kind, id, path, title,
                          snippet(docs_fts, 4, '[', ']', '...', 18) AS snip,
                          bm25(docs_fts, 3.0, 1.0, 1.5) AS rank,
                          tags
                   FROM docs_fts
                   WHERE docs_fts MATCH ?1
                   ORDER BY rank ASC
                   LIMIT ?2";
        let Ok(mut stmt) = self.conn.prepare(sql) else {
            return Vec::new();
        };
        let Ok(rows) = stmt.query_map(params![fts_expr, limit as i64], |r| {
            let tags_raw: String = r.get(6)?;
            Ok(SearchHit {
                kind: r.get(0)?,
                id: r.get(1)?,
                path: r.get(2)?,
                title: r.get(3)?,
                snippet: r.get(4)?,
                score: -r.get::<_, f64>(5).unwrap_or(0.0),
                tags: tags_raw
                    .split_whitespace()
                    .map(|s| s.to_string())
                    .collect(),
            })
        }) else {
            return Vec::new();
        };
        rows.flatten().collect()
    }
}

/// Scans all notes for prose-only unlinked mentions pointing to sibling notes.
pub fn scan_all_unlinked_mentions(notes: &[NoteItem], max_total: usize) -> Vec<MentionRecord> {
    let mut results = Vec::new();
    let targets: Vec<(&NoteItem, Vec<String>)> = notes
        .iter()
        .map(|n| {
            let mut terms = Vec::new();
            if n.title.trim().len() >= 4 {
                terms.push(n.title.trim().to_string());
            }
            for a in &n.aliases {
                if a.trim().len() >= 4 {
                    terms.push(a.trim().to_string());
                }
            }
            (n, terms)
        })
        .collect();

    for source in notes {
        let already_linked: HashSet<String> = source
            .outgoing_links
            .iter()
            .map(|l| l.to_ascii_lowercase())
            .collect();

        for (target, terms) in &targets {
            if target.id == source.id || terms.is_empty() {
                continue;
            }
            if already_linked.contains(&target.title.to_ascii_lowercase())
                || already_linked.contains(&target.id.to_ascii_lowercase())
            {
                continue;
            }
            let refs: Vec<&str> = terms.iter().map(|s| s.as_str()).collect();
            let hits = find_unlinked_mentions(&source.raw_markdown, &refs, 1);
            if let Some(h) = hits.first() {
                results.push(MentionRecord {
                    source_note_id: source.id.clone(),
                    source_title: source.title.clone(),
                    source_path: source.path.clone(),
                    target_note_id: target.id.clone(),
                    target_title: target.title.clone(),
                    matched_text: h.matched_text.clone(),
                    excerpt: h.excerpt.clone(),
                });
                if results.len() >= max_total {
                    return results;
                }
            }
        }
    }
    results
}

fn fnv1a(s: &str) -> u32 {
    let mut h: u32 = 2166136261;
    for b in s.as_bytes() {
        h ^= *b as u32;
        h = h.wrapping_mul(16777619);
    }
    h
}

/// Builds the full local Knowledge Graph and computes deterministic 2D force-directed coordinates.
pub fn build_knowledge_graph(
    notes: &[NoteItem],
    tasks: &[TaskItem],
    orbs: &[OrbItem],
    skills: &[SkillItem],
    unlinked: &[MentionRecord],
) -> KnowledgeGraph {
    let t0 = std::time::Instant::now();
    let mut nodes: Vec<GraphNode> = Vec::new();
    let mut edges: Vec<GraphEdge> = Vec::new();
    let mut note_lookup: HashMap<String, String> = HashMap::new();

    for n in notes {
        let nid = format!("note:{}", n.id);
        note_lookup.insert(n.id.to_ascii_lowercase(), nid.clone());
        note_lookup.insert(n.title.to_ascii_lowercase(), nid.clone());
        for a in &n.aliases {
            note_lookup.insert(a.to_ascii_lowercase(), nid.clone());
        }
        nodes.push(GraphNode {
            id: nid,
            kind: "note".into(),
            label: n.title.clone(),
            path: Some(n.path.clone()),
            group: n.department.clone().unwrap_or_else(|| n.category.clone()),
            degree: 0,
            fx: 0.0,
            fy: 0.0,
            meta: format!("{} words · {}", n.word_count, n.category),
        });
    }

    for t in tasks {
        let tid = format!("task:{}", t.id);
        nodes.push(GraphNode {
            id: tid.clone(),
            kind: "task".into(),
            label: t.title.clone(),
            path: Some(t.path.clone()),
            group: t.status.clone(),
            degree: 0,
            fx: 0.0,
            fy: 0.0,
            meta: format!("{} · {}", t.status, t.priority),
        });
        if let Some(src) = &t.source {
            let clean = src.trim_matches(|c| c == '[' || c == ']').to_ascii_lowercase();
            if let Some(target_nid) = note_lookup.get(&clean) {
                edges.push(GraphEdge {
                    from: tid.clone(),
                    to: target_nid.clone(),
                    kind: "task_source".into(),
                    label: Some("source".into()),
                });
            }
        }
        if let Some(orb_ref) = &t.orb {
            let oid = format!("orb:{}", orb_ref.trim());
            edges.push(GraphEdge {
                from: oid,
                to: tid,
                kind: "orb_owner".into(),
                label: Some("tracked by".into()),
            });
        }
    }

    for o in orbs {
        nodes.push(GraphNode {
            id: format!("orb:{}", o.id),
            kind: "orb".into(),
            label: o.name.clone(),
            path: Some(o.path.clone()),
            group: "orb".into(),
            degree: 0,
            fx: 0.0,
            fy: 0.0,
            meta: format!("{} tools · effort {}", o.tools.len(), o.effort),
        });
    }

    for s in skills {
        nodes.push(GraphNode {
            id: format!("skill:{}", s.id),
            kind: "skill".into(),
            label: s.name.clone(),
            path: Some(s.path.clone()),
            group: s.department.clone().unwrap_or_else(|| "skill".into()),
            degree: 0,
            fx: 0.0,
            fy: 0.0,
            meta: format!("v{} · {}", s.version, s.status),
        });
    }

    // Verified wikilink edges
    for n in notes {
        let from_id = format!("note:{}", n.id);
        for link in &n.outgoing_links {
            if let Some(to_id) = note_lookup.get(&link.to_ascii_lowercase())
                && to_id != &from_id {
                    edges.push(GraphEdge {
                        from: from_id.clone(),
                        to: to_id.clone(),
                        kind: "wikilink".into(),
                        label: None,
                    });
                }
        }
    }

    // Candidate unlinked mention bridges (shown as dashed lines in UI!)
    for m in unlinked.iter().take(30) {
        edges.push(GraphEdge {
            from: format!("note:{}", m.source_note_id),
            to: format!("note:{}", m.target_note_id),
            kind: "unlinked_mention".into(),
            label: Some(m.matched_text.clone()),
        });
    }

    // Keep only edges whose endpoints exist
    let id_to_idx: HashMap<String, usize> = nodes
        .iter()
        .enumerate()
        .map(|(i, n)| (n.id.clone(), i))
        .collect();
    edges.retain(|e| id_to_idx.contains_key(&e.from) && id_to_idx.contains_key(&e.to));

    for e in &edges {
        if let Some(&ia) = id_to_idx.get(&e.from) {
            nodes[ia].degree += 1;
        }
        if let Some(&ib) = id_to_idx.get(&e.to) {
            nodes[ib].degree += 1;
        }
    }

    // Deterministic 2D force-directed layout inside 1040 x 600 canvas
    let n_count = nodes.len();
    if n_count > 0 {
        let w = 1040.0_f32;
        let h = 600.0_f32;
        let cx = w * 0.5;
        let cy = h * 0.5;

        let groups: Vec<String> = {
            let mut set: Vec<String> = nodes.iter().map(|n| n.group.clone()).collect();
            set.sort();
            set.dedup();
            set
        };
        let g_count = groups.len().max(1);
        let g_idx: HashMap<&str, usize> = groups
            .iter()
            .enumerate()
            .map(|(i, g)| (g.as_str(), i))
            .collect();

        let mut pos: Vec<(f32, f32)> = Vec::with_capacity(n_count);
        let mut anchor: Vec<(f32, f32)> = Vec::with_capacity(n_count);

        for nd in &nodes {
            let gi = *g_idx.get(nd.group.as_str()).unwrap_or(&0);
            let angle = (std::f32::consts::TAU * (gi as f32)) / (g_count as f32) - 1.57;
            let dist_x = if g_count == 1 { 0.0 } else { 330.0_f32 };
            let dist_y = if g_count == 1 { 0.0 } else { 190.0_f32 };
            let gx = cx + angle.cos() * dist_x;
            let gy = cy + angle.sin() * dist_y;
            let h1 = (fnv1a(&nd.id) as f32) / (u32::MAX as f32);
            let h2 = (fnv1a(&format!("{}:r", nd.id)) as f32) / (u32::MAX as f32);
            let a = h1 * std::f32::consts::TAU;
            let r = 42.0 + h2 * 86.0;
            let x = (gx + a.cos() * r).clamp(105.0, w - 105.0);
            let y = (gy + a.sin() * r * 0.65).clamp(64.0, h - 68.0);
            pos.push((x, y));
            anchor.push((x, y));
        }

        let mut vel = vec![(0.0_f32, 0.0_f32); n_count];
        let edge_pairs: Vec<(usize, usize, f32)> = edges
            .iter()
            .filter_map(|e| {
                let a = *id_to_idx.get(&e.from)?;
                let b = *id_to_idx.get(&e.to)?;
                let k = if e.kind == "unlinked_mention" { 0.012 } else { 0.028 };
                Some((a, b, k))
            })
            .collect();

        for _ in 0..64 {
            // Strong pairwise repulsion so clusters breathe across the full canvas
            for i in 0..n_count {
                for j in (i + 1)..n_count {
                    let dx = pos[j].0 - pos[i].0;
                    let dy = pos[j].1 - pos[i].1;
                    let d2 = (dx * dx + dy * dy).max(36.0);
                    if d2 > 460.0 * 460.0 {
                        continue;
                    }
                    let d = d2.sqrt();
                    let f = 18_500.0 / d2;
                    let fx = (dx / d) * f;
                    let fy = (dy / d) * f;
                    vel[i].0 -= fx;
                    vel[i].1 -= fy;
                    vel[j].0 += fx;
                    vel[j].1 += fy;
                }
            }
            // Spring attraction on edges with generous rest length for readable labels
            for &(a, b, k) in &edge_pairs {
                let dx = pos[b].0 - pos[a].0;
                let dy = pos[b].1 - pos[a].1;
                let d = (dx * dx + dy * dy).sqrt().max(1.0);
                let delta = d - 210.0;
                let fx = (dx / d) * delta * k;
                let fy = (dy / d) * delta * k;
                vel[a].0 += fx;
                vel[a].1 += fy;
                vel[b].0 -= fx;
                vel[b].1 -= fy;
            }
            // Gentle anchor gravity & damping
            for i in 0..n_count {
                vel[i].0 = (vel[i].0 + (anchor[i].0 - pos[i].0) * 0.012) * 0.78;
                vel[i].1 = (vel[i].1 + (anchor[i].1 - pos[i].1) * 0.012) * 0.78;
                pos[i].0 = (pos[i].0 + vel[i].0.clamp(-18.0, 18.0)).clamp(105.0, w - 105.0);
                pos[i].1 = (pos[i].1 + vel[i].1.clamp(-18.0, 18.0)).clamp(64.0, h - 68.0);
            }
        }

        // Anisotropic label-box separation pass so horizontal node labels never collide
        let min_dx = 165.0_f32;
        let min_dy = 72.0_f32;
        for _ in 0..28 {
            for i in 0..n_count {
                for j in (i + 1)..n_count {
                    let dx = pos[j].0 - pos[i].0;
                    let dy = pos[j].1 - pos[i].1;
                    let ox = min_dx - dx.abs();
                    let oy = min_dy - dy.abs();
                    if ox > 0.0 && oy > 0.0 {
                        if ox * 0.45 < oy {
                            let push = (ox * 0.52).min(18.0);
                            let dir = if dx >= 0.0 { 1.0 } else { -1.0 };
                            pos[i].0 = (pos[i].0 - dir * push).clamp(105.0, w - 105.0);
                            pos[j].0 = (pos[j].0 + dir * push).clamp(105.0, w - 105.0);
                        } else {
                            let push = (oy * 0.52).min(14.0);
                            let dir = if dy >= 0.0 { 1.0 } else { -1.0 };
                            pos[i].1 = (pos[i].1 - dir * push).clamp(64.0, h - 68.0);
                            pos[j].1 = (pos[j].1 + dir * push).clamp(64.0, h - 68.0);
                        }
                    }
                }
            }
        }

        // Auto-fit into clean canvas margins when n >= 3
        if n_count >= 3 {
            let mut min_x = f32::INFINITY;
            let mut max_x = f32::NEG_INFINITY;
            let mut min_y = f32::INFINITY;
            let mut max_y = f32::NEG_INFINITY;
            for &(x, y) in &pos {
                min_x = min_x.min(x);
                max_x = max_x.max(x);
                min_y = min_y.min(y);
                max_y = max_y.max(y);
            }
            let span_x = (max_x - min_x).max(1.0);
            let span_y = (max_y - min_y).max(1.0);
            let pad_x = 110.0_f32;
            let pad_y = 64.0_f32;
            let target_w = w - pad_x * 2.0;
            let target_h = h - pad_y * 2.0 - 14.0;
            for p in &mut pos {
                p.0 = pad_x + ((p.0 - min_x) / span_x) * target_w;
                p.1 = pad_y + ((p.1 - min_y) / span_y) * target_h;
            }
        }

        for (i, nd) in nodes.iter_mut().enumerate() {
            nd.fx = (pos[i].0 * 10.0).round() / 10.0;
            nd.fy = (pos[i].1 * 10.0).round() / 10.0;
        }
    }

    KnowledgeGraph {
        nodes,
        edges,
        layout_ms: (t0.elapsed().as_secs_f64() * 1000.0 * 100.0).round() / 100.0,
    }
}

/// Computes an explainable 4-axis Second Brain health score.
pub fn compute_brain_health(
    notes: &[NoteItem],
    tasks: &[TaskItem],
    orbs: &[OrbItem],
    runs: &[OrbRunItem],
    graph: &KnowledgeGraph,
    unlinked: &[MentionRecord],
) -> BrainHealth {
    let note_count = notes.len().max(1);
    let connected_notes = graph
        .nodes
        .iter()
        .filter(|n| n.kind == "note" && n.degree > 0)
        .count();
    let orphan_notes = notes.len().saturating_sub(connected_notes);
    let link_density_pct = ((connected_notes * 100) / note_count).min(100) as u8;

    let done_tasks = tasks.iter().filter(|t| t.status == "done").count();
    let task_completion_pct = if tasks.is_empty() {
        100
    } else {
        ((done_tasks * 100) / tasks.len()).min(100) as u8
    };

    let active_orbs = orbs.iter().filter(|o| !o.paused).count();
    let orb_points: u32 = if active_orbs > 0 { 22 } else { 8 } + if !runs.is_empty() { 8 } else { 0 };
    let link_points: u32 = (link_density_pct as u32 * 40) / 100;
    let task_points: u32 = (task_completion_pct as u32 * 20) / 100;
    let unlinked_penalty: u32 = (unlinked.len() as u32 * 2).min(12);
    let score = (10 + orb_points + link_points + task_points)
        .saturating_sub(unlinked_penalty)
        .min(100) as u8;

    let status = if score >= 80 {
        "healthy"
    } else if score >= 58 {
        "attention"
    } else {
        "critical"
    }
    .to_string();

    let mut recommendations = Vec::new();
    if !unlinked.is_empty() {
        recommendations.push(format!(
            "Convert {} unlinked plain-text mention(s) into canonical [[wikilinks]] in 1 click.",
            unlinked.len()
        ));
    }
    if orphan_notes > 0 {
        recommendations.push(format!(
            "Connect {orphan_notes} orphan note(s) into your knowledge graph to strengthen recall."
        ));
    }
    let urgent_open = tasks
        .iter()
        .filter(|t| (t.status == "todo" || t.status == "in-progress") && (t.priority == "urgent" || t.priority == "high"))
        .count();
    if urgent_open > 0 {
        recommendations.push(format!(
            "Resolve {urgent_open} high/urgent open commitment(s) tracked across your notes and Orbs."
        ));
    }
    if recommendations.is_empty() {
        recommendations.push("Your Local Brain graph, tasks, and autonomous Orbs are in strong health.".into());
    }

    BrainHealth {
        score,
        status,
        link_density_pct,
        task_completion_pct,
        orphan_notes,
        unlinked_opportunities: unlinked.len(),
        active_orbs,
        recommendations,
    }
}
