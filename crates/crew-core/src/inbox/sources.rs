//! Reading one connected account. Only GET requests, only headers and the first lines.

use std::sync::Arc;

use app_directory::directory::Values;
use chrono::{DateTime, NaiveDateTime, SecondsFormat};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::rules::{self, Mail};
use crate::apps::Hub;
use crate::attention::DAY;
use crate::entry::clip;
use crate::mail_send::message_id;
use crate::model_run::screened;

/// Mail and messages older than this are not asked about.
const SINCE: i64 = 14 * DAY;
/// Invitations this far ahead are listed.
const AHEAD: i64 = 30 * DAY;

/// One thing found in an account. Every text in it has been through defense.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(super) struct Found {
    /// The same thing found twice has the same key.
    pub key: String,
    /// `mail`, `mention`, `chat`, `invite`, `issue` or `review`.
    pub about: String,
    pub sender: String,
    pub name: String,
    pub title: String,
    pub excerpt: String,
    pub link: String,
    pub at: i64,
    /// What a reply is addressed to in that app: a mail's own id, or channel and message.
    pub reply: String,
    /// What to ask about to learn whether it still waits: a conversation, or an invitation's day.
    pub talk: String,
    /// A model said it does not need the person.
    #[serde(default)]
    pub aside: bool,
}

/// What Mercury reads in an account of this app, in the person's words. None when it reads nothing.
pub(super) fn reads(app: &str, scopes: &[String], mail: bool) -> Option<String> {
    let calendar = scopes.is_empty() || scopes.iter().any(|scope| scope.contains("Calendars."));
    let inbox = "Mail in your inbox from the last 14 days, the 20 newest conversations in Gmail or the 40 newest mails in Outlook and those already listed: sender, addresses, subject, the first lines and the date.";
    let invites = "Up to 50 calendar events of the next 30 days, for the invitations among them: who invites, the title, the date and the first lines.";
    let work = "Up to 30 open issues assigned to you and 30 reviews asked of you, and those already listed: author, title, the first lines and dates.";
    match app {
        "Gmail" => mail.then(|| inbox.into()),
        "Outlook" => match (mail, calendar) {
            (true, true) => Some(format!("{inbox} {invites}")),
            (true, false) => Some(inbox.into()),
            (false, true) => Some(invites.into()),
            _ => None,
        },
        "Google Calendar" => Some(invites.into()),
        "Slack" => Some("The 15 newest messages that mention you, your 20 most recently active direct messages and those already listed, of the last 14 days: who wrote, where, the first lines and the date.".into()),
        "GitHub" | "GitLab" | "GitLab (self-managed)" | "Jira Data Center" => Some(work.into()),
        _ => None,
    }
}

pub(super) struct Reader {
    pub hub: Arc<Hub>,
    pub person: String,
    pub account: String,
    pub app: String,
    /// The account's own addresses or name.
    pub me: Vec<String>,
    pub scopes: Vec<String>,
    pub mail: bool,
    pub now: i64,
    /// What is listed from this account and still open. A listing that stops short says nothing
    /// about these, so they are asked about one by one, or kept.
    pub waiting: Vec<Found>,
}

fn rfc3339(at: i64) -> String {
    DateTime::from_timestamp_millis(at).map(|at| at.to_rfc3339_opts(SecondsFormat::Secs, true)).unwrap_or_default()
}

fn stamp(written: &str) -> i64 {
    let zoned = DateTime::parse_from_rfc3339(written).map(|at| at.timestamp_millis());
    // Microsoft writes event times without a zone, which is UTC, and Jira without the colon.
    let bare = || NaiveDateTime::parse_from_str(written, "%Y-%m-%dT%H:%M:%S%.f").map(|at| at.and_utc().timestamp_millis());
    let jira = || DateTime::parse_from_str(written, "%Y-%m-%dT%H:%M:%S%.f%z").map(|at| at.timestamp_millis());
    zoned.or_else(|_| bare()).or_else(|_| jira()).unwrap_or(0)
}

