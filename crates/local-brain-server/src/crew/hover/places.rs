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
const SECURITY: &str = "Hover never reads or controls login windows or the security settings of the Mac.";
const UNKNOWN: &str = "Hover cannot tell what this app is, so nothing was read.";
pub const BANKING: &str = "Hover never reads or controls banking, payment or brokerage apps and pages.";

const MERCURY: &str = "dev.rain.mercury";
/// Notes is here because an unlocked locked note looks like any other, so none of them is read.
static PRIVATE_BUNDLE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^com\.apple\.(?:passwords|keychainaccess|notes)$|1password|onepassword|bitwarden|lastpass|dashlane|nordpass|nordsec|enpass|keeper|keepass|strongbox|proton\.?pass|roboform|macpass|authy|authenticator|com\.outercorner\.secrets")
        .expect("pattern")
});
static SHELL_BUNDLE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^com\.apple\.(?:terminal|scripteditor2)$|iterm|^dev\.warp\.|kitty|alacritty|wezterm|ghostty|^co\.zeit\.hyper$|^org\.tabby$|termius|^com\.raphaelamorim\.rio$")
        .expect("pattern")
});
/// Code editors, which have a terminal in them.
static EDITOR_BUNDLE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^com\.microsoft\.vscode|^com\.visualstudio\.code|^com\.todesktop\.230313mzl4w4u92$|^com\.exafunction\.windsurf|^dev\.zed\.|^com\.apple\.dt\.xcode$|^com\.jetbrains\.|^com\.google\.(?:android\.studio|antigravity)|^com\.trae\.|^com\.sublimetext\.|^com\.panic\.nova$|^org\.vim\.macvim$|^org\.gnu\.emacs|^com\.qvacua\.vimr$|^com\.neovide\.")
        .expect("pattern")
});
const SETTINGS: &str = "com.apple.systempreferences";
/// The passwords pane of System Settings, in English, French, Portuguese and Spanish.
static PASSWORD_PANE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^\s*(?:passwords?|mots? de passe|senhas?|palavras?.passe|contrase[nñ]as?)\b").expect("pattern")
});
/// Windows of macOS itself that ask for a password or guard the Mac.
static SECURITY_BUNDLE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^com\.apple\.(?:securityagent|loginwindow|localauthentication\.|coreautha|screensaver)")
        .expect("pattern")
});
/// The panes of System Settings that guard the Mac, in English, French, Portuguese and Spanish.
static SECURITY_PANE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r"(?i)privacy|security|touch ?id|lock screen|login|users (?:&|and) groups|passcode|firewall|filevault|",
        r"confidentialit[eé]|s[eé]curit[eé]|verrouillage|utilisateurs|ouverture de session|",
        r"privacidade|seguran[cç]a|tela de bloqueio|usu[aá]rios|privacidad|seguridad|pantalla bloqueada|usuarios",
    ))
    .expect("pattern")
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
/// Web apps added to the Dock by Safari, or installed from Chrome, Edge, Brave or Chromium. They
/// show web pages under a bundle id of their own.
static WEB_APP: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^(?:com\.apple\.safari\.webapp|(?:com\.google\.chrome|org\.chromium\.chromium|com\.microsoft\.edgemac|com\.brave\.browser)(?:\.(?:beta|dev|canary|nightly))?\.app)\.")
        .expect("pattern")
});
/// Banking, payment, trading and wallet apps. Each word must be a whole part of the bundle id
/// (between dots, hyphens or underscores, a version number aside), so that `itau` is not found in
/// `gitauth`. No list of them is complete.
static BANK_BUNDLE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r"(?i)^com\.(?:chase|metaquotes)\.|^com\.apple\.passbook$|^io\.trezor|ledger\.live|",
        r"(?:^|[.\-_])(?:[a-z0-9]*banking|bank(?:s|app|mobile)?|banque(?:populaire)?|",
        r"banco(?:app|mobile|debogota|deoccidente|falabella|popular)?|",
        r"paypal|venmo|revolut|transferwise|n26|kraken|futu|futunn|coinbase|binance(?:us)?|robinhood|",
        r"wealthsimple|questrade|tradingview|thinkorswim|interactivebrokers|webull|moomoo|exodus|",
        r"quicken|moneymoney|banktivity|bankofamerica|chase|wellsfargo|capitalone|tdbank|royalbank|",
        r"rbcroyalbank|scotiabank|desjardins|tangerine|barclays|lloyds(?:bank)?|natwest(?:group)?|monzo|",
        r"starlingbank|hsbc|santander(?:bank)?|boursorama|boursobank|bnpparibas|societegenerale|",
        r"creditagricole|creditmutuel|itau|bradesco|nubank|bancolombia|davivienda|nequi|vietcombank|",
        r"techcombank|mbbank)\d*(?:$|[.\-_])",
    ))
    .expect("pattern")
});
/// How pages of online banking name themselves.
static BANK_TITLE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r"(?i)\b(?:online|internet|mobile|web|telephone)[ -]?banking\b|\be-?banking\b|\bnet ?banking\b|",
        r"banque (?:en ligne|à distance)|\bacc[eè]sd\b|banco (?:online|en l[ií]nea)|",
        r"banca (?:online|en l[ií]nea|por internet|virtual|m[oó]vil)|sucursal virtual|",
        r"ng[aâ]n h[aà]ng (?:tr[uự]c tuy[eế]n|[đd]i[eệ]n t[uử]|s[oố]\b)",
    ))
    .expect("pattern")
});
/// The same in the host and path of an address, lower case.
static BANK_ADDRESS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r"(?:^|[^a-z])(?:online|internet|mobile|web|net|e|i)[-_.]?banking|(?:^|\.)banking\.|banque[-_]?en[-_]?ligne|",
        r"banca[-_]?(?:online|en[-_]?linea|por[-_]?internet|virtual)|banco[-_]?(?:online|en[-_]?linea)|",
        r"sucursal[-_]?virtual|ngan[-_]?hang[-_]?(?:truc[-_]?tuyen|dien[-_]?tu)",
    ))
    .expect("pattern")
});
/// Sites of banks, payment services and brokers, with their subdomains. No list is complete.
const BANKS: &[&str] = &[
    // Endings only banks can register.
    "bank", "b.br", "bnpparibas", "barclays", "sbi",
    // Payments, transfers, brokers and crypto, worldwide.
    "paypal.com", "venmo.com", "cash.app", "wise.com", "revolut.com", "n26.com", "dashboard.stripe.com",
    "checkout.stripe.com", "connect.stripe.com", "buy.stripe.com", "adyen.com", "payoneer.com", "skrill.com",
    "neteller.com", "westernunion.com", "moneygram.com", "remitly.com", "worldremit.com", "xoom.com",
    "pay.google.com", "payments.google.com", "wallet.google.com", "pay.amazon.com", "payments.amazon.com",
    "card.apple.com", "klarna.com", "affirm.com", "afterpay.com", "alipay.com", "squareup.com",
    "mercadopago.com", "mercadopago.com.br", "mercadopago.com.co", "coinbase.com", "binance.com", "kraken.com",
    "crypto.com", "bitstamp.net", "gemini.com", "interactivebrokers.com", "interactivebrokers.ca", "ibkr.com",
    "etoro.com", "home.saxo", "trading212.com", "degiro.com", "degiro.fr", "degiro.nl", "robinhood.com",
    "webull.com", "moomoo.com", "tastytrade.com",
    // Banks and brokers elsewhere.
    "deutsche-bank.de", "commerzbank.de", "ing.com", "ing.de", "ing.fr", "rabobank.nl", "abnamro.nl", "ubs.com",
    "bbva.com", "bbva.es", "bbva.mx", "caixabank.es", "unicredit.it", "intesasanpaolo.com", "nordea.com",
    "standardchartered.com", "dbs.com", "dbs.com.sg", "ocbc.com", "uob.com.sg", "icicibank.com", "hdfcbank.com",
    "sbi.co.in", "icbc.com.cn", "ccb.com", "boc.cn", "anz.com", "anz.com.au", "commbank.com.au",
    "westpac.com.au", "nab.com.au", "santander.com", "hsbc.com",
    // United States.
    "bankofamerica.com", "chase.com", "wellsfargo.com", "citi.com", "citibank.com", "usbank.com", "pnc.com",
    "truist.com", "capitalone.com", "americanexpress.com", "discover.com", "ally.com", "sofi.com", "chime.com",
    "marcus.com", "navyfederal.org", "usaa.com", "regions.com", "citizensbank.com", "53.com", "key.com",
    "mtb.com", "huntington.com", "synchrony.com", "synchronybank.com", "brex.com", "schwab.com", "fidelity.com",
    "vanguard.com", "etrade.com", "tdameritrade.com", "merrilledge.com", "ml.com", "wealthfront.com",
    "betterment.com", "morganstanley.com", "morganstanleyclientserv.com",
    // Canada.
    "rbc.com", "rbcroyalbank.com", "royalbank.com", "rbcdirectinvesting.com", "td.com", "tdbank.com",
    "tdcanadatrust.com", "scotiabank.com", "scotiaitrade.com", "bmo.com", "bmoharris.com", "bmoinvestorline.com",
    "cibc.com", "nbc.ca", "bnc.ca", "nbdb.ca", "desjardins.com", "disnat.com", "tangerine.ca", "simplii.com",
    "eqbank.ca", "laurentianbank.ca", "banquelaurentienne.ca", "atb.com", "vancity.com", "meridiancu.ca",
    "interac.ca", "wealthsimple.com", "questrade.com", "pcfinancial.ca", "manulifebank.ca", "hsbc.ca",
    "fidelity.ca",
    // United Kingdom.
    "hsbc.co.uk", "barclays.co.uk", "barclays.com", "barclaycard.co.uk", "lloydsbank.com", "lloydsbank.co.uk",
    "halifax.co.uk", "halifax-online.co.uk", "bankofscotland.co.uk", "natwest.com", "rbs.co.uk",
    "santander.co.uk", "nationwide.co.uk", "tsb.co.uk", "monzo.com", "starlingbank.com", "metrobankonline.co.uk",
    "co-operativebank.co.uk", "firstdirect.com", "virginmoney.com", "hl.co.uk", "ajbell.co.uk", "freetrade.io",
    "fidelity.co.uk", "vanguardinvestor.co.uk",
    // France.
    "hellobank.fr", "sg.fr", "societegenerale.fr", "societegenerale.com", "credit-agricole.fr",
    "credit-agricole.com", "creditmutuel.fr", "cic.fr", "banquepopulaire.fr", "caisse-epargne.fr",
    "labanquepostale.fr", "boursorama.com", "boursobank.com", "fortuneo.fr", "lcl.fr", "lcl.com", "hsbc.fr",
    "ccf.fr", "monabanq.com", "bforbank.com", "qonto.com", "lydia-app.com", "sumeria.eu",
    // Brazil.
    "itau.com.br", "bradesco.com.br", "bb.com.br", "caixa.gov.br", "santander.com.br", "nubank.com.br",
    "bancointer.com.br", "inter.co", "c6bank.com.br", "btgpactual.com", "xpi.com.br", "rico.com.vc",
    "clear.com.br", "safra.com.br", "sicoob.com.br", "sicredi.com.br", "banrisul.com.br", "picpay.com",
    "pagseguro.uol.com.br", "pagbank.com.br", "neon.com.br",
    // Vietnam.
    "vietcombank.com.vn", "vietinbank.vn", "bidv.com.vn", "bidv.vn", "agribank.com.vn", "techcombank.com",
    "techcombank.com.vn", "mbbank.com.vn", "acb.com.vn", "vpbank.com.vn", "sacombank.com", "sacombank.com.vn",
    "tpb.vn", "vib.com.vn", "hdbank.com.vn", "shb.com.vn", "ocb.com.vn", "msb.com.vn", "seabank.com.vn",
    "eximbank.com.vn", "momo.vn", "zalopay.vn", "vnpay.vn", "ssi.com.vn", "vndirect.com.vn", "tcbs.com.vn",
    "vps.com.vn",
    // Colombia.
    "bancolombia.com", "grupobancolombia.com", "transaccionesbancolombia.com", "valoresbancolombia.com",
    "bancodebogota.com", "davivienda.com", "bbva.com.co", "bancodeoccidente.com.co", "bancopopular.com.co",
    "avvillas.com.co", "scotiabankcolpatria.com", "colpatria.com", "bancocajasocial.com", "itau.co",
    "nequi.com.co", "daviplata.com", "pse.com.co", "bancoagrario.gov.co", "bancofalabella.com.co",
    "rappipay.co", "lulobank.com", "nu.com.co", "payulatam.com",
];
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
    app.web || [&KNOWN_BROWSER, &WEB_APP, &OTHER_BROWSER].iter().any(|known| known.is_match(&app.bundle))
}

