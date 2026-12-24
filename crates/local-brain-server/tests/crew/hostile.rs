//! Files somebody sends to stop the server, or that nobody can read.

use reqwest::Method;
use reqwest::multipart::{Form, Part};
use serde_json::Value;

use crate::case::{Case, OWNER, Server};
use crate::outside;

async fn upload(me: &Server, wid: &str, name: &str, data: &[u8], details: &str) -> (u16, Value) {
    let file = Part::bytes(data.to_vec()).file_name(name.to_string());
    let form = Form::new().part("file", file).text("metadata", details.to_string());
    let request = me.request(Method::POST, &format!("/api/w/{wid}/upload")).multipart(form).build().unwrap();
    let reply = me.http.execute(request).await.unwrap();
    (reply.status().as_u16(), reply.json().await.unwrap())
}

/// Uploads into the library and gives back what is said at the file.
async fn said_at(case: &Case, me: &Server, wid: &str, name: &str, data: &[u8]) -> String {
    let (status, made) = upload(me, wid, name, data, "{}").await;
    assert_eq!(status, 200, "{name}: {made}");
    let id = made["id"].as_str().unwrap().to_string();
    case.open(wid, OWNER, |ctx| ctx.get(&id, "artifact")).text("notice").to_string()
}

#[tokio::test]
async fn a_form_that_draws_itself_does_not_stop_the_server() {
    let case = Case::new();
    let (me, wid) = case.studio().await;
    let notice = said_at(&case, &me, &wid, "circle.pdf", &outside::draws_itself()).await;
    assert!(notice.contains("damaged") || notice.contains("too large"), "{notice}");
    let (status, made) = upload(&me, &wid, "circle.pdf", &outside::draws_itself(), r#"{"purpose":"brain"}"#).await;
    assert_eq!(status, 200, "{made}");
    assert!(made["unread"].is_string(), "{made}");
    let fine = said_at(&case, &me, &wid, "fine.pdf", &outside::says("carrier pigeon")).await;
    assert_eq!(fine, "");
}

#[tokio::test]
async fn a_small_file_that_unpacks_to_too_much_is_refused_as_too_large() {
    let case = Case::new();
    let (me, wid) = case.studio().await;
    // Over both limits, the server's and the Mac's.
    let file = outside::unpacks_to(700);
    assert!(file.len() < 5_000_000);
    let notice = said_at(&case, &me, &wid, "flat.pdf", &file).await;
    assert!(notice.contains("too large to read"), "{notice}");
}

#[tokio::test]
async fn damaged_and_locked_documents_say_so_in_plain_words() {
    let case = Case::new();
    let (me, wid) = case.studio().await;
    let whole = crew_core::documents::word("Plan", "The harbor opens in May.").unwrap();
    let cases = [
        ("cut.docx", whole[..whole.len() / 2].to_vec(), "damaged"),
        ("rubbish.pdf", b"this is no document".to_vec(), "damaged"),
        ("rubbish.xlsx", b"this is no workbook".to_vec(), "damaged"),
        ("locked.docx", outside::locked_word(), "password"),
        ("locked.pdf", outside::locked_pdf(), "password"),
    ];
    for (name, data, word) in cases {
        let (status, made) = upload(&me, &wid, name, &data, r#"{"purpose":"brain"}"#).await;
        assert_eq!(status, 200, "{name}: {made}");
        assert!(made["unread"].as_str().is_some_and(|why| why.contains(word)), "{name}: {made}");
        // And it stays at the file.
        let id = made["id"].as_str().unwrap().to_string();
        let notice = case.open(&wid, OWNER, |ctx| ctx.get(&id, "artifact")).text("notice").to_string();
        assert!(notice.contains(word), "{name}: {notice}");
    }
}