fn word<'a>(value: &'a Value, path: &str) -> &'a str {
    value.pointer(path).and_then(Value::as_str).unwrap_or("")
}

fn list<'a>(value: &'a Value, path: &str) -> &'a [Value] {
    value.pointer(path).and_then(Value::as_array).map_or(&[], Vec::as_slice)
}

/// Outside words, screened and cut to a short line.
fn short(text: &str, most: usize) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    clip(screened(&line, &mut 0).trim(), most)
}

fn web(link: &str) -> String {
    let usable = link.starts_with("https://") || link.starts_with("http://");
    let plain = !link.chars().any(|c| c.is_whitespace() || c.is_control());
    if usable && plain && link.len() <= 2000 { link.into() } else { String::new() }
}

/// Gmail writes its snippet as HTML text.
fn unescaped(text: &str) -> String {
    let marks = [("&#39;", "'"), ("&quot;", "\""), ("&lt;", "<"), ("&gt;", ">"), ("&amp;", "&")];
    marks.iter().fold(text.to_string(), |text, (from, to)| text.replace(from, to))
}

impl Found {
    fn new(about: &str, key: &str) -> Self {
        Self { about: about.into(), key: clip(&key.to_lowercase(), 500), ..Self::default() }
    }

    fn by(mut self, sender: &str, name: &str) -> Self {
        self.sender = short(sender, 200);
        self.name = short(if name.is_empty() { sender } else { name }, 100);
        self
    }

    fn saying(mut self, title: &str, excerpt: &str, link: &str, at: i64) -> Self {
        (self.title, self.excerpt) = (short(title, 180), short(excerpt, 200));
        (self.link, self.at) = (web(link), at);
        self
    }
}

impl Reader {
    async fn get(&self, path: &str, query: &[(&str, &str)]) -> Result<Value, String> {
        let found = self.find(path, query).await?;
        found.ok_or_else(|| format!("{} no longer has what Mercury asked for.", self.app))
    }

    /// None when the app says the thing asked for is not there.
    async fn find(&self, path: &str, query: &[(&str, &str)]) -> Result<Option<Value>, String> {
        let query: Values = query.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        let answer = self.hub.mail_request(&self.person, &self.account, "GET", path, &query, None).await;
        let answer = answer.map_err(|error| error.to_string())?;
        if answer.status == 404 {
            return Ok(None);
        }
        if !(200..300).contains(&answer.status) {
            return Err(format!("{} answered {}.", self.app, answer.status));
        }
        let value: Value = serde_json::from_str(&answer.body)
            .map_err(|_| format!("{} did not answer in a way Mercury reads.", self.app))?;
        // Slack says it in the answer.
        if value["ok"] == false {
            let why = short(word(&value, "/error"), 80);
            if matches!(why.as_str(), "channel_not_found" | "thread_not_found") {
                return Ok(None);
            }
            return Err(match why.as_str() {
                "not_allowed_token_type" => "This Slack token cannot search for mentions. Connect with a user token, which starts with xoxp-.".into(),
                _ => format!("Slack answered: {why}"),
            });
        }
        Ok(Some(value))
    }