/// Whether the host is one of these sites or lies under one.
fn under(host: &str, sites: &[&str]) -> bool {
    sites.iter().any(|v| host == *v || host.strip_suffix(v).is_some_and(|sub| sub.ends_with('.')))
}

/// Whether Hover may read a window of this app with this title.
pub fn admit(app: &AppIdentity, title: &str) -> Result<()> {
    ensure!(!is_mercury(app), PRIVATE);
    ensure!(!app.bundle.is_empty(), UNKNOWN);
    ensure!(!SHELL_BUNDLE.is_match(&app.bundle) && !EDITOR_BUNDLE.is_match(&app.bundle), TERMINAL);
    let window = WindowInfo { pid: app.pid, app: app.app.clone(), title: title.into(), ..Default::default() };
    ensure!(
        !PRIVATE_BUNDLE.is_match(&app.bundle)
            && !PRIVATE_NAME.is_match(app.app.trim())
            && !guard::vault_window(&window)
            && !guard::browser_private_window(&window),
        PRIVATE
    );
    ensure!(!BANK_BUNDLE.is_match(&app.bundle), BANKING);
    ensure!(!SECURITY_BUNDLE.is_match(&app.bundle), SECURITY);
    let settings = app.bundle.eq_ignore_ascii_case(SETTINGS);
    ensure!(!(settings && PASSWORD_PANE.is_match(title)), PRIVATE);
    ensure!(!(settings && SECURITY_PANE.is_match(title)), SECURITY);
    if is_browser(app) {
        ensure!(
            KNOWN_BROWSER.is_match(&app.bundle) || WEB_APP.is_match(&app.bundle),
            "Hover does not know this browser well enough to tell a private window, so it does not read it."
        );
        let language = app.language.get(..2).unwrap_or_default().to_ascii_lowercase();
        ensure!(
            ["en", "fr", "pt", "es"].contains(&language.as_str()),
            "Hover can tell a private window only in English, French, Portuguese and Spanish, so it does not read this browser."
        );
        ensure!(!PRIVATE_TITLE.is_match(title), PRIVATE);
        ensure!(!BANK_TITLE.is_match(title), BANKING);
    }
    // Mercury's own page open in a browser holds the approval buttons.
    if is_browser(app) || reflexdesk::navigation::is_browser(&app.app) {
        ensure!(!title.to_lowercase().contains("mercury"), PRIVATE);
    }
    Ok(())
}

