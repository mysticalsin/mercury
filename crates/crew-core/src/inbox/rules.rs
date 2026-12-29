//! What is addressed to the person and has no answer, worked out by code. Nothing here reads or
//! changes anything.

/// A mail as far as the rules need it.
#[derive(Default)]
pub(super) struct Mail<'a> {
    pub from: &'a str,
    pub to: &'a [String],
    pub subject: &'a str,
    pub excerpt: &'a str,
    /// Header names in small letters.
    pub headers: &'a [(String, String)],
}

/// Words that ask for something, in the languages Mercury's people write most.
const ASKS: [&str; 12] = ["can you", "could you", "would you", "will you", "let me know", "please ",
    "pouvez-vous", "pourriez-vous", "peux-tu", "merci de", "pode me", "poderia"];
/// Senders that nobody reads an answer from.
const MACHINES: [&str; 12] = ["noreply", "no-reply", "donotreply", "do-not-reply", "notification", "notify",
    "newsletter", "mailer-daemon", "postmaster", "automated", "bounce", "alerts"];
/// Mail providers anybody can have an address at. Their domain is never muted whole.
const PUBLIC: [&str; 34] = ["gmail.com", "googlemail.com", "outlook.com", "hotmail.com", "hotmail.fr", "live.com",
    "live.fr", "msn.com", "yahoo.com", "yahoo.fr", "yahoo.co.uk", "ymail.com", "icloud.com", "me.com", "mac.com",
    "aol.com", "proton.me", "protonmail.com", "pm.me", "gmx.com", "gmx.de", "gmx.net", "web.de", "mail.com",
    "yandex.com", "yandex.ru", "zoho.com", "orange.fr", "wanadoo.fr", "free.fr", "laposte.net", "sfr.fr", "qq.com",
    "163.com"];

/// Whether words ask the reader for something.
pub(super) fn asks(text: &str) -> bool {
    let text = text.to_lowercase();
    text.contains('?') || ASKS.iter().any(|words| text.contains(words))
}

/// A newsletter, a notice or anything else a machine sent to many.
fn automated(mail: &Mail) -> bool {
    let local = mail.from.split('@').next().unwrap_or("").to_lowercase();
    let listed = mail.headers.iter().any(|(name, value)| match name.as_str() {
        "list-unsubscribe" | "list-id" => true,
        "precedence" => ["bulk", "list", "junk"].iter().any(|kind| value.eq_ignore_ascii_case(kind)),
        "auto-submitted" => !value.eq_ignore_ascii_case("no"),
        _ => false,
    });
    listed || MACHINES.iter().any(|word| local.contains(word))
}

/// A question to the person themselves. A copy, their own mail and a machine's are left out.
pub(super) fn mail_needs(me: &[String], mail: &Mail) -> bool {
    let mine = |address: &str| me.iter().any(|one| one.eq_ignore_ascii_case(address));
    let to_me = mail.to.iter().any(|to| mine(to));
    // The address goes into a request for a reply, so it has to be one and nothing else.
    let plain = !mail.from.is_empty() && !mail.from.chars().any(char::is_whitespace);
    to_me && plain && !mine(mail.from) && !automated(mail) && (asks(mail.subject) || asks(mail.excerpt))
}

/// `Name <a@b>` or `a@b` as the address and the name.
pub(super) fn address(written: &str) -> (String, String) {
    match written.rsplit_once('<') {
        Some((name, rest)) => {
            let address = rest.split('>').next().unwrap_or("").trim().to_string();
            (address, name.trim().trim_matches('"').trim().to_string())
        }
        None => (written.trim().to_string(), String::new()),
    }
}

/// The addresses of a To line.
pub(super) fn addresses(line: &str) -> Vec<String> {
    let (mut found, mut part, mut quoted) = (Vec::new(), String::new(), false);
    for c in line.chars().chain([',']) {
        match c {
            '"' => quoted = !quoted,
            ',' | ';' if !quoted => {
                let one = address(&std::mem::take(&mut part)).0;
                if !one.is_empty() {
                    found.push(one);
                }
                continue;
            }
            _ => {}
        }
        part.push(c);
    }
    found
}

/// The domain of an address, or nothing for a login.
pub(super) fn domain(sender: &str) -> Option<String> {
    sender.rsplit_once('@').map(|(_, domain)| domain.to_lowercase()).filter(|domain| !domain.is_empty())
}

pub(super) fn public(domain: &str) -> bool {
    PUBLIC.contains(&domain)
}

/// What to offer to mute after a dismissal: three of a company's domain offer the domain, two of
/// one sender the sender.
pub(super) fn offer(sender: &str, from_sender: i64, from_domain: i64) -> Option<String> {
    let company = domain(sender).filter(|domain| !public(domain));
    match company {
        Some(domain) if from_domain >= 3 => Some(format!("@{domain}")),
        _ => (from_sender >= 2 && !sender.is_empty()).then(|| sender.to_lowercase()),
    }
}

/// Whether a muted value covers this sender.
pub(super) fn covers(muted: &str, sender: &str) -> bool {
    let sender = sender.to_lowercase();
    match muted.strip_prefix('@') {
        Some(muted) => domain(&sender).is_some_and(|domain| domain == muted),
        None => muted == sender,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mail(from: &str, to: &str, subject: &str, headers: &[(&str, &str)]) -> bool {
        let to = addresses(to);
        let headers: Vec<(String, String)> = headers.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect();
        mail_needs(&["me@acme.example".into()], &Mail { from, to: &to, subject, excerpt: "", headers: &headers })
    }

    #[test]
    fn only_a_question_to_the_person_from_a_person_counts() {
        let me = "\"Doe, Me\" <ME@acme.example>, other@acme.example";
        assert!(mail("ann@client.example", me, "Can you send it", &[]));
        assert!(mail("ann@client.example", me, "Friday?", &[("auto-submitted", "no")]));
        assert!(!mail("ann@client.example", me, "Minutes of Friday", &[]));
        assert!(!mail("ann@client.example", "boss@acme.example", "Friday?", &[]), "only in copy");
        assert!(!mail("me@acme.example", me, "Friday?", &[]));
        assert!(!mail("no-reply@shop.example", me, "Did you like it?", &[]));
        assert!(!mail("ann@client.example", me, "Offers?", &[("list-unsubscribe", "<x>")]));
        assert!(!mail("ann@client.example", me, "Offers?", &[("precedence", "bulk")]));
    }

    #[test]
    fn a_domain_is_offered_after_three_and_never_a_public_one() {
        assert_eq!(offer("ann@client.example", 1, 1), None);
        assert_eq!(offer("Ann@client.example", 2, 2), Some("ann@client.example".into()));
        assert_eq!(offer("ann@client.example", 1, 3), Some("@client.example".into()));
        assert_eq!(offer("ann@gmail.com", 1, 9), None);
        assert_eq!(offer("ann@gmail.com", 2, 9), Some("ann@gmail.com".into()));
        assert!(covers("@client.example", "Bo@Client.example") && !covers("@client.example", "bo@x.client.example"));
    }
}