    /// The listed entries of one sort.
    fn listed<'a, 'b>(&'a self, about: &'b str) -> impl Iterator<Item = &'a Found> + use<'a, 'b> {
        self.waiting.iter().filter(move |found| found.about == about)
    }

    /// Conversations of listed entries of one sort that are not among the newest ones in `seen`.
    fn older(&self, about: &str, seen: &[&str]) -> Vec<&str> {
        let recent = self.listed(about).filter(|found| found.at >= self.now - SINCE);
        let mut talks: Vec<&str> = recent.map(|found| found.talk.as_str()).filter(|t| !seen.contains(t)).collect();
        talks.sort_unstable();
        talks.dedup();
        talks
    }

    /// Every address the person's mail arrives at, which need not be the one they sign in with.
    async fn addresses(&self) -> Result<Vec<String>, String> {
        let profile = self.get("/me", &[("$select", "mail,userPrincipalName,proxyAddresses")]).await?;
        let mut found = self.me.clone();
        found.extend(["/mail", "/userPrincipalName"].map(|path| word(&profile, path).to_string()));
        // Written as `SMTP:a@b`, and `smtp:a@b` for the other ones.
        let others = list(&profile, "/proxyAddresses").iter().filter_map(Value::as_str);
        found.extend(others.filter_map(|one| one.split_once(':')).map(|(_, address)| address.to_string()));
        found.retain(|address| !address.is_empty());
        Ok(found)
    }

    /// Everything in this account that needs the person. A list that could only be read in part is
    /// an error, so that nothing is dropped from the last whole one.
    pub(super) async fn read(&self) -> Result<Vec<Found>, String> {
        match self.app.as_str() {
            "Gmail" => self.gmail().await,
            "Outlook" => {
                let mut found = if self.mail { self.outlook(&self.addresses().await?).await? } else { vec![] };
                if self.scopes.is_empty() || self.scopes.iter().any(|scope| scope.contains("Calendars.")) {
                    found.extend(self.outlook_invites().await?);
                }
                Ok(found)
            }
            "Google Calendar" => self.google_invites().await,
            "Slack" => self.slack().await,
            "GitHub" => self.github().await,
            "GitLab" | "GitLab (self-managed)" => self.gitlab().await,
            "Jira Data Center" => self.jira().await,
            _ => Ok(vec![]),
        }
    }

    async fn gmail(&self) -> Result<Vec<Found>, String> {
        const MAIL: &str = "/gmail/v1/users/me";
        let q = "in:inbox newer_than:14d -category:promotions -category:social -category:updates -category:forums";
        let listed = self.get(&format!("{MAIL}/messages"), &[("q", q), ("maxResults", "40")]).await?;
        let mut threads: Vec<&str> = Vec::new();
        for message in list(&listed, "/messages") {
            let id = word(message, "/threadId");
            if !id.is_empty() && message_id(id) && !threads.contains(&id) && threads.len() < 20 {
                threads.push(id);
            }
        }
        let mut older = self.older("mail", &threads);
        older.retain(|id| !id.is_empty() && message_id(id));
        threads.extend(older);
        let mut found = Vec::new();
        for id in threads {
            let thread = self.find(&format!("{MAIL}/threads/{id}"), &[("format", "metadata")]).await?;
            // Deleted or archived there.
            let Some(thread) = thread else { continue };
            if !list(&thread, "/messages").iter().any(|m| labelled(m, "INBOX")) {
                continue;
            }
            let last = list(&thread, "/messages").iter().rev().find(|m| !labelled(m, "DRAFT"));
            // Answered: the person wrote last.
            let Some(last) = last.filter(|m| !labelled(m, "SENT")) else { continue };
            let headers: Vec<(String, String)> = list(last, "/payload/headers")
                .iter()
                .map(|h| (word(h, "/name").to_lowercase(), word(h, "/value").to_string()))
                .collect();
            let head = |name: &str| headers.iter().find(|(n, _)| n == name).map_or("", |(_, v)| v.as_str());
            let (from, name) = rules::address(head("from"));
            let to = rules::addresses(head("to"));
            let excerpt = unescaped(word(last, "/snippet"));
            let mail = Mail { from: &from, to: &to, subject: head("subject"), excerpt: &excerpt, headers: &headers };
            let own = word(last, "/id");
            let at = word(last, "/internalDate").parse().unwrap_or(0);
            if at < self.now - SINCE || !rules::mail_needs(&self.me, &mail) || !message_id(own) {
                continue;
            }
            let known = head("message-id");
            let key = format!("mail:{}", if known.is_empty() { own } else { known });
            let account = self.me.first().map_or("", String::as_str);
            let user = url::form_urlencoded::byte_serialize(account.as_bytes()).collect::<String>();
            let link = format!("https://mail.google.com/mail/?authuser={user}#all/{own}");
            let mut item = Found::new("mail", &key).by(&from, &name).saying(head("subject"), &excerpt, &link, at);
            (item.reply, item.talk) = (own.into(), id.into());
            found.push(item);
        }
        Ok(found)
    }

    async fn outlook(&self, me: &[String]) -> Result<Vec<Found>, String> {
        let since = format!("receivedDateTime ge {}", rfc3339(self.now - SINCE));
        let select = "id,subject,from,toRecipients,bodyPreview,receivedDateTime,webLink,conversationId,internetMessageId,internetMessageHeaders,inferenceClassification";
        let query = [("$filter", since.as_str()), ("$orderby", "receivedDateTime desc"), ("$top", "40"), ("$select", select)];
        let inbox = self.get("/me/mailFolders/inbox/messages", &query).await?;
        let query = [("$orderby", "sentDateTime desc"), ("$top", "100"), ("$select", "conversationId,sentDateTime")];
        let sent = match list(&inbox, "/value").is_empty() {
            true => Value::Null,
            false => self.get("/me/mailFolders/sentitems/messages", &query).await?,
        };
        let (mut inbox, mut sent) = (list(&inbox, "/value").to_vec(), list(&sent, "/value").to_vec());
        let newest: Vec<String> = inbox.iter().map(|m| word(m, "/conversationId").to_string()).collect();
        for talk in self.older("mail", &newest.iter().map(String::as_str).collect::<Vec<_>>()) {
            let filter = format!("conversationId eq '{}'", talk.replace('\'', "''"));
            // Microsoft does not order a filtered list, so it is put in order here.
            let query = [("$filter", filter.as_str()), ("$top", "50"), ("$select", select)];
            let mut more = list(&self.get("/me/mailFolders/inbox/messages", &query).await?, "/value").to_vec();
            more.sort_by_key(|m| std::cmp::Reverse(stamp(word(m, "/receivedDateTime"))));
            inbox.extend(more);
            let query = [("$filter", filter.as_str()), ("$top", "50"), ("$select", "conversationId,sentDateTime")];
            let replies = self.get("/me/mailFolders/sentitems/messages", &query).await?;
            sent.extend_from_slice(list(&replies, "/value"));
        }
        let mut seen: Vec<&str> = Vec::new();
        let mut found = Vec::new();
        for message in &inbox {
            let talk = word(message, "/conversationId");
            // Only the newest of a conversation says where it stands.
            if seen.contains(&talk) {
                continue;
            }
            seen.push(talk);
            let at = stamp(word(message, "/receivedDateTime"));
            let answered = sent
                .iter()
                .any(|s| word(s, "/conversationId") == talk && stamp(word(s, "/sentDateTime")) > at);
            if answered || word(message, "/inferenceClassification") == "other" {
                continue;
            }
            let from = word(message, "/from/emailAddress/address");
            let to: Vec<String> =
                list(message, "/toRecipients").iter().map(|r| word(r, "/emailAddress/address").to_string()).collect();
            let headers: Vec<(String, String)> = list(message, "/internetMessageHeaders")
                .iter()
                .map(|h| (word(h, "/name").to_lowercase(), word(h, "/value").to_string()))
                .collect();
            let (subject, excerpt) = (word(message, "/subject"), word(message, "/bodyPreview"));
            let mail = Mail { from, to: &to, subject, excerpt, headers: &headers };
            let own = word(message, "/id");
            if at < self.now - SINCE || !rules::mail_needs(me, &mail) || !message_id(own) {
                continue;
            }
            let known = word(message, "/internetMessageId");
            let key = format!("mail:{}", if known.is_empty() { own } else { known });
            let name = word(message, "/from/emailAddress/name");
            let mut item =
                Found::new("mail", &key).by(from, name).saying(subject, excerpt, word(message, "/webLink"), at);
            (item.reply, item.talk) = (own.into(), talk.into());
            found.push(item);
        }
        Ok(found)
    }

    async fn outlook_invites(&self) -> Result<Vec<Found>, String> {
        let (from, to) = (rfc3339(self.now), rfc3339(self.now + AHEAD));
        let select = "subject,organizer,responseStatus,isOrganizer,isCancelled,webLink,start,bodyPreview,iCalUId,createdDateTime";
        let query = [("startDateTime", from.as_str()), ("endDateTime", to.as_str()), ("$top", "50"), ("$select", select)];
        let answer = self.get("/me/calendarView", &query).await?;
        let open = |event: &&Value| {
            let response = word(event, "/responseStatus/response");
            matches!(response, "notResponded" | "none") && event["isOrganizer"] != true && event["isCancelled"] != true
        };
        let mut found: Vec<Found> = list(&answer, "/value")
            .iter()
            .filter(open)
            .map(|event| {
                let from = word(event, "/organizer/emailAddress/address");
                let title = format!("{} ({})", word(event, "/subject"), day(word(event, "/start/dateTime")));
                let mut item = Found::new("invite", &format!("invite:{}", word(event, "/iCalUId")))
                    .by(from, word(event, "/organizer/emailAddress/name"))
                    .saying(&title, word(event, "/bodyPreview"), word(event, "/webLink"), stamp(word(event, "/createdDateTime")));
                item.talk = day(word(event, "/start/dateTime")).into();
                item
            })
            .collect();
        let events = list(&answer, "/value");
        if events.len() >= 50 || !word(&answer, "/@odata.nextLink").is_empty() {
            let seen: Vec<String> =
                events.iter().map(|event| format!("invite:{}", word(event, "/iCalUId")).to_lowercase()).collect();
            self.keep_invites(&mut found, &seen);
        }
        Ok(found)
    }

    async fn google_invites(&self) -> Result<Vec<Found>, String> {
        let (from, to) = (rfc3339(self.now), rfc3339(self.now + AHEAD));
        let query = [("timeMin", from.as_str()), ("timeMax", to.as_str()), ("singleEvents", "true"),
            ("orderBy", "startTime"), ("maxResults", "50")];
        let answer = self.get("/calendar/v3/calendars/primary/events", &query).await?;
        let open = |event: &&Value| {
            let mine = list(event, "/attendees").iter().find(|a| a["self"] == true);
            event["status"] != "cancelled" && mine.is_some_and(|a| a["organizer"] != true && a["responseStatus"] == "needsAction")
        };
        let mut found: Vec<Found> = list(&answer, "/items")
            .iter()
            .filter(open)
            .map(|event| {
                let start = match word(event, "/start/dateTime") {
                    "" => word(event, "/start/date"),
                    at => at,
                };
                let title = format!("{} ({})", word(event, "/summary"), day(start));
                let mut item = Found::new("invite", &format!("invite:{}", word(event, "/iCalUID")))
                    .by(word(event, "/organizer/email"), word(event, "/organizer/displayName"))
                    .saying(&title, word(event, "/description"), word(event, "/htmlLink"), stamp(word(event, "/created")));
                item.talk = day(start).into();
                item
            })
            .collect();
        let events = list(&answer, "/items");
        if events.len() >= 50 || !word(&answer, "/nextPageToken").is_empty() {
            let seen: Vec<String> =
                events.iter().map(|event| format!("invite:{}", word(event, "/iCalUID")).to_lowercase()).collect();
            self.keep_invites(&mut found, &seen);
        }
        Ok(found)
    }

    /// Listed invitations still to come that a full calendar no longer reaches.
    fn keep_invites(&self, found: &mut Vec<Found>, seen: &[String]) {
        let today = rfc3339(self.now);
        let later = |item: &&Found| item.talk.as_str() >= day(&today) && !seen.contains(&item.key);
        found.extend(self.listed("invite").filter(later).cloned());
    }

    async fn slack(&self) -> Result<Vec<Found>, String> {
        let me = self.get("/auth.test", &[]).await?;
        let me = word(&me, "/user_id");
        if me.is_empty() {
            return Err("Slack did not say who this token belongs to.".into());
        }
        let since = self.now - SINCE;
        let seconds = |ts: &str| (ts.parse::<f64>().unwrap_or(0.0) * 1000.0) as i64;
        let mine = |message: &Value| word(message, "/user") == me;
        let mention = format!("<@{me}>");
        let query = [("query", mention.as_str()), ("sort", "timestamp"), ("count", "15")];
        let answer = self.get("/search.messages", &query).await?;
        let mut found = Vec::new();
        for hit in list(&answer, "/messages/matches") {
            let (channel, ts) = (word(hit, "/channel/id"), word(hit, "/ts"));
            if mine(hit) || seconds(ts) < since || channel.is_empty() {
                continue;
            }
            let link = word(hit, "/permalink");
            let thread = link.split_once("thread_ts=").map_or(ts, |(_, rest)| rest.split('&').next().unwrap_or(ts));
            // Both go into a request for a reply, so they have to be what they say.
            if !channel.chars().all(|c| c.is_ascii_alphanumeric()) || !thread.chars().all(|c| c.is_ascii_digit() || c == '.') {
                continue;
            }
            if self.answered(me, channel, ts, thread).await? {
                continue;
            }
            let place = format!("#{}", word(hit, "/channel/name"));
            let mut item = Found::new("mention", &format!("slack:{channel}:{ts}"))
                .by(word(hit, "/user"), word(hit, "/username"))
                .saying(&place, &word(hit, "/text").replace(&mention, "@you"), link, seconds(ts));
            item.reply = format!("{channel} {thread}");
            item.talk = format!("{channel} {ts} {thread}");
            found.push(item);
        }
        // Those listed before that the search no longer returns.
        for item in self.listed("mention").filter(|item| item.at >= since) {
            let mut parts = item.talk.split(' ');
            let (Some(channel), Some(ts), Some(thread)) = (parts.next(), parts.next(), parts.next()) else { continue };
            let again = found.iter().any(|other| other.key == item.key);
            if !again && !self.answered(me, channel, ts, thread).await? {
                found.push(item.clone());
            }
        }
        // The search is in order of time, which the list of channels is not.
        let query = [("query", "is:dm"), ("sort", "timestamp"), ("count", "100")];
        let answer = self.get("/search.messages", &query).await?;
        let mut channels: Vec<&str> = Vec::new();
        for hit in list(&answer, "/messages/matches") {
            let channel = word(hit, "/channel/id");
            let recent = seconds(word(hit, "/ts")) >= since && channel.starts_with('D');
            if recent && !channels.contains(&channel) && channels.len() < 20 {
                channels.push(channel);
            }
        }
        let older = self.older("chat", &channels);
        channels.extend(older);
        for channel in channels {
            if !channel.chars().all(|c| c.is_ascii_alphanumeric()) {
                continue;
            }
            let history = self.find("/conversations.history", &[("channel", channel), ("limit", "1")]).await?;
            let Some(history) = history else { continue };
            let Some(last) = list(&history, "/messages").first() else { continue };
            let ts = word(last, "/ts");
            let person = !mine(last) && last.get("bot_id").is_none() && last.get("subtype").is_none();
            if !person || seconds(ts) < since || !rules::asks(word(last, "/text")) {
                continue;
            }
            let writer = word(last, "/user");
            let who = self.get("/users.info", &[("user", writer)]).await?;
            let link = self.find("/chat.getPermalink", &[("channel", channel), ("message_ts", ts)]).await?;
            let link = link.unwrap_or_default();
            // A direct message that also mentions is one thing.
            let mut item = Found::new("chat", &format!("slack:{channel}:{ts}"))
                .by(writer, word(&who, "/user/real_name"))
                .saying("Direct message", word(last, "/text"), word(&link, "/permalink"), seconds(ts));
            (item.reply, item.talk) = (format!("{channel} {ts}"), channel.into());
            found.push(item);
        }
        Ok(found)
    }

    /// Answered when the person wrote after it, in its thread or in the channel. A message that is
    /// gone needs no answer.
    async fn answered(&self, me: &str, channel: &str, ts: &str, thread: &str) -> Result<bool, String> {
        let thread = [("channel", channel), ("ts", thread), ("limit", "100")];
        let replies = self.find("/conversations.replies", &thread).await?;
        let after = self.find("/conversations.history", &[("channel", channel), ("oldest", ts), ("limit", "30")]).await?;
        let (Some(replies), Some(after)) = (replies, after) else { return Ok(true) };
        let at = |ts: &str| ts.parse::<f64>().unwrap_or(0.0);
        let mut later = list(&replies, "/messages").iter().chain(list(&after, "/messages"));
        Ok(later.any(|m| word(m, "/user") == me && at(word(m, "/ts")) > at(ts)))
    }

    async fn github(&self) -> Result<Vec<Found>, String> {
        let mut found = Vec::new();
        // Reviews first: one that is also assigned is listed once, as a review.
        for (about, q) in [("review", "is:open archived:false is:pr review-requested:@me"),
            ("issue", "is:open archived:false assignee:@me")]
        {
            let answer = self.get("/search/issues", &[("q", q), ("sort", "updated"), ("per_page", "30")]).await?;
            found.extend(list(&answer, "/items").iter().map(|item| {
                let link = word(item, "/html_url");
                let author = word(item, "/user/login");
                Found::new(about, &format!("work:{link}"))
                    .by(author, "")
                    .saying(word(item, "/title"), word(item, "/body"), link, stamp(word(item, "/updated_at")))
            }));
            if list(&answer, "/items").len() >= 30 {
                found.extend(self.listed(about).cloned());
            }
        }
        Ok(found)
    }

    async fn gitlab(&self) -> Result<Vec<Found>, String> {
        let me = self.get("/user", &[]).await?;
        let me = word(&me, "/username").to_string();
        let mut found = Vec::new();
        let reviews = [("scope", "all"), ("state", "opened"), ("reviewer_username", me.as_str()), ("per_page", "30")];
        let issues = [("scope", "assigned_to_me"), ("state", "opened"), ("per_page", "30")];
        for (about, path, query) in [("review", "/merge_requests", &reviews[..]), ("issue", "/issues", &issues[..])] {
            let answer = self.get(path, query).await?;
            found.extend(list(&answer, "").iter().map(|item| {
                let link = word(item, "/web_url");
                Found::new(about, &format!("work:{link}"))
                    .by(word(item, "/author/username"), word(item, "/author/name"))
                    .saying(word(item, "/title"), word(item, "/description"), link, stamp(word(item, "/updated_at")))
            }));
            if list(&answer, "").len() >= 30 {
                found.extend(self.listed(about).cloned());
            }
        }
        Ok(found)
    }

    async fn jira(&self) -> Result<Vec<Found>, String> {
        let jql = "assignee = currentUser() AND resolution = Unresolved ORDER BY updated DESC";
        let query = [("jql", jql), ("maxResults", "30"), ("fields", "summary,reporter,updated,description")];
        let answer = self.get("/rest/api/2/search", &query).await?;
        let mut found: Vec<Found> = list(&answer, "/issues")
            .iter()
            .map(|issue| {
                let key = word(issue, "/key");
                // The issue's own address starts with the site's.
                let site = word(issue, "/self").split_once("/rest/").map_or("", |(site, _)| site);
                let link = if site.is_empty() { String::new() } else { format!("{site}/browse/{key}") };
                Found::new("issue", &format!("work:{site}:{key}"))
                    .by(word(issue, "/fields/reporter/name"), word(issue, "/fields/reporter/displayName"))
                    .saying(&format!("{key} {}", word(issue, "/fields/summary")), word(issue, "/fields/description"), &link,
                        stamp(word(issue, "/fields/updated")))
            })
            .collect();
        if found.len() >= 30 {
            found.extend(self.listed("issue").cloned());
        }
        Ok(found)
    }
}

fn labelled(message: &Value, label: &str) -> bool {
    list(message, "/labelIds").iter().any(|l| l == label)
}

/// The day of a time as written, for a title.
fn day(written: &str) -> &str {
    written.get(..10).unwrap_or(written)
}
