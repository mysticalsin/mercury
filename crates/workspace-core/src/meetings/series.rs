//! Which meetings repeat. Nobody records a calendar series, so they are told apart by their title
//! and their people, and the person can correct it on each meeting.

use std::collections::{BTreeSet, HashMap};

use super::{MeetingRecord, minutes};
use crate::format::fm_str;

/// What a person writes on a meeting that belongs to no series.
pub const ALONE: &str = "-";

struct Group {
    name: String,
    people: BTreeSet<String>,
    members: Vec<usize>,
    chosen: bool,
}

fn people(meeting: &MeetingRecord) -> BTreeSet<String> {
    let names = meeting.attendees.iter().map(|name| name.trim().to_lowercase());
    names.filter(|name| !["", "you", "others"].contains(&name.as_str())).collect()
}

/// Half of the smaller list is in both. A list nobody filled in says nothing against it.
fn same_people(a: &BTreeSet<String>, b: &BTreeSet<String>) -> bool {
    let shared = a.intersection(b).count();
    a.is_empty() || b.is_empty() || shared * 2 >= a.len().min(b.len())
}

/// Writes on each meeting the name of the series it is part of.
pub(crate) fn mark(meetings: &mut [MeetingRecord]) {
    let mut oldest: Vec<usize> = (0..meetings.len()).collect();
    oldest.sort_by(|&a, &b| (&meetings[a].date, &meetings[a].created).cmp(&(&meetings[b].date, &meetings[b].created)));
    let mut groups: Vec<Group> = Vec::new();
    let mut named: HashMap<String, usize> = HashMap::new();
    // What the person said comes first, so that the rest can join it.
    for &at in &oldest {
        let Some(name) = fm_str(&meetings[at].extra, "series").map(|n| n.trim().to_string()) else { continue };
        if name.is_empty() || name == ALONE {
            continue;
        }
        let group = *named.entry(name.to_lowercase()).or_insert_with(|| {
            groups.push(Group { name: name.clone(), people: BTreeSet::new(), members: Vec::new(), chosen: true });
            groups.len() - 1
        });
        groups[group].members.push(at);
        groups[group].people.extend(people(&meetings[at]));
    }
    for &at in &oldest {
        let meeting = &meetings[at];
        let title = minutes::series(&meeting.title);
        if fm_str(&meeting.extra, "series").is_some_and(|n| !n.trim().is_empty()) || title.is_empty() {
            continue;
        }
        let people = people(meeting);
        let fits = |group: &Group| minutes::series(&group.name) == title && same_people(&group.people, &people);
        match groups.iter().position(fits) {
            Some(group) => {
                if !groups[group].chosen {
                    groups[group].name = meeting.title.clone();
                }
                groups[group].members.push(at);
                groups[group].people.extend(people);
            }
            None => groups.push(Group { name: meeting.title.clone(), people, members: vec![at], chosen: false }),
        }
    }
    for meeting in meetings.iter_mut() {
        meeting.series = None;
    }
    let mut taken: Vec<String> = Vec::new();
    for group in groups.iter().filter(|group| group.chosen || group.members.len() > 1) {
        // Two series of one title are told apart by who is in them.
        let mut name = group.name.clone();
        if taken.contains(&name.to_lowercase()) {
            name = format!("{name} ({})", group.people.iter().cloned().collect::<Vec<_>>().join(", "));
        }
        taken.push(name.to_lowercase());
        for &at in &group.members {
            meetings[at].series = Some(name.clone());
        }
    }
}
