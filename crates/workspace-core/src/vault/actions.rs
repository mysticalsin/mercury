//! Tasks made of a meeting's actions. Each remembers the meeting by its id and the action by its
//! text, so that a new title on either side loses nothing.

use super::*;
use crate::meetings::minutes;

fn link(title: &str) -> String {
    format!("[[{title}]]")
}

/// A task made by an earlier version has only the meeting's title, and the action as its own title.
pub(super) fn made_of(task: &TaskItem, meeting: &MeetingRecord, action: &str) -> bool {
    match fm_str(&task.extra, "meeting") {
        Some(id) => id == meeting.id && fm_str(&task.extra, "action").as_deref() == Some(action),
        None => {
            // Meetings that repeat share a title. The day in the text tells them apart.
            let day = !task.body.starts_with("From the meeting ") || task.body.contains(&format!(" on {}.", meeting.date));
            let titled = task.title == action.split_whitespace().collect::<Vec<_>>().join(" ");
            titled && day && task.source.as_deref() == Some(&*link(&meeting.title))
        }
    }
}

impl WorkspaceVault {
    /// Makes a task of every open action that has none yet, so asking twice is safe.
    pub fn tasks_from_actions(&self, id: &str) -> Result<Vec<TaskItem>> {
        let _lock = self.lock()?;
        let meeting = self.meeting(id)?;
        let source = link(&meeting.title);
        let known = self.load_tasks();
        let mut made = Vec::new();
        for action in meeting.action_items.iter().filter(|a| !a.done) {
            if known.iter().any(|t| made_of(t, &meeting, &action.text)) {
                continue;
            }
            // A day only when there is no doubt which. Other phrases stay as they were said.
            let due = action.due.as_deref().and_then(|said| match said {
                "by tomorrow" => due_date(&meeting.date)?.succ_opt().map(|day| day.to_string()),
                _ => due_date(said).map(|_| said.to_string()),
            });
            let mut body = format!("From the meeting {source} on {}.", meeting.date);
            if let Some(said) = action.due.as_deref().filter(|said| due.as_deref() != Some(*said)) {
                body += &format!("\nDue, as it was said: {said}.");
            }
            made.push(self.save_task_held(TaskEdit {
                title: Some(minutes::task_title(&action.text)),
                body: Some(body),
                assignee: action.owner.clone(),
                due,
                source: Some(source.clone()),
                tags: Some(vec!["meeting-action".into()]),
                action_of: Some((meeting.id.clone(), action.text.clone())),
                ..Default::default()
            })?);
        }
        Ok(made)
    }

    /// A day that was confirmed is written behind its action. The task made of it stays the task of
    /// that action, and gets the day.
    pub(super) fn follow_confirmed(&self, before: &MeetingRecord, after: &MeetingRecord) {
        for (old, new) in before.action_items.iter().zip(&after.action_items) {
            let Some(day) = new.text.strip_prefix(&format!("{} (due ", old.text)).and_then(|rest| rest.strip_suffix(')')) else { continue };
            for task in self.load_tasks().into_iter().filter(|t| made_of(t, before, &old.text)) {
                let due = task.due.is_none().then(|| day.to_string());
                let action_of = Some((after.id.clone(), new.text.clone()));
                let _ = self.save_task_held(TaskEdit { id: Some(task.id), due, action_of, ..Default::default() });
            }
        }
    }

    /// An action that was ticked or reworded on the meeting takes its task along. A task is never
    /// removed with its action.
    pub(super) fn follow_edited(&self, before: &MeetingRecord, after: &MeetingRecord) {
        let same_count = before.action_items.len() == after.action_items.len();
        for (at, old) in before.action_items.iter().enumerate() {
            let new = after.action_items.iter().find(|a| a.text == old.text).or_else(|| {
                // In its place, with words no action had. A day that was confirmed is followed above.
                let new = after.action_items.get(at).filter(|_| same_count)?;
                let fresh = !before.action_items.iter().any(|a| a.text == new.text);
                (fresh && !new.text.starts_with(&format!("{} (due ", old.text))).then_some(new)
            });
            let Some(new) = new.filter(|new| new.text != old.text || new.done != old.done) else { continue };
            for task in self.load_tasks().into_iter().filter(|t| made_of(t, before, &old.text)) {
                let renamed = task.title == minutes::task_title(&old.text) && new.text != old.text;
                let status = (new.done != old.done).then(|| if new.done { "done" } else { "todo" }.to_string());
                let title = renamed.then(|| minutes::task_title(&new.text));
                let action_of = Some((after.id.clone(), new.text.clone()));
                let _ = self.save_task_held(TaskEdit { id: Some(task.id), title, status, action_of, ..Default::default() });
            }
        }
    }

    /// Minutes that were accepted worded actions anew. Their tasks go with them, and keep their state.
    pub(super) fn follow_accepted(&self, before: &MeetingRecord, reworded: &[(String, String)]) {
        for task in self.load_tasks() {
            let Some((old, new)) = reworded.iter().find(|(old, _)| made_of(&task, before, old)) else { continue };
            // A title the person wrote stays.
            let title = (task.title == minutes::task_title(old)).then(|| minutes::task_title(new));
            let action_of = Some((before.id.clone(), new.clone()));
            let _ = self.save_task_held(TaskEdit { id: Some(task.id), title, action_of, ..Default::default() });
        }
    }

    /// Writes into an older task which action it was made of, while its title still says so.
    pub(super) fn remember_origin(&self, task: &mut TaskItem) {
        if task.extra.contains_key("meeting") || !task.tags.iter().any(|t| t == "meeting-action") {
            return;
        }
        let meetings = self.load_meetings();
        let origin = meetings.iter().find_map(|m| Some((&m.id, &m.action_items.iter().find(|a| made_of(task, m, &a.text))?.text)));
        if let Some((meeting, action)) = origin {
            task.extra.insert("meeting".into(), meeting.clone().into());
            task.extra.insert("action".into(), action.clone().into());
        }
    }

    /// Ticks or unticks the action a task was made of. The task is saved already, so a meeting
    /// that cannot be written now keeps its box as it is.
    pub(super) fn tick_actions(&self, task: &TaskItem, done: bool) {
        for mut meeting in self.load_meetings() {
            let mine: Vec<usize> = (0..meeting.action_items.len())
                .filter(|&at| meeting.action_items[at].done != done && made_of(task, &meeting, &meeting.action_items[at].text))
                .collect();
            if mine.is_empty() {
                continue;
            }
            mine.into_iter().for_each(|at| meeting.action_items[at].done = done);
            meeting.updated = now();
            let _ = self.put_meeting(&meeting);
        }
    }

    /// Gives the tasks of a meeting its new title. `before` is the meeting as it was.
    pub(super) fn follow_rename(&self, before: &MeetingRecord, title: &str) {
        let old = link(&before.title);
        for task in self.load_tasks().into_iter().filter(|t| t.source.as_deref() == Some(&*old)) {
            let action = before.action_items.iter().find(|a| made_of(&task, before, &a.text));
            if action.is_none() && fm_str(&task.extra, "meeting").as_deref() != Some(&*before.id) {
                continue;
            }
            let action_of = action.map(|a| (before.id.clone(), a.text.clone()));
            let _ = self.save_task_held(TaskEdit { id: Some(task.id), source: Some(link(title)), action_of, ..Default::default() });
        }
    }
}
