//! The knowledge graph of a vault: links between notes, tasks, orbs and skills, a stable
//! layout for drawing it, plain mentions that could be links, and how well it is connected.

use std::collections::{HashMap, HashSet};

use aho_corasick::{AhoCorasick, MatchKind};
use serde::{Deserialize, Serialize};

use crate::format::{NoteItem, OrbItem, SkillItem, TaskItem};
use crate::hindsight::{HindsightGraphEdge, HindsightGraphNode, HindsightGraphPayload};
use crate::links::find_unlinked_mentions;
use crate::names::NoteNames;

/// A drawing with more nodes than this cannot be read. The best connected ones are kept.
const MOST_NODES: usize = 300;
/// Records added to the mind graph beside its own dots.
const MOST_RECORDS: usize = 60;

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
    /// Nodes in the whole vault. `nodes` holds the best connected ones when there are many.
    pub total_nodes: usize,
    pub layout_ms: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BrainHealth {
    /// The average of the two shares below. Unknown in an empty vault.
    pub score: Option<u8>,
    pub status: String, // healthy | attention | critical | empty
    /// Notes with at least one link.
    pub link_density_pct: Option<u8>,
    /// Tasks that are done, cancelled ones left out.
    pub task_completion_pct: Option<u8>,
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

/// The search for mentions stops here, so a count of this many says "at least".
pub(crate) const MOST_MENTIONS: usize = 60;

pub(crate) fn at_least(mentions: usize, one: &str, many: &str) -> String {
    let found = crate::insights::counted(mentions, one, many);
    if mentions == MOST_MENTIONS { format!("At least {found}") } else { found }
}

/// Finds notes that name another note in plain text without linking to it.
pub fn scan_all_unlinked_mentions(notes: &[NoteItem], most: usize) -> Vec<MentionRecord> {
    mentions(notes, None, most)
}

pub(crate) fn mentions_of(notes: &[NoteItem], target: &NoteItem, most: usize) -> Vec<MentionRecord> {
    mentions(notes, Some(&target.id), most)
}

fn mentions(notes: &[NoteItem], only: Option<&str>, most: usize) -> Vec<MentionRecord> {
    let mut names: Vec<&str> = Vec::new();
    let mut owners: Vec<&NoteItem> = Vec::new();
    // A locked note may be linked to, but its title is not looked for in other notes.
    for note in notes.iter().filter(|n| !n.locked && only.is_none_or(|id| n.id == id)) {
        for name in std::iter::once(&note.title).chain(&note.aliases).map(|n| n.trim()).filter(|n| n.len() >= 4) {
            names.push(name);
            owners.push(note);
        }
    }
    let Ok(finder) = AhoCorasick::builder().ascii_case_insensitive(true).match_kind(MatchKind::Standard).build(&names) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for source in notes.iter().filter(|n| !n.locked) {
        let mut seen: HashSet<&str> = HashSet::new();
        for found in finder.find_overlapping_iter(&source.body) {
            let target = owners[found.pattern().as_usize()];
            if target.id == source.id || !seen.insert(&target.id) || source.outgoing_links.iter().any(|l| target.answers_to(l)) {
                continue;
            }
            // The finder also matches inside code, links and longer words. This does not.
            let names: Vec<&str> = std::iter::once(target.title.trim()).chain(target.aliases.iter().map(|a| a.trim())).filter(|n| n.len() >= 4).collect();
            let Some(hit) = find_unlinked_mentions(&source.body, &names, 1).into_iter().next() else { continue };
            out.push(MentionRecord {
                source_note_id: source.id.clone(),
                source_title: source.title.clone(),
                source_path: source.path.clone(),
                target_note_id: target.id.clone(),
                target_title: target.title.clone(),
                matched_text: hit.matched_text,
                excerpt: hit.excerpt,
            });
            if out.len() >= most {
                return out;
            }
        }
    }
    out
}

fn fnv1a(s: &str) -> u32 {
    let mut h: u32 = 2166136261;
    for b in s.as_bytes() {
        h ^= *b as u32;
        h = h.wrapping_mul(16777619);
    }
    h
}

/// Builds the graph and a layout that is the same every time for the same vault.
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
    let names = NoteNames::of(notes);

    for n in notes {
        let nid = format!("note:{}", n.id);
        nodes.push(GraphNode {
            id: nid,
            kind: "note".into(),
            label: n.title.clone(),
            path: Some(n.path.clone()),
            group: n.department.clone().unwrap_or_else(|| n.category.clone()),
            degree: 0,
            fx: 0.0,
            fy: 0.0,
            meta: if n.locked { "Locked".into() } else { format!("{} · {}", crate::insights::counted(n.word_count, "word", "words"), n.category) },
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
        if let Some(target_nid) = t.source.as_ref().and_then(|src| names.find(src, "")).map(|n| format!("note:{}", n.id)) {
            edges.push(GraphEdge {
                from: tid.clone(),
                to: target_nid,
                kind: "task_source".into(),
                label: Some("source".into()),
            });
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
            meta: crate::insights::counted(o.tools.len(), "tool", "tools"),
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
            meta: s.description.chars().take(80).collect(),
        });
    }

    // Verified wikilink edges
    for n in notes {
        let from_id = format!("note:{}", n.id);
        for link in &n.outgoing_links {
            if let Some(to_id) = names.find(link, &n.folder).map(|t| format!("note:{}", t.id))
                && to_id != from_id {
                    edges.push(GraphEdge {
                        from: from_id.clone(),
                        to: to_id,
                        kind: "wikilink".into(),
                        label: None,
                    });
                }
        }
    }

    for m in unlinked {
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

    let total_nodes = nodes.len();
    if total_nodes > MOST_NODES {
        nodes.sort_by(|a, b| b.degree.cmp(&a.degree).then(a.id.cmp(&b.id)));
        nodes.truncate(MOST_NODES);
        let kept: HashSet<&str> = nodes.iter().map(|n| n.id.as_str()).collect();
        edges.retain(|e| kept.contains(e.from.as_str()) && kept.contains(e.to.as_str()));
    }
    let id_to_idx: HashMap<String, usize> = nodes.iter().enumerate().map(|(i, n)| (n.id.clone(), i)).collect();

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
        total_nodes,
        layout_ms: (t0.elapsed().as_secs_f64() * 1000.0 * 100.0).round() / 100.0,
    }
}

/// Draws the people, companies and projects of the records into the mind graph: one dot each, in the
/// middle of the notes and meetings that say something about them. `records` are id, name, kind and
/// the ids of those notes and meetings.
pub fn add_records(payload: &mut HindsightGraphPayload, records: &[(String, String, String, Vec<String>)]) {
    for (id, name, kind, sources) in records.iter().take(MOST_RECORDS) {
        let dots: Vec<&HindsightGraphNode> = payload.nodes.iter().filter(|n| sources.contains(&n.source_id)).collect();
        // One with no note or meeting in the drawing would float alone.
        if dots.is_empty() {
            continue;
        }
        let count = dots.len() as f32;
        let at = |of: fn(&HindsightGraphNode) -> f32| dots.iter().map(|n| of(n)).sum::<f32>() / count;
        let mut node = dots[0].clone();
        let (fx, fy) = (at(|n| n.fx), at(|n| n.fy));
        let ends: Vec<String> = dots.iter().map(|n| n.id.clone()).collect();
        node.id = format!("record:{id}");
        node.source_id = id.clone();
        node.source_kind = "record".into();
        node.fact_type = "world".into();
        node.entity_type = Some(match kind.as_str() {
            "company" => "Account",
            "project" => "Project",
            _ => "Person",
        }.into());
        node.label = name.clone();
        node.snippet = format!("In {} of your notes and meetings.", ends.len());
        node.path = None;
        node.entities = vec![name.clone()];
        node.tags = Vec::new();
        node.degree = ends.len();
        node.proof_count = ends.len();
        (node.fx, node.fy) = (fx + 24.0, fy - 24.0);
        for to in ends {
            payload.edges.push(HindsightGraphEdge {
                from: node.id.clone(),
                to,
                link_type: "entity".into(),
                weight: 1.0,
                entity_name: Some(name.clone()),
                label: Some(name.clone()),
            });
        }
        payload.nodes.push(node);
    }
}

/// How connected the notes are and how many tasks are done. Nothing here is a fixed number.
pub fn compute_brain_health(notes: &[NoteItem], tasks: &[TaskItem], orbs: &[OrbItem], unlinked: &[MentionRecord]) -> BrainHealth {
    let mut linked: HashSet<&str> = HashSet::new();
    let names = NoteNames::of(notes);
    for note in notes {
        for link in &note.outgoing_links {
            if let Some(target) = names.find(link, &note.folder).filter(|t| t.id != note.id) {
                linked.extend([note.id.as_str(), &target.id]);
            }
        }
    }
    let share = |part: usize, whole: usize| (whole > 0).then(|| (part * 100 / whole) as u8);
    // The links of a locked note cannot be read, so it is not counted as having none.
    let readable: Vec<&NoteItem> = notes.iter().filter(|note| !note.locked).collect();
    let connected = readable.iter().filter(|note| linked.contains(note.id.as_str())).count();
    // A single note has nothing to link to.
    let can_link = readable.len() > 1;
    let link_density_pct = share(connected, readable.len()).filter(|_| can_link);
    let done = tasks.iter().filter(|t| t.status == "done").count();
    let open = tasks.iter().filter(|t| t.status == "todo" || t.status == "in-progress").count();
    let task_completion_pct = share(done, done + open);
    // The card says how connected the notes are. Tasks are shown beside it and not mixed in.
    let score = link_density_pct;
    let status = match score {
        None => "empty",
        Some(70..) => "healthy",
        // A few notes without links are no alarm.
        Some(_) if readable.len() < 20 => "attention",
        Some(40..) => "attention",
        Some(_) => "critical",
    };
    let orphan_notes = if can_link { readable.len() - connected } else { 0 };
    let count = |n: usize, one: &str, many: &str| format!("{n} {}", if n == 1 { one } else { many });
    let mut recommendations = Vec::new();
    if !unlinked.is_empty() {
        recommendations.push(format!("{} could become links.", at_least(unlinked.len(), "plain mention", "plain mentions")));
    }
    if orphan_notes > 0 {
        recommendations.push(format!("{} no link to or from another note.", count(orphan_notes, "note has", "notes have")));
    }
    let pressing = tasks.iter().filter(|t| (t.status == "todo" || t.status == "in-progress") && matches!(t.priority.as_str(), "urgent" | "high")).count();
    if pressing > 0 {
        recommendations.push(format!("{} still open.", count(pressing, "high priority task is", "high priority tasks are")));
    }
    BrainHealth {
        score,
        status: status.into(),
        link_density_pct,
        task_completion_pct,
        orphan_notes,
        unlinked_opportunities: unlinked.len(),
        active_orbs: orbs.iter().filter(|o| !o.paused).count(),
        recommendations,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vault::tests::{note, task};

    #[test]
    fn an_open_task_does_not_change_how_connected_the_notes_are() {
        let notes = [note("a", "Harbour", "See [[Log]]."), note("b", "Log", "See [[Harbour]].")];
        let health = compute_brain_health(&notes, &[task("t", "todo", None)], &[], &[]);
        assert_eq!((health.score, health.status.as_str()), (Some(100), "healthy"));
    }

    #[test]
    fn a_record_is_drawn_beside_the_notes_that_speak_of_it() {
        let dir = tempfile::tempdir().unwrap();
        let vault = crate::WorkspaceVault::open_or_init(dir.path(), "Graph").unwrap();
        let edit = crate::NoteEdit { title: Some("Call".into()), body: Some("Acme".into()), ..Default::default() };
        let made = vault.save_note(edit).unwrap();
        let mut graph = vault.hindsight_graph();
        let before = graph.nodes.len();
        let records = [
            ("r1".to_string(), "Acme".to_string(), "company".to_string(), vec![made.id.clone()]),
            ("r2".to_string(), "Nobody".to_string(), "person".to_string(), vec!["gone".to_string()]),
        ];
        add_records(&mut graph, &records);
        assert_eq!(graph.nodes.len(), before + 1);
        let drawn = graph.nodes.last().unwrap();
        assert_eq!((drawn.label.as_str(), drawn.source_kind.as_str()), ("Acme", "record"));
        assert!(graph.edges.iter().any(|edge| edge.from == drawn.id));
    }

    #[test]
    fn a_locked_note_does_not_lower_the_score() {
        let mut locked = note("c", "Locked note", "[Locked Note]");
        locked.locked = true;
        let mut notes = vec![note("a", "One", "See [[Two]]."), note("b", "Two", "Text"), locked];
        notes[0].outgoing_links = vec!["Two".into()];
        let health = compute_brain_health(&notes, &[], &[], &[]);
        assert_eq!((health.link_density_pct, health.orphan_notes), (Some(100), 0));
    }

    #[test]
    fn mentions_ignore_code_links_and_longer_words() {
        let notes = [
            note("a", "Harbour plan", "Nothing"),
            note("b", "One", "The harbour plan is ready."),
            note("c", "Two", "See [[Harbour plan]] and the harbour plan."),
            note("d", "Three", "`Harbour plan` and harbour planning"),
        ];
        let found = scan_all_unlinked_mentions(&notes, 10);
        assert_eq!(found.len(), 1);
        assert_eq!((found[0].source_note_id.as_str(), found[0].matched_text.as_str()), ("b", "harbour plan"));
        assert_eq!(mentions_of(&notes, &notes[0], 10).len(), 1);
        assert!(mentions_of(&notes, &notes[1], 10).is_empty());
    }

    #[test]
    fn health_has_no_number_without_something_to_measure() {
        let empty = compute_brain_health(&[], &[], &[], &[]);
        assert_eq!((empty.score, empty.link_density_pct, empty.task_completion_pct), (None, None, None));
        assert!(empty.recommendations.is_empty());
        let alone = compute_brain_health(&[note("a", "Alpha", "")], &[], &[], &[]);
        assert_eq!((alone.status.as_str(), alone.score, alone.orphan_notes), ("empty", None, 0), "one note has nothing to link to");
        assert!(alone.recommendations.is_empty());

        let notes = [note("a", "Alpha", "[[Beta|b]]"), note("b", "Beta", ""), note("c", "Gamma", "[[Nowhere]]"), note("d", "Delta", "")];
        let tasks = [task("1", "done", None), task("2", "todo", None), task("3", "cancelled", None)];
        let health = compute_brain_health(&notes, &tasks, &[], &[]);
        assert_eq!((health.link_density_pct, health.task_completion_pct, health.score), (Some(50), Some(50), Some(50)));
        assert_eq!(health.orphan_notes, 2);
    }

    #[test]
    fn a_large_vault_draws_its_best_connected_part() {
        let notes: Vec<_> = (0..1_200).map(|i| note(&format!("n{i}"), &format!("Note {i}"), if i < 40 { "[[Note 0]]" } else { "" })).collect();
        let started = std::time::Instant::now();
        let graph = build_knowledge_graph(&notes, &[], &[], &[], &[]);
        assert_eq!((graph.nodes.len(), graph.total_nodes), (MOST_NODES, 1_200));
        assert_eq!(graph.edges.len(), 39);
        assert!(started.elapsed().as_secs() < 10);
    }
}
