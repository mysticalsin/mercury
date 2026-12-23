//! Where Hover keeps out, decided by what an app is (its bundle id) and what a page is (its
//! address), not by the name either shows, which changes with the language of the Mac.

use std::sync::LazyLock;

use anyhow::{Result, ensure};
use reflexdesk::guard;
use reflexdesk::model::WindowInfo;
use reflexdesk::platform::AppIdentity;
use regex::Regex;

pub const PRIVATE: &str = "Hover never reads or controls password managers, private browser windows, Notes or Mercury itself.";
pub const SECRET: &str = "Hover never types into password, code or card fields.";
const TERMINAL: &str = "Hover never reads or types into a terminal, a script editor or a code editor with a terminal in it.";
const UNKNOWN: &str = "Hover cannot tell what this app is, so nothing was read.";

const MERCURY: &str = "dev.rain.mercury";
/// Notes is here because an unlocked locked note looks like any other, so none of them is read.
static PRIVATE_BUNDLE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^com\.apple\.(?:passwords|keychainaccess|notes)$|1password|onepassword|bitwarden|lastpass|dashlane|nordpass|nordsec|enpass|keeper|keepass|strongbox|proton\.?pass|roboform|macpass|authy|authenticator|com\.outercorner\.secrets")
        .expect("pattern")
});
static TERMINAL_BUNDLE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^com\.apple\.(?:terminal|scripteditor2)$|iterm|^dev\.warp\.|kitty|alacritty|wezterm|ghostty|^co\.zeit\.hyper$|^org\.tabby$|termius|^com\.raphaelamorim\.rio$|^com\.microsoft\.vscode|^com\.visualstudio\.code|^com\.todesktop\.230313mzl4w4u92$|^com\.exafunction\.windsurf|^dev\.zed\.|^com\.apple\.dt\.xcode$|^com\.jetbrains\.|^com\.google\.(?:android\.studio|antigravity)|^com\.trae\.|^com\.sublimetext\.|^com\.panic\.nova$|^org\.vim\.macvim$|^org\.gnu\.emacs|^com\.qvacua\.vimr$|^com\.neovide\.")
        .expect("pattern")
});
const SETTINGS: &str = "com.apple.systempreferences";
/// The passwords pane of System Settings, in English, French, Portuguese and Spanish.
static PASSWORD_PANE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^\s*(?:passwords?|mots? de passe|senhas?|palavras?.passe|contrase[nñ]as?)\b").expect("pattern")
});
/// Names of the same places, for apps that are asked for by name.
static PRIVATE_NAME: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^(?:mercury|mercury-desktop|notes|notas|passwords|mots de passe|senhas|contraseñas|keychain access|trousseaux d.accès|acesso às chaves|acceso a llaveros|1password.*|bitwarden|lastpass|dashlane|proton pass|nordpass|enpass|keeper.*|keepass.*|strongbox.*|secrets|authy.*)$")
        .expect("pattern")
});
static TERMINAL_NAME: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^(?:terminal|iterm2?|warp|kitty|alacritty|wezterm|ghostty|hyper|tabby|script editor|éditeur de script|editor de scripts?)$")
        .expect("pattern")
});
/// How private windows are titled in English, French, Portuguese and Spanish.
static PRIVATE_TITLE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r"(?i)incognito|inc[oó]gnito|inprivate|private (?:browsing|window|session)|tor browser|",
        r"navigation priv[eé]e|fen[eê]tre (?:de navigation )?priv[eé]e|",
        r"(?:navega[cç][aã]o|janela|guia|aba|separador) (?:an[oôó]nim[ao]|privativ[ao]|privad[ao])|",
        r"navegaci[oó]n privada|(?:ventana|pesta[nñ]a) (?:privada|de inc[oó]gnito)|",
        r"^\s*(?:private|priv[eé]e?|privad[ao]|an[oôó]nim[ao])\s*$|[—–-] (?:private|priv[eé]e?|privad[ao])$",
    ))
    .expect("pattern")
});
/// Browsers whose private windows Hover can recognize.
static KNOWN_BROWSER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^(?:com\.apple\.safari(?:technologypreview)?|com\.google\.chrome(?:\.(?:beta|dev|canary))?|org\.chromium\.chromium|com\.microsoft\.edgemac(?:\.\w+)?|com\.brave\.browser(?:\.\w+)?|org\.mozilla\.(?:firefox|firefoxdeveloperedition|nightly))$")
        .expect("pattern")
});
static OTHER_BROWSER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^(?:company\.thebrowser\.|com\.operasoftware\.|com\.vivaldi\.|com\.kagi\.|app\.zen-browser\.|org\.torproject\.)")
        .expect("pattern")
});
/// Fields Hover never types into, in English, French, Portuguese and Spanish.
static SECRET_FIELD: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r"(?i)AXSecureTextField|pass ?word|passcode|passphrase|\bpin\b|\bnip\b|cvv|cvc|security code|card ?number|credit card|debit card|expir|one.time|verification code|\botp\b|2fa|secret|api ?key|\btoken\b|recovery (?:code|key)|social security|\bssn\b|\biban\b|",
        r"mot de passe|code (?:de )?(?:v[eé]rification|s[eé]curit[eé]|confidentiel|secret)|cryptogramme|num[eé]ro de (?:la )?carte|carte (?:bancaire|de cr[eé]dit)|cl[eé] (?:secr[eè]te|api|de r[eé]cup[eé]ration)|jeton|s[eé]curit[eé] sociale|assurance sociale|",
        r"\bsenha\b|c[oó]digo (?:de )?(?:verifica[cç][aã]o|seguran[cç]a|acesso)|n[uú]mero do cart[aã]o|cart[aã]o de (?:cr[eé]dito|d[eé]bito)|validade|chave (?:secreta|de api|de recupera[cç][aã]o)|\bcpf\b|",
        r"contrase[nñ]a|\bclave\b|c[oó]digo (?:de )?(?:verificaci[oó]n|seguridad|acceso)|n[uú]mero de (?:la )?tarjeta|tarjeta de (?:cr[eé]dito|d[eé]bito)|caducidad|vencimiento|seguridad social",
    ))
    .expect("pattern")
});
/// Hosts of password vaults on the web.
const VAULTS: &[&str] = &[
    "1password.com", "1password.ca", "1password.eu", "bitwarden.com", "bitwarden.eu", "lastpass.com",
    "dashlane.com", "pass.proton.me", "keepersecurity.com", "keepersecurity.eu", "keepersecurity.ca",
    "keepersecurity.com.au", "nordpass.com", "passwords.google.com", "roboform.com", "vault.zoho.com",
    "vault.zoho.eu", "vault.zoho.in", "vault.zoho.com.au", "vault.zoho.jp", "vault.zoho.com.cn",
    "vault.zohocloud.ca",
];