/// The page an address really shows: `blob:`, `view-source:`, `filesystem:` and Firefox's reader
/// carry the address of the page they belong to. `None` when whose page it is cannot be known.
fn origin(address: &str) -> Option<url::Url> {
    let mut page = url::Url::parse(address).ok()?;
    loop {
        let inner = match page.scheme() {
            "blob" | "view-source" | "filesystem" => page.path().to_string(),
            "about" if page.path() == "reader" => page.query_pairs().find(|(name, _)| name == "url")?.1.into_owned(),
            "about" if matches!(page.path(), "blank" | "srcdoc") => return None,
            // Sites, local files and the browser's own pages. An extension's page has only a number for a
            // name, and password vaults open as one, so it stays unknown.
            "http" | "https" | "file" | "about" | "chrome" | "edge" | "brave" | "favorites" => return Some(page),
            _ => return None,
        };
        // Each step must get shorter, so that this ends.
        if inner.len() >= page.as_str().len() {
            return None;
        }
        page = url::Url::parse(&inner).ok()?;
    }
}

/// Whether a page in a browser may be read, by its address.
pub fn admit_page(address: &str) -> Result<()> {
    let page = origin(address);
    ensure!(page.is_some(), "Hover cannot tell which page this is, so nothing was read.");
    let page = page.expect("checked");
    let host = page.host_str().unwrap_or_default().trim_end_matches('.').to_ascii_lowercase();
    // The query is left out: a search for "online banking" is not a bank.
    let place = format!("{host}{}", page.path().to_ascii_lowercase());
    ensure!(!under(&host, BANKS) && !BANK_ADDRESS.is_match(&place), BANKING);
    let vault = under(&host, VAULTS)
        || (host.ends_with("icloud.com") && ["/passwords", "/keychain"].iter().any(|p| page.path().starts_with(p)))
        // A browser's own password pages.
        || (!matches!(page.scheme(), "http" | "https")
            && ["password", "logins"].iter().any(|word| page.as_str().to_ascii_lowercase().contains(word)));
    ensure!(!vault, PRIVATE);
    Ok(())
}