pub fn secret_field(field: &str) -> bool {
    SECRET_FIELD.is_match(field)
}

pub fn is_mercury(app: &AppIdentity) -> bool {
    app.pid == std::process::id() || app.bundle.eq_ignore_ascii_case(MERCURY)
}

pub fn is_browser(app: &AppIdentity) -> bool {
    app.web || KNOWN_BROWSER.is_match(&app.bundle) || OTHER_BROWSER.is_match(&app.bundle)
}

/// Whether Hover may read a window of this app with this title.
pub fn admit(app: &AppIdentity, title: &str) -> Result<()> {
    ensure!(!is_mercury(app), PRIVATE);
    ensure!(!app.bundle.is_empty(), UNKNOWN);
    ensure!(!TERMINAL_BUNDLE.is_match(&app.bundle), TERMINAL);
    let window = WindowInfo { pid: app.pid, app: app.app.clone(), title: title.into(), ..Default::default() };
    ensure!(
        !PRIVATE_BUNDLE.is_match(&app.bundle)
            && !PRIVATE_NAME.is_match(app.app.trim())
            && !guard::vault_window(&window)
            && !guard::browser_private_window(&window),
        PRIVATE
    );
    ensure!(!(app.bundle.eq_ignore_ascii_case(SETTINGS) && PASSWORD_PANE.is_match(title)), PRIVATE);
    if is_browser(app) {
        ensure!(
            KNOWN_BROWSER.is_match(&app.bundle),
            "Hover does not know this browser well enough to tell a private window, so it does not read it."
        );
        let language = app.language.get(..2).unwrap_or_default().to_ascii_lowercase();
        ensure!(
            ["en", "fr", "pt", "es"].contains(&language.as_str()),
            "Hover can tell a private window only in English, French, Portuguese and Spanish, so it does not read this browser."
        );
        ensure!(!PRIVATE_TITLE.is_match(title), PRIVATE);
    }
    // Mercury's own page open in a browser holds the approval buttons.
    if is_browser(app) || reflexdesk::navigation::is_browser(&app.app) {
        ensure!(!title.to_lowercase().contains("mercury"), PRIVATE);
    }
    Ok(())
}

/// Whether a page in a browser may be read, by its address.
pub fn admit_page(address: &str) -> Result<()> {
    let page = url::Url::parse(address).ok();
    ensure!(page.is_some(), "Hover cannot tell which page this is, so nothing was read.");
    let page = page.expect("checked");
    let host = page.host_str().unwrap_or_default().trim_end_matches('.').to_ascii_lowercase();
    let vault = VAULTS.iter().any(|v| host == *v || host.strip_suffix(v).is_some_and(|sub| sub.ends_with('.')))
        || (host.ends_with("icloud.com") && ["/passwords", "/keychain"].iter().any(|p| page.path().starts_with(p)))
        // A browser's own password pages.
        || (!matches!(page.scheme(), "http" | "https")
            && ["password", "logins"].iter().any(|word| address.to_ascii_lowercase().contains(word)));
    ensure!(!vault, PRIVATE);
    Ok(())
}

/// Apps Hover does not start, whatever was approved.
pub fn may_open(app: &str) -> Result<()> {
    let name = app.trim().trim_end_matches(".app");
    ensure!(!TERMINAL_NAME.is_match(name), TERMINAL);
    ensure!(!PRIVATE_NAME.is_match(name), "Hover does not open password managers.");
    Ok(())
}