/// Apps Hover does not start, whatever was approved.
pub fn may_open(app: &str) -> Result<()> {
    let lower = app.trim().to_lowercase();
    // A path would start any program there is, a shell among them.
    ensure!(!lower.contains('/') && !lower.starts_with('.'), "Hover opens apps by their name only.");
    let name = lower.trim_end_matches(".app");
    ensure!(!TERMINAL_NAME.is_match(name), TERMINAL);
    ensure!(!PRIVATE_NAME.is_match(name), "Hover does not open password managers.");
    Ok(())
}

/// The same for the app a name leads to, whatever language that name is in.
pub fn may_open_bundle(bundle: &str) -> Result<()> {
    ensure!(!SHELL_BUNDLE.is_match(bundle), TERMINAL);
    ensure!(!SECURITY_BUNDLE.is_match(bundle), SECURITY);
    ensure!(!PRIVATE_BUNDLE.is_match(bundle) && !bundle.eq_ignore_ascii_case(MERCURY), "Hover does not open password managers.");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(bundle: &str) -> AppIdentity {
        AppIdentity { pid: 1, app: "Sample".into(), bundle: bundle.into(), language: "en".into(), ..Default::default() }
    }

    #[test]
    fn banking_payment_and_brokerage_pages_are_not_read() {
        for address in [
            "https://www.paypal.com/myaccount/summary", "https://wise.com/home", "https://dashboard.stripe.com/payments",
            "https://pay.google.com/gp/w/home", "https://secure.chase.com/web/auth/dashboard",
            "https://www.bankofamerica.com/", "https://client.schwab.com/app", "https://www.interactivebrokers.com/sso",
            "https://mabanque.bnpparibas/fr/connexion", "https://particuliers.sg.fr/", "https://www.credit-agricole.fr/ca-paris/",
            "https://www1.royalbank.com/sgw1/olb", "https://easyweb.td.com/", "https://accesd.mouv.desjardins.com/",
            "https://www.itau.com.br/", "https://meu.bank.b.br/", "https://app.nubank.com.br/",
            "https://vcbdigibank.vietcombank.com.vn/", "https://online.mbbank.com.vn/",
            "https://sucursalpersonas.transaccionesbancolombia.com/", "https://virtual.davivienda.com/",
            "https://www.barclays.co.uk/", "https://online.lloydsbank.co.uk/", "https://app.monzo.com/",
            "https://ebanking.example.ch/", "https://www.example-credit-union.org/online-banking/login",
            "https://banking.example.de/", "https://www.example.bank/accounts",
        ] {
            assert!(admit_page(address).is_err(), "{address}");
        }
        for address in [
            "https://example.com/", "https://docs.stripe.com/api", "https://www.google.com/search?q=online+banking",
            "https://www.rbcx.example/", "https://notchase.com/", "https://en.wikipedia.org/wiki/River_bank",
        ] {
            assert!(admit_page(address).is_ok(), "{address}");
        }
        let safari = AppIdentity { web: true, ..app("com.apple.Safari") };
        for title in [
            "Online Banking - Sign in", "Sign in to Internet Banking", "NetBanking", "Banque en ligne : connexion",
            "AccèsD | Desjardins", "Internet Banking Itaú", "Sucursal Virtual Personas", "Banca en línea",
            "Banco online", "Ngân hàng trực tuyến",
        ] {
            assert!(admit(&safari, title).is_err(), "{title}");
        }
        assert!(admit(&safari, "The history of banks").is_ok());
        for bundle in [
            "com.paypal.PPClient", "com.chase.sig.Chase", "com.metaquotes.MetaTrader5", "com.ledger.live",
            "com.tradingview.tradingviewapp.desktop", "br.com.bradesco.banking", "com.example.bank",
        ] {
            assert!(admit(&app(bundle), "Home").is_err(), "{bundle}");
        }
        for bundle in ["com.apple.TextEdit", "com.axosoft.gitkraken", "com.example.databank"] {
            assert!(admit(&app(bundle), "Home").is_ok(), "{bundle}");
        }
    }

    #[test]
    fn login_windows_and_security_panes_are_not_read() {
        for bundle in ["com.apple.SecurityAgent", "com.apple.loginwindow", "com.apple.LocalAuthentication.UIAgent"] {
            assert!(admit(&app(bundle), "").is_err(), "{bundle}");
        }
        for title in ["Privacy & Security", "Touch ID & Password", "Users & Groups", "Confidentialité et sécurité"] {
            assert!(admit(&app(SETTINGS), title).is_err(), "{title}");
        }
        assert!(admit(&app(SETTINGS), "Appearance").is_ok());
    }

    #[test]
    fn a_wrapped_address_is_judged_by_the_page_inside_it() {
        for address in [
            "blob:https://secure.chase.com/6f1c0d4e-1111-4222-8333-944444444444",
            "view-source:https://www.paypal.com/myaccount",
            "filesystem:https://www.chase.com/temporary/statement.pdf",
            "view-source:blob:https://secure.chase.com/1",
            "about:reader?url=https%3A%2F%2Fsecure.chase.com%2Fweb",
            "blob:https://vault.bitwarden.com/1",
        ] {
            assert!(admit_page(address).is_err(), "{address}");
        }
        // Whose page these are cannot be known.
        for address in [
            "blob:null/6f1c0d4e", "data:text/html,<p>Balance</p>", "about:blank", "about:srcdoc", "javascript:void(0)",
            "view-source:data:text/html,x", "unheard-of:thing",
            "chrome-extension://nngceckbapebfimnlniiiahkandclblb/popup/index.html",
        ] {
            assert!(admit_page(address).is_err(), "{address}");
        }
        for address in [
            "blob:https://example.com/1", "view-source:https://example.com/", "file:///Users/someone/notes.html",
            "chrome://newtab/", "about:preferences",
        ] {
            assert!(admit_page(address).is_ok(), "{address}");
        }
    }

    #[test]
    fn a_bank_is_recognised_by_a_whole_part_of_its_bundle_id() {
        for bundle in [
            "com.example.gitauth", "com.example.onequick", "com.example.revolution", "com.example.futureapp",
            "com.example.bankruptcy", "com.example.bancodedatos", "com.example.tdbanknotes",
        ] {
            assert!(admit(&app(bundle), "Home").is_ok(), "{bundle}");
        }
        for bundle in [
            "br.com.itau", "co.com.nequi.app", "com.revolut.revolut", "cn.futu.Niuniu", "com.example.bankapp",
            "com.example.banco", "com.example.mobilebanking", "com.rbc.RBCRoyalBank", "com.iggsoftware.Banktivity8",
            "com.bankofamerica.BofA", "co.com.bancolombia.app", "com.moneymoney-app.retail", "de.n26.app",
            "vn.com.vietcombank", "com.lloydsbank.business", "fr.banquepopulaire.cyberplus",
        ] {
            assert!(admit(&app(bundle), "Home").is_err(), "{bundle}");
        }
    }

    #[test]
    fn web_apps_are_browsers_and_need_an_address() {
        for bundle in [
            "com.apple.Safari.WebApp.1F2E3D4C-0000-4000-8000-ABCDEF012345",
            "com.google.Chrome.app.fmgjjmmmlfnkbppncabfkddbjimcfncm",
            "com.google.Chrome.canary.app.fmgjjmmmlfnkbppncabfkddbjimcfncm",
            "com.microsoft.edgemac.app.fmgjjmmmlfnkbppncabfkddbjimcfncm",
            "com.brave.Browser.app.fmgjjmmmlfnkbppncabfkddbjimcfncm",
        ] {
            assert!(is_browser(&app(bundle)), "{bundle}");
            assert!(admit(&app(bundle), "Inbox").is_ok(), "{bundle}");
            assert!(admit(&app(bundle), "Mercury").is_err(), "{bundle}");
        }
        assert!(admit_page("").is_err());
    }
}
