//! Telegram's TinyASR: language packs offered beside the Whisper models, and the engine that reads them.
//!
//! TinyASR ships one INT4 pack for each language or group of languages (`*.tzf.gz`), plus two shared files:
//! Silero VAD and `tinylid`, which tells which language is spoken. A pack is listed as its own speech model
//! (`tinyasr-<pack>`), so the existing model list, Download button and download consent apply unchanged.
//! Downloading a pack also fetches the shared files that are not on this computer yet.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use tokio_util::sync::CancellationToken;

use crate::engine::{Engine, Recognizer, Span};
use crate::error::{Error, Result};
use crate::models::{Model, Models, CATALOGUE};

/// The publisher's repository at a fixed revision, so a file cannot change under its checksum.
pub const SOURCE: &str =
    "https://huggingface.co/TelegramMessenger/TinyASR/resolve/0b8ad96c026b90e3d47e20fa2b3d7b0c87a68239/models/";

/// The revision `SOURCE` pins.
pub const REVISION: &str = "0b8ad96c026b90e3d47e20fa2b3d7b0c87a68239";

/// Every TinyASR model id starts with this.
pub const PREFIX: &str = "tinyasr-";

/// Not a model: with no model named and the language `auto`, speech goes to whichever installed pack covers
/// the language tinylid hears, piece by piece, and to Whisper otherwise. It is never listed or downloaded.
pub const ROUTE: &str = "tinyasr-route";

/// Below this probability tinylid's answer counts as unsure, and the piece goes to Whisper when one is installed.
const SURE: f32 = 0.5;

/// The language spoken, across every language tinylid knows, with how sure it is.
fn detect_any(lid: &tinyasr::lid::Model, audio: &[f32]) -> Option<(String, f32)> {
    lid.detect(audio, &[])
}

/// One language pack.
pub struct Pack {
    pub model: Model,
    /// The language codes the pack recognizes, as the pack itself names them.
    pub langs: &'static [&'static str],
}

/// A file every pack needs.
pub struct Shared {
    /// Name on the download server and, without `.gz`, on this computer.
    pub file: &'static str,
    pub bytes: u64,
    pub sha256: &'static str,
}

pub static VAD: Shared = Shared {
    file: "silero_vad.onnx.gz",
    bytes: 1_936_861,
    sha256: "4f4fd094f7d05a852d037c5c190c91fd2c0b87047f4f788da63ad7322e7fbc13",
};

pub static LID: Shared = Shared {
    file: "tinylid.bin.gz",
    bytes: 3_877_996,
    sha256: "40237963d6012b31ac8a62a3efe887f0a1a1a07ed6dd99bf0b3e48b739029876",
};

pub static SHARED: [&Shared; 2] = [&VAD, &LID];

/// The 38 packs published at `REVISION`. `quality` and `speed` are not shown anywhere; they repeat
/// Whisper Small's and Whisper Tiny's so that no ordering built on them puts a pack ahead of Whisper.
pub static PACKS: &[Pack] = &[
    Pack {
        model: Model {
            id: "tinyasr-am",
            name: "TinyASR, Amharic",
            file: "tinyasr/am.tzf.gz",
            bytes: 36730123,
            sha256: "51a75b6df8bdc1b1d220015c5a9849499dfe63b8e1c59b7e9d4fa5777f6bb827",
            english_only: false,
            quality: 3,
            speed: 5,
        },
        langs: &["am"],
    },
    Pack {
        model: Model {
            id: "tinyasr-ar",
            name: "TinyASR, Arabic",
            file: "tinyasr/ar.tzf.gz",
            bytes: 31288180,
            sha256: "ab77dcb6a17fd2b4b0d0ecf1534f6b1147ab28dbabcd6e5a4c4340bdd5eeb4e3",
            english_only: false,
            quality: 3,
            speed: 5,
        },
        langs: &["ar"],
    },
    Pack {
        model: Model {
            id: "tinyasr-be",
            name: "TinyASR, Belarusian",
            file: "tinyasr/be.tzf.gz",
            bytes: 36771925,
            sha256: "550c75a2e67f7d9a8f9a294a30d174ea3d4e6823035ce7905581f034c406f744",
            english_only: false,
            quality: 3,
            speed: 5,
        },
        langs: &["be"],
    },
    Pack {
        model: Model {
            id: "tinyasr-bg-sr-hr-bs-sl-mk",
            name: "TinyASR, Bulgarian, Serbian, Croatian, Bosnian, Slovenian, Macedonian",
            file: "tinyasr/bg-sr-hr-bs-sl-mk.tzf.gz",
            bytes: 36792910,
            sha256: "5a0818f88129b4ca15a6e5684901329a056661d9b8b8025d69ac8bb242d9d189",
            english_only: false,
            quality: 3,
            speed: 5,
        },
        langs: &["bg", "sr", "hr", "bs", "sl", "mk"],
    },
    Pack {
        model: Model {
            id: "tinyasr-bn",
            name: "TinyASR, Bengali",
            file: "tinyasr/bn.tzf.gz",
            bytes: 35834382,
            sha256: "acf676cdf33b97072f83224a5af7af105f1a4d86d7e448b6a4afc5d387cba791",
            english_only: false,
            quality: 3,
            speed: 5,
        },
        langs: &["bn"],
    },
    Pack {
        model: Model {
            id: "tinyasr-el",
            name: "TinyASR, Greek",
            file: "tinyasr/el.tzf.gz",
            bytes: 35845004,
            sha256: "d3f8672c1908d2bcc34c92ee33b32ea89deea0c0e94559b923d5b4a7f3cc2361",
            english_only: false,
            quality: 3,
            speed: 5,
        },
        langs: &["el"],
    },
    Pack {
        model: Model {
            id: "tinyasr-en-es-it-pt",
            name: "TinyASR, English, Spanish, Italian, Portuguese",
            file: "tinyasr/en-es-it-pt.tzf.gz",
            bytes: 32201841,
            sha256: "7f2dcfcf16abd076769291aff538afa48ae08697c1ec69b90c7b9896f28b2e20",
            english_only: false,
            quality: 3,
            speed: 5,
        },
        langs: &["en", "es", "it", "pt"],
    },
    Pack {
        model: Model {
            id: "tinyasr-en-fa",
            name: "TinyASR, English, Persian",
            file: "tinyasr/en-fa.tzf.gz",
            bytes: 30111631,
            sha256: "026ec5da9f9eede7619f2c18e1fe2766a389dd6368f998572d2edc7cb9e36411",
            english_only: false,
            quality: 3,
            speed: 5,
        },
        langs: &["en", "fa"],
    },
    Pack {
        model: Model {
            id: "tinyasr-en-km",
            name: "TinyASR, English, Khmer",
            file: "tinyasr/en-km.tzf.gz",
            bytes: 30127841,
            sha256: "3c967ecf85208ef859f8610084df306b844f01a82f072aeda1413f960774d590",
            english_only: false,
            quality: 3,
            speed: 5,
        },
        langs: &["en", "km"],
    },
    Pack {
        model: Model {
            id: "tinyasr-en-ru-uk",
            name: "TinyASR, English, Russian, Ukrainian",
            file: "tinyasr/en-ru-uk.tzf.gz",
            bytes: 33400935,
            sha256: "5215d4e6c90b9c119f1267862d83833ba5b6ea9c28c5df4ebefe4265e26f2f53",
            english_only: false,
            quality: 3,
            speed: 5,
        },
        langs: &["en", "ru", "uk"],
    },
    Pack {
        model: Model {
            id: "tinyasr-fa",
            name: "TinyASR, Persian",
            file: "tinyasr/fa.tzf.gz",
            bytes: 35815690,
            sha256: "88dce8f9af55e337f325834222808017fe5764a35e5a8ac52375b4779808e71f",
            english_only: false,
            quality: 3,
            speed: 5,
        },
        langs: &["fa"],
    },
    Pack {
        model: Model {
            id: "tinyasr-fr-de",
            name: "TinyASR, French, German",
            file: "tinyasr/fr-de.tzf.gz",
            bytes: 32274593,
            sha256: "bad824503ae2250abab9004e36e863746e540209e01200a2294314e185a6b226",
            english_only: false,
            quality: 3,
            speed: 5,
        },
        langs: &["fr", "de"],
    },
    Pack {
        model: Model {
            id: "tinyasr-gu-bn-pa-si-or-as",
            name: "TinyASR, Gujarati, Bengali, Punjabi, Sinhala, Odia, Assamese",
            file: "tinyasr/gu-bn-pa-si-or-as.tzf.gz",
            bytes: 38290793,
            sha256: "5199fb8981ed019731d7baa1b078043607814b9c10ee76f0ef741a4583d9c83d",
            english_only: false,
            quality: 3,
            speed: 5,
        },
        langs: &["gu", "bn", "pa", "si", "or", "as"],
    },
    Pack {
        model: Model {
            id: "tinyasr-he",
            name: "TinyASR, Hebrew",
            file: "tinyasr/he.tzf.gz",
            bytes: 37799563,
            sha256: "dcda824d137c690816796803af6dfccaab82beb3a1d9387e446803b12aa2d365",
            english_only: false,
            quality: 3,
            speed: 5,
        },
        langs: &["he"],
    },
    Pack {
        model: Model {
            id: "tinyasr-hi-mr-ur",
            name: "TinyASR, Hindi, Marathi, Urdu",
            file: "tinyasr/hi-mr-ur.tzf.gz",
            bytes: 31845582,
            sha256: "e3e961db0dfb0fc7508b70015280a1e7aae97d5a458840ca08b7d475e59a94ed",
            english_only: false,
            quality: 3,
            speed: 5,
        },
        langs: &["hi", "mr", "ur"],
    },
    Pack {
        model: Model {
            id: "tinyasr-hu-fi-et",
            name: "TinyASR, Hungarian, Finnish, Estonian",
            file: "tinyasr/hu-fi-et.tzf.gz",
            bytes: 37774766,
            sha256: "1a9748a89206e1dd0d34111d36e9c26e6ce81118da9258287601adcaaebca353",
            english_only: false,
            quality: 3,
            speed: 5,
        },
        langs: &["hu", "fi", "et"],
    },
    Pack {
        model: Model {
            id: "tinyasr-id-ms",
            name: "TinyASR, Indonesian, Malay",
            file: "tinyasr/id-ms.tzf.gz",
            bytes: 31307736,
            sha256: "5f4dc3a9a59b4ffbac3dfcef3cbd487c1859cb3967f38c1400e7a85230ae7eac",
            english_only: false,
            quality: 3,
            speed: 5,
        },
        langs: &["id", "ms"],
    },
    Pack {
        model: Model {
            id: "tinyasr-ja",
            name: "TinyASR, Japanese",
            file: "tinyasr/ja.tzf.gz",
            bytes: 38764152,
            sha256: "a45ae9ceefd835f445129186d305162ee40a2c7603b2c8bd762e4a51cbb303d7",
            english_only: false,
            quality: 3,
            speed: 5,
        },
        langs: &["ja"],
    },
    Pack {
        model: Model {
            id: "tinyasr-ka-hy",
            name: "TinyASR, Georgian, Armenian",
            file: "tinyasr/ka-hy.tzf.gz",
            bytes: 36813389,
            sha256: "28977ea8f4dae34968e1bc8f717dc8c34773fdbad97e5991c4fa369e22e5d73b",
            english_only: false,
            quality: 3,
            speed: 5,
        },
        langs: &["ka", "hy"],
    },
    Pack {
        model: Model {
            id: "tinyasr-kk-ky",
            name: "TinyASR, Kazakh, Kyrgyz",
            file: "tinyasr/kk-ky.tzf.gz",
            bytes: 37766858,
            sha256: "9af0bc3bb49824d7c5e02a9f81118b19d5d8984af75479a8ab18e8e0ccc7bd12",
            english_only: false,
            quality: 3,
            speed: 5,
        },
        langs: &["kk", "ky"],
    },
    Pack {
        model: Model {
            id: "tinyasr-ko",
            name: "TinyASR, Korean",
            file: "tinyasr/ko.tzf.gz",
            bytes: 37771646,
            sha256: "90628502ceb88b0d06f7d47a0d01f2a2c5be7ff5df940050c8a58837396a24f0",
            english_only: false,
            quality: 3,
            speed: 5,
        },
        langs: &["ko"],
    },
    Pack {
        model: Model {
            id: "tinyasr-ku",
            name: "TinyASR, Kurdish",
            file: "tinyasr/ku.tzf.gz",
            bytes: 36787158,
            sha256: "142e1985f19571e75761fecd7d40d27d67f6c21090e4245cdebbb28205b08ae8",
            english_only: false,
            quality: 3,
            speed: 5,
        },
        langs: &["ku"],
    },
    Pack {
        model: Model {
            id: "tinyasr-lt-lv",
            name: "TinyASR, Lithuanian, Latvian",
            file: "tinyasr/lt-lv.tzf.gz",
            bytes: 36807639,
            sha256: "908d833e27a77289c20ff114b9567e45836d33eb7b79af037df649906b7d6991",
            english_only: false,
            quality: 3,
            speed: 5,
        },
        langs: &["lt", "lv"],
    },
    Pack {
        model: Model {
            id: "tinyasr-mn",
            name: "TinyASR, Mongolian",
            file: "tinyasr/mn.tzf.gz",
            bytes: 36715471,
            sha256: "4ad0c074a4996f2e7de27a96504b5967fb53dc218b1c701c7c7b34d87f50f295",
            english_only: false,
            quality: 3,
            speed: 5,
        },
        langs: &["mn"],
    },
    Pack {
        model: Model {
            id: "tinyasr-my",
            name: "TinyASR, Burmese",
            file: "tinyasr/my.tzf.gz",
            bytes: 35838550,
            sha256: "d0deec7b8c745e5f66424c3b98e745d300b0c5f881372a040216dfcbdffda7ce",
            english_only: false,
            quality: 3,
            speed: 5,
        },
        langs: &["my"],
    },
    Pack {
        model: Model {
            id: "tinyasr-nl-sv-no-da-is-af",
            name: "TinyASR, Dutch, Swedish, Norwegian, Danish, Icelandic, Afrikaans",
            file: "tinyasr/nl-sv-no-da-is-af.tzf.gz",
            bytes: 38278216,
            sha256: "f3953e13b986071c11fc333ae6d9ca973fc0a67e9364fb5203e4ac7082e8d234",
            english_only: false,
            quality: 3,
            speed: 5,
        },
        langs: &["nl", "sv", "no", "da", "is", "af"],
    },
    Pack {
        model: Model {
            id: "tinyasr-pl-cs-sk",
            name: "TinyASR, Polish, Czech, Slovak",
            file: "tinyasr/pl-cs-sk.tzf.gz",
            bytes: 31813763,
            sha256: "66ecf9a7b787e9dc77e8b1eb56357e38f309101ea8c531825b34961f8da891fd",
            english_only: false,
            quality: 3,
            speed: 5,
        },
        langs: &["pl", "cs", "sk"],
    },
    Pack {
        model: Model {
            id: "tinyasr-ro-sq",
            name: "TinyASR, Romanian, Albanian",
            file: "tinyasr/ro-sq.tzf.gz",
            bytes: 36809390,
            sha256: "3ded1e7a2330cf38ebabbf1521d90f91ab6f3c32fbf01be009910fc190546d91",
            english_only: false,
            quality: 3,
            speed: 5,
        },
        langs: &["ro", "sq"],
    },
    Pack {
        model: Model {
            id: "tinyasr-ta-te-kn-ml",
            name: "TinyASR, Tamil, Telugu, Kannada, Malayalam",
            file: "tinyasr/ta-te-kn-ml.tzf.gz",
            bytes: 38749394,
            sha256: "650a602c38c3472f0edc7aed79419fa059dc1b8887dc2e49e2333503add04853",
            english_only: false,
            quality: 3,
            speed: 5,
        },
        langs: &["ta", "te", "kn", "ml"],
    },
    Pack {
        model: Model {
            id: "tinyasr-tg",
            name: "TinyASR, Tajik",
            file: "tinyasr/tg.tzf.gz",
            bytes: 36742394,
            sha256: "362f72d70df36b7c7dfeb78b440165d2c3035468dcb39eed0997aa371ebe2f69",
            english_only: false,
            quality: 3,
            speed: 5,
        },
        langs: &["tg"],
    },
    Pack {
        model: Model {
            id: "tinyasr-th-lo",
            name: "TinyASR, Thai, Lao",
            file: "tinyasr/th-lo.tzf.gz",
            bytes: 36804870,
            sha256: "0293cfe94a3a344c308365e348570427d6436f7bcc737da961d69eedc4c2b7d8",
            english_only: false,
            quality: 3,
            speed: 5,
        },
        langs: &["th", "lo"],
    },
    Pack {
        model: Model {
            id: "tinyasr-tk",
            name: "TinyASR, Turkmen",
            file: "tinyasr/tk.tzf.gz",
            bytes: 36778359,
            sha256: "17c8a03f92f6a80f3d20536fea81b685b8fe801f7b2226c767cf0f27fb27c967",
            english_only: false,
            quality: 3,
            speed: 5,
        },
        langs: &["tk"],
    },
    Pack {
        model: Model {
            id: "tinyasr-tr-az",
            name: "TinyASR, Turkish, Azerbaijani",
            file: "tinyasr/tr-az.tzf.gz",
            bytes: 31313496,
            sha256: "8c24de3262e4615cb0734a32be7ebf9e48eaddf60d9a9bfd4f95d16bb0691a78",
            english_only: false,
            quality: 3,
            speed: 5,
        },
        langs: &["tr", "az"],
    },
    Pack {
        model: Model {
            id: "tinyasr-tt-ba",
            name: "TinyASR, Tatar, Bashkir",
            file: "tinyasr/tt-ba.tzf.gz",
            bytes: 37754681,
            sha256: "3417ec872ce7cd9fff0935534a01d788d05b66d5c3e1b6c84f2b46d020442052",
            english_only: false,
            quality: 3,
            speed: 5,
        },
        langs: &["tt", "ba"],
    },
    Pack {
        model: Model {
            id: "tinyasr-uz",
            name: "TinyASR, Uzbek",
            file: "tinyasr/uz.tzf.gz",
            bytes: 34192838,
            sha256: "28593eb4d94907077162a508c3953913e25ee1ae7e1c49888812e86e4a955546",
            english_only: false,
            quality: 3,
            speed: 5,
        },
        langs: &["uz"],
    },
    Pack {
        model: Model {
            id: "tinyasr-vi",
            name: "TinyASR, Vietnamese",
            file: "tinyasr/vi.tzf.gz",
            bytes: 36794068,
            sha256: "57435cb0ccc03aabd571b15fe550dcb5474f7abc75d4e7f541aaa7d5cf6d25fe",
            english_only: false,
            quality: 3,
            speed: 5,
        },
        langs: &["vi"],
    },
    Pack {
        model: Model {
            id: "tinyasr-yue",
            name: "TinyASR, Cantonese",
            file: "tinyasr/yue.tzf.gz",
            bytes: 39728127,
            sha256: "8e7cce5aed5c546930259bb7f0eb5073b72194c2a403775b5b30e00c32fec29e",
            english_only: false,
            quality: 3,
            speed: 5,
        },
        langs: &["yue"],
    },
    Pack {
        model: Model {
            id: "tinyasr-zh",
            name: "TinyASR, Chinese",
            file: "tinyasr/zh.tzf.gz",
            bytes: 37248428,
            sha256: "533cd1ccf30fc6f4e0308dfa81f80f0323bacc51a927c1850a24e7a8e176bb59",
            english_only: false,
            quality: 3,
            speed: 5,
        },
        langs: &["zh"],
    },
];

pub fn is_pack(id: &str) -> bool {
    id.starts_with(PREFIX)
}

pub fn pack(id: &str) -> Option<&'static Pack> {
    PACKS.iter().find(|p| p.model.id == id)
}

/// Where the shared files are kept, beside the packs.
pub fn folder(models: &Models) -> PathBuf {
    models.dir().join("tinyasr")
}

/// Whether a pack knows a language code such as `fr`. `auto` is always accepted: tinylid picks the language.
pub fn knows(pack: &Pack, language: &str) -> bool {
    language == "auto"
        || pack.langs.iter().any(|code| {
            let code = code.to_ascii_lowercase();
            code == language || code.split('-').next() == Some(language)
        })
}

/// Whether some TinyASR pack knows this language code, such as `ku` or `or`, which Whisper does not list.
pub fn is_language(code: &str) -> bool {
    PACKS.iter().any(|p| p.langs.iter().any(|c| c.to_ascii_lowercase().split('-').next() == Some(code)))
}

/// The language a pack is given for `language`, which is not `auto`. A dialect such as `ku-Sorani` is kept when
/// the pack lists it among `model_langs`; otherwise the pack's own code for the language is used.
fn pack_language(pack: &Pack, language: &str, model_langs: &[&str]) -> Result<String> {
    if let Some(code) = code_for(pack, language) {
        return Ok(code.to_string());
    }
    let base = language.split('-').next().unwrap_or(language);
    model_langs
        .iter()
        .find(|c| knows(pack, base) && c.eq_ignore_ascii_case(language))
        .map(|c| c.to_string())
        .or_else(|| code_for(pack, base).map(str::to_string))
        .ok_or_else(|| wrong_language(pack))
}

/// The language routing gives a pack for the code tinylid detected. A dialect tinylid told apart
/// (ku-Sorani, ku-Kurmanji) is kept, and `open` uses it when the pack lists it.
fn routed_language(pack: &Pack, detected: &str) -> String {
    let full = detected.to_ascii_lowercase();
    let base = full.split('-').next().unwrap_or(&full).to_string();
    if full != base {
        full
    } else {
        code_for(pack, &base).map_or_else(|| base.clone(), str::to_string)
    }
}

/// Picks the pack language code for a requested language.
fn code_for(pack: &Pack, language: &str) -> Option<&'static str> {
    pack.langs
        .iter()
        .copied()
        .find(|code| code.eq_ignore_ascii_case(language))
        .or_else(|| pack.langs.iter().copied().find(|code| code.to_ascii_lowercase().split('-').next() == Some(language)))
}

type Key = (u64, Option<std::time::SystemTime>);

fn stamp(path: &Path) -> Key {
    std::fs::metadata(path).map_or((0, None), |m| (m.len(), m.modified().ok()))
}

/// Reads a downloaded file and checks it against its published size and SHA-256.
fn read_pinned(path: &Path, bytes: u64, sha256: &str) -> Result<Vec<u8>> {
    let data = std::fs::read(path).map_err(|e| Error::io("The TinyASR model could not be read", e))?;
    let sum: String =
        ring::digest::digest(&ring::digest::SHA256, &data).as_ref().iter().map(|b| format!("{b:02x}")).collect();
    if data.len() as u64 != bytes || sum != sha256 {
        return Err(Error::Failed(
            "A TinyASR file does not match its published checksum. Delete it and download it again.".into(),
        ));
    }
    Ok(data)
}

fn unpack(data: &[u8]) -> Result<Vec<u8>> {
    const MOST: u64 = 256 << 20;
    let mut out = vec![];
    flate2::read::GzDecoder::new(data)
        .take(MOST + 1)
        .read_to_end(&mut out)
        .map_err(|_| Error::Failed("The TinyASR model is damaged. Delete it and download it again.".into()))?;
    if out.len() as u64 > MOST {
        return Err(Error::Failed("The TinyASR model is damaged. Delete it and download it again.".into()));
    }
    Ok(out)
}

struct Cached {
    id: &'static str,
    stamps: [Key; 3],
    models: Arc<tinyasr::Models>,
}

/// Recognizes speech with TinyASR packs, and everything else with Whisper.
pub struct Speech {
    models: Arc<Models>,
    whisper: Arc<crate::engine::Whisper>,
    tiny: Mutex<Option<Cached>>,
    /// tinylid with the shared VAD, for routing. Kept apart from the pack cache, which changes with the pack.
    router_lid: Mutex<Option<Arc<tinyasr::lid::Model>>>,
    /// Cancelled by `close`. Listeners stop, and nothing opens afterwards.
    quit: CancellationToken,
    me: std::sync::Weak<Self>,
}

impl Speech {
    pub fn new(models: Arc<Models>) -> Arc<Self> {
        Arc::new_cyclic(|me| Self {
            models: models.clone(),
            whisper: crate::engine::Whisper::new(models),
            tiny: Mutex::default(),
            router_lid: Mutex::default(),
            quit: CancellationToken::new(),
            me: me.clone(),
        })
    }

    fn installed_packs(&self) -> Vec<&'static Pack> {
        PACKS.iter().filter(|p| self.models.path(p.model.id).is_ok()).collect()
    }

    /// The Whisper model the old rules choose, when one is installed. Packs are left out, so an English-only
    /// Whisper model is still the fallback for `auto`, as it was before any pack existed.
    fn whisper_choice(&self, language: &str) -> Option<String> {
        let installed = |english_ok: bool| {
            CATALOGUE
                .iter()
                .find(|m| !is_pack(m.id) && (english_ok || !m.english_only) && self.models.path(m.id).is_ok())
                .map(|m| m.id.to_string())
        };
        let foreign = !matches!(language, "en" | "auto");
        let chosen = if language == "en" { installed(true) } else { installed(false).or_else(|| installed(true)) };
        chosen.filter(|id| !(foreign && self.models.english_only(id)))
    }

    /// A stored routing choice, from a meeting recorded earlier. Without a pack it is the Whisper choice.
    fn route_or_whisper(&self, language: &str) -> Result<String> {
        if self.installed_packs().is_empty() {
            self.models.choose(None, language)
        } else if language == "auto" {
            Ok(ROUTE.into())
        } else {
            self.choose(None, language)
        }
    }

    /// tinylid for routing, loaded once.
    fn router_lid(&self) -> Result<Arc<tinyasr::lid::Model>> {
        let mut slot = self.router_lid.lock().expect("tinylid");
        if let Some(lid) = slot.as_ref() {
            return Ok(lid.clone());
        }
        let dir = folder(&self.models);
        let failed = || Error::Failed("The TinyASR language detection model could not be loaded.".into());
        let vad = unpack(&read_pinned(&dir.join(VAD.file), VAD.bytes, VAD.sha256)?)?;
        let packed = read_pinned(&dir.join(LID.file), LID.bytes, LID.sha256)?;
        let mut lid = tinyasr::lid::Model::from_bytes(&unpack(&packed)?).map_err(|_| failed())?;
        lid.set_vad(&vad).map_err(|_| failed())?;
        let lid = Arc::new(lid);
        *slot = Some(lid.clone());
        Ok(lid)
    }

    fn load(&self, pack: &'static Pack) -> Result<Arc<tinyasr::Models>> {
        let path = self.models.path(pack.model.id)?;
        let dir = folder(&self.models);
        let (vad_path, lid_path) = (dir.join(VAD.file), dir.join(LID.file));
        let stamps = [stamp(&path), stamp(&vad_path), stamp(&lid_path)];
        let mut tiny = self.tiny.lock().expect("tinyasr");
        if let Some(cached) = tiny.as_ref()
            && cached.id == pack.model.id
            && cached.stamps == stamps
        {
            return Ok(cached.models.clone());
        }
        *tiny = None;
        let asr = unpack(&read_pinned(&path, pack.model.bytes, pack.model.sha256)?)?;
        let vad = unpack(&read_pinned(&vad_path, VAD.bytes, VAD.sha256)?)?;
        let mut models = tinyasr::Models::load(tinyasr::Files { asr: &asr, vad: &vad })
            .map_err(|_| Error::Failed("The TinyASR model could not be loaded. Delete it and download it again.".into()))?;
        let threads = std::thread::available_parallelism().map_or(2, |n| (n.get() / 2).clamp(1, 4));
        models.set_threads(threads);
        let models = Arc::new(models);
        *tiny = Some(Cached { id: pack.model.id, stamps, models: models.clone() });
        Ok(models)
    }

}

fn wrong_language(pack: &Pack) -> Error {
    Error::Conflict(format!("{} does not know this language. Choose another speech model.", pack.model.name))
}

impl Speech {
    fn pick(&self, model: Option<&str>, language: &str) -> Result<String> {
        if let Some(id) = model {
            // An explicitly named model always wins.
            if id == ROUTE {
                return self.route_or_whisper(language);
            }
            let chosen = self.models.choose(Some(id), language)?;
            if let Some(pack) = pack(&chosen)
                && !knows(pack, language)
            {
                return Err(wrong_language(pack));
            }
            return Ok(chosen);
        }
        let installed = self.installed_packs();
        if installed.is_empty() {
            return self.models.choose(None, language);
        }
        if language == "auto" {
            return Ok(ROUTE.into());
        }
        // A pack the person downloaded is preferred, when one of them knows the language.
        if let Some(pack) = installed.iter().find(|p| knows(p, language)) {
            return Ok(pack.model.id.into());
        }
        match self.whisper_choice(language) {
            Some(whisper) => Ok(whisper),
            // No Whisper model: the current choice, which refuses a pack that does not know the language.
            None => {
                let chosen = self.models.choose(None, language)?;
                match pack(&chosen) {
                    Some(pack) if !knows(pack, language) => Err(wrong_language(pack)),
                    _ => Ok(chosen),
                }
            }
        }
    }

}

impl Engine for Speech {
    fn choose(&self, model: Option<&str>, language: &str) -> Result<String> {
        let chosen = self.pick(model, language)?;
        // Whisper cannot read a language only TinyASR knows, such as ku, and would quietly treat it as auto.
        if language != "auto"
            && chosen != ROUTE
            && !is_pack(&chosen)
            && whisper_rs::get_lang_id(language).is_none()
        {
            return Err(Error::Conflict(format!(
                "{} does not know this language. Choose a TinyASR pack that knows it.",
                CATALOGUE.iter().find(|m| m.id == chosen).map_or("Whisper", |m| m.name)
            )));
        }
        Ok(chosen)
    }

    fn english_only(&self, model: &str) -> bool {
        // Routing uses Whisper only when it hears a language no installed pack covers, so it is not English only.
        model != ROUTE && self.models.english_only(model)
    }

    fn open(&self, model: &str, language: &str, stop: CancellationToken) -> Result<Box<dyn Recognizer>> {
        if self.quit.is_cancelled() || stop.is_cancelled() {
            return Err(Error::Cancelled);
        }
        if model == ROUTE {
            let speech = self.me.upgrade().ok_or_else(|| Error::Failed("The speech engine stopped.".into()))?;
            return Ok(Box::new(Router { speech, language: language.into(), expect: String::new(), stop, quit: self.quit.clone(), current: None }));
        }
        let Some(pack) = pack(model) else {
            return self.whisper.open(model, language, stop);
        };
        let models = self.load(pack)?;
        let lang = if language == "auto" { None } else { Some(pack_language(pack, language, &models.langs())?) };
        let lid = if lang.is_none() { Some(self.router_lid()?) } else { None };
        Ok(Box::new(Listener { models, pack, lang, lid, expect: String::new(), stop, quit: self.quit.clone() }))
    }

    fn close(&self) {
        self.quit.cancel();
        *self.tiny.lock().expect("tinyasr") = None;
        *self.router_lid.lock().expect("tinylid") = None;
        self.whisper.close();
    }
}

struct Listener {
    models: Arc<tinyasr::Models>,
    pack: &'static Pack,
    /// The pack's language code, or `None` to let tinylid choose for each piece.
    lang: Option<String>,
    /// Language detection, owned by this listener when it chooses the language itself, so loading another pack
    /// elsewhere, or failing to, cannot take it away.
    lid: Option<Arc<tinyasr::lid::Model>>,
    expect: String,
    stop: CancellationToken,
    quit: CancellationToken,
}

impl Listener {
    fn cancelled(&self) -> bool {
        self.stop.is_cancelled() || self.quit.is_cancelled()
    }
}

impl Recognizer for Listener {
    fn expect(&mut self, words: &str) {
        self.expect = words.replace('\0', " ");
    }

    fn hear(&mut self, audio: &[f32], _draft: bool) -> Result<Vec<Span>> {
        if self.cancelled() {
            return Err(Error::Cancelled);
        }
        let detected;
        let lang = match self.lang.as_deref() {
            Some(lang) => lang,
            None => {
                let lid = self
                    .lid
                    .as_ref()
                    .ok_or_else(|| Error::Failed("The TinyASR language detection model is not loaded.".into()))?;
                match lid.detect(audio, &self.models.langs()) {
                    Some((lang, _)) => {
                        detected = lang;
                        &detected
                    }
                    // No speech, or nothing tinylid knows: the pack's first language.
                    None => self.pack.langs[0],
                }
            }
        };
        let mut transcription = tinyasr::Transcription::new(&self.models, lang, tinyasr::DEFAULT_BEAM)
            .map_err(|e| Error::Failed(format!("The TinyASR model could not read this audio: {e}")))?;
        if !self.expect.trim().is_empty() {
            let phrases: Vec<&str> = self.expect.split([',', '\n']).map(str::trim).filter(|p| !p.is_empty()).collect();
            transcription.set_context_phrases(&phrases, 0.0);
        }
        transcription.push(audio);
        transcription.finish();
        let most = audio.len() as u64 * 1000 / u64::from(crate::audio::RATE);
        let mut spans: Vec<Span> = vec![];
        for piece in transcription.by_ref() {
            if self.cancelled() {
                return Err(Error::Cancelled);
            }
            let mut text = String::new();
            for word in &piece {
                if !text.is_empty() && !word.join {
                    text.push(' ');
                }
                text.push_str(&word.text);
            }
            let text = text.trim().to_string();
            let (Some(first), Some(last)) = (piece.first(), piece.last()) else { continue };
            if text.is_empty() {
                continue;
            }
            let ms = |s: f32| ((s.max(0.0) as f64) * 1000.0).round() as u64;
            let start = ms(first.start).min(most);
            spans.push(Span { start, end: ms(last.end).clamp(start, most), text });
        }
        Ok(spans)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gz(data: &[u8]) -> Vec<u8> {
        use std::io::Write;
        let mut encoder = flate2::write::GzEncoder::new(vec![], flate2::Compression::fast());
        encoder.write_all(data).unwrap();
        encoder.finish().unwrap()
    }

    #[test]
    fn unpacking_stops_at_the_limit_and_refuses_more() {
        assert_eq!(unpack(&gz(b"tinyasr")).unwrap(), b"tinyasr");
        assert!(unpack(b"not gzip").is_err());
        // A small file that expands past the limit is refused, not cut short.
        let bomb = gz(&vec![0; (256 << 20) + 1]);
        assert!(bomb.len() < 2 << 20);
        assert!(unpack(&bomb).is_err());
    }

    #[test]
    fn a_pack_knows_its_languages_and_auto() {
        let french = pack("tinyasr-fr-de").unwrap();
        assert!(knows(french, "fr") && knows(french, "de") && knows(french, "auto"));
        assert!(!knows(french, "en"));
        assert_eq!(code_for(french, "de"), Some("de"));
        assert!(is_pack("tinyasr-am") && !is_pack("tiny"));
    }

    #[test]
    fn the_best_installed_pack_gives_way_to_one_that_knows_the_language() {
        let dir = tempfile::tempdir().unwrap();
        let models = Models::new(dir.path());
        let install = |id: &str| {
            let model = PACKS.iter().find(|p| p.model.id == id).unwrap();
            let path = dir.path().join(model.model.file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::File::create(path).unwrap().set_len(model.model.bytes).unwrap();
            for shared in SHARED {
                std::fs::File::create(dir.path().join("tinyasr").join(shared.file)).unwrap().set_len(shared.bytes).unwrap();
            }
        };
        let speech = Speech::new(models);
        install("tinyasr-am");
        install("tinyasr-fr-de");
        assert_eq!(speech.choose(None, "fr").unwrap(), "tinyasr-fr-de");
        assert_eq!(speech.choose(None, "de").unwrap(), "tinyasr-fr-de");
        assert_eq!(speech.choose(None, "am").unwrap(), "tinyasr-am");
        // Automatic routes each piece to the installed pack that covers the language tinylid hears.
        assert_eq!(speech.choose(None, "auto").unwrap(), ROUTE);
        // A pack the person picked is kept, and refused when it does not know the language.
        assert!(speech.choose(Some("tinyasr-am"), "fr").is_err());
        assert_eq!(speech.choose(Some("tinyasr-fr-de"), "fr").unwrap(), "tinyasr-fr-de");
        assert!(speech.choose(None, "ja").is_err());
    }
}

#[cfg(test)]
mod shutdown_tests {
    use super::*;

    /// Needs the pinned TinyASR files in `MERCURY_TEST_MODELS`, laid out as `tinyasr/<file>`. Ignored unless CI runs it.
    #[test]
    #[ignore = "needs the pinned TinyASR files in MERCURY_TEST_MODELS"]
    fn closing_the_engine_stops_tinyasr_listeners_and_refuses_new_ones() {
        let dir = std::env::var_os("MERCURY_TEST_MODELS")
            .map(std::path::PathBuf::from)
            .expect("MERCURY_TEST_MODELS is not set: point it at a folder with tinyasr/fr-de.tzf.gz");
        let pack = dir.join("tinyasr").join("fr-de.tzf.gz");
        assert!(pack.is_file(), "{} is missing", pack.display());
        let speech = Speech::new(Models::new(&dir));
        let mut listener = speech.open("tinyasr-fr-de", "fr", CancellationToken::new()).unwrap();
        let silence = vec![0.0; 16_000 * 2];
        listener.hear(&silence, false).unwrap();
        speech.close();
        assert!(matches!(listener.hear(&silence, false), Err(Error::Cancelled)));
        assert!(matches!(speech.open("tinyasr-fr-de", "fr", CancellationToken::new()), Err(Error::Cancelled)));
        assert!(matches!(speech.open("tiny", "fr", CancellationToken::new()), Err(Error::Cancelled)));
    }
}

/// Sends each piece of speech to the installed pack that covers the language tinylid hears in it, and to
/// Whisper otherwise. Used when no model is named and the language is `auto`.
struct Router {
    speech: Arc<Speech>,
    language: String,
    expect: String,
    stop: CancellationToken,
    quit: CancellationToken,
    /// The listener in use and the model and language it was opened for. Both exist together or not at all.
    current: Option<Opened>,
}

struct Opened {
    key: (String, String),
    listener: Box<dyn Recognizer>,
}

impl Router {
    fn cancelled(&self) -> bool {
        self.stop.is_cancelled() || self.quit.is_cancelled()
    }

    /// The model and language for this piece.
    fn target(&self, audio: &[f32]) -> Result<(String, String)> {
        let installed = self.speech.installed_packs();
        let whisper = self.speech.whisper_choice(&self.language);
        let fallback = |installed: &[&'static Pack]| -> Result<(String, String)> {
            match &whisper {
                Some(whisper) => Ok((whisper.clone(), self.language.clone())),
                // No Whisper model: the first installed pack, which picks among its own languages.
                None => installed
                    .first()
                    .map(|p| (p.model.id.to_string(), "auto".to_string()))
                    .ok_or_else(|| Error::Conflict("Download a speech model first.".into())),
            }
        };
        if installed.is_empty() {
            return fallback(&installed);
        }
        let heard = match self.speech.router_lid() {
            Ok(lid) => detect_any(&lid, audio),
            // Without language detection, Whisper can still tell the language itself.
            Err(_) if whisper.is_some() => return fallback(&installed),
            Err(error) => return Err(error),
        };
        let Some((code, sure)) = heard else {
            return fallback(&installed);
        };
        if sure < SURE {
            return fallback(&installed);
        }
        let full = code.to_ascii_lowercase();
        let base = full.split('-').next().unwrap_or(&full).to_string();
        match installed.iter().find(|p| knows(p, &base)) {
            Some(pack) => {
                let lang = routed_language(pack, &code);
                Ok((pack.model.id.to_string(), lang))
            }
            None => fallback(&installed),
        }
    }
}

impl Router {
    /// Opens the listener for `key`, giving it the words expected so far.
    fn open(&self, key: &(String, String)) -> Result<Opened> {
        let mut listener = self.speech.open(&key.0, &key.1, self.stop.clone())?;
        if !self.expect.is_empty() {
            listener.expect(&self.expect);
        }
        Ok(Opened { key: key.clone(), listener })
    }

    /// Whether a listener opened for `previous` can write the piece that was routed to `next`.
    fn can_write(&self, previous: &(String, String), next: &(String, String)) -> bool {
        let used = previous.1.to_ascii_lowercase();
        let wanted = next.1.to_ascii_lowercase();
        let base = wanted.split('-').next().unwrap_or(&wanted);
        if let Some(pack) = pack(&previous.0) {
            if wanted == "auto" {
                // Only another pack choosing its language is a comparable fallback.
                return used == "auto" && is_pack(&next.0);
            }
            if used == "auto" {
                return knows(pack, &wanted) || knows(pack, base);
            }
            // A fixed listener keeps its language and dialect.
            return used == wanted;
        }
        self.whisper_can_write(&previous.0, &used, &wanted)
    }

    fn whisper_can_write(&self, model: &str, used: &str, wanted: &str) -> bool {
        if wanted == "auto" {
            return used == "auto";
        }
        let base = wanted.split('-').next().unwrap_or(wanted);
        if self.speech.models.english_only(model) {
            return base == "en";
        }
        (used == "auto" || used == wanted || used == base) && whisper_rs::get_lang_id(base).is_some()
    }

    /// Moves to the listener for `key`. If it cannot be opened, the one in use keeps working when it writes the
    /// same language; otherwise Whisper is tried; otherwise the error is returned. Never leaves the router without
    /// a usable listener unless it returns an error.
    fn switch(&mut self, key: (String, String)) -> Result<()> {
        if self.current.as_ref().is_some_and(|c| c.key == key) {
            return Ok(());
        }
        // Free the previous pack before loading the next, so two packs are never loaded at once.
        let previous = self.current.take();
        match self.open(&key) {
            Ok(opened) => self.current = Some(opened),
            Err(error) => {
                if self.cancelled() {
                    return Err(error);
                }
                if let Some(previous) = previous {
                    // It was freed before the attempt, so open it again.
                    let before = previous.key.clone();
                    drop(previous);
                    if self.can_write(&before, &key)
                        && let Ok(opened) = self.open(&before)
                    {
                        self.current = Some(opened);
                        return Ok(());
                    }
                }
                let whisper = self.speech.whisper_choice(&self.language);
                match whisper {
                    Some(whisper)
                        if whisper != key.0
                            && self.whisper_can_write(&whisper, &self.language.to_ascii_lowercase(), &key.1.to_ascii_lowercase()) => {
                        self.current = Some(self.open(&(whisper, self.language.clone())).map_err(|_| error)?);
                    }
                    _ => return Err(error),
                }
            }
        }
        Ok(())
    }
}

impl Recognizer for Router {
    fn expect(&mut self, words: &str) {
        self.expect = words.into();
        if let Some(current) = self.current.as_mut() {
            current.listener.expect(words);
        }
    }

    fn hear(&mut self, audio: &[f32], draft: bool) -> Result<Vec<Span>> {
        if self.cancelled() {
            return Err(Error::Cancelled);
        }
        let key = self.target(audio)?;
        self.switch(key)?;
        match self.current.as_mut() {
            Some(current) => current.listener.hear(audio, draft),
            None => Err(Error::Failed("The speech model could not be opened.".into())),
        }
    }
}

#[cfg(test)]
mod choice_tests {
    use super::*;

    /// A models folder with the given models "installed" (files of the published size).
    fn with(ids: &[&str]) -> (tempfile::TempDir, Arc<Speech>) {
        let dir = tempfile::tempdir().unwrap();
        for id in ids {
            let model = CATALOGUE_FOR_TESTS.iter().find(|m| m.id == *id).unwrap_or_else(|| panic!("{id}"));
            let path = dir.path().join(model.file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::File::create(path).unwrap().set_len(model.bytes).unwrap();
        }
        if ids.iter().any(|id| is_pack(id)) {
            std::fs::create_dir_all(dir.path().join("tinyasr")).unwrap();
            for shared in SHARED {
                std::fs::File::create(dir.path().join("tinyasr").join(shared.file)).unwrap().set_len(shared.bytes).unwrap();
            }
        }
        let speech = Speech::new(Models::new(dir.path()));
        (dir, speech)
    }

    static CATALOGUE_FOR_TESTS: std::sync::LazyLock<Vec<Model>> = std::sync::LazyLock::new(|| crate::models::CATALOGUE.clone());

    #[test]
    fn with_no_pack_installed_the_choice_is_unchanged() {
        let (_dir, speech) = with(&["tiny"]);
        for language in ["auto", "en", "fr"] {
            assert_eq!(speech.choose(None, language).unwrap(), "tiny", "{language}");
        }
        assert_eq!(speech.choose(Some("tiny"), "fr").unwrap(), "tiny");
    }

    #[test]
    fn a_downloaded_pack_is_preferred_when_no_model_is_named() {
        // As with the bundled Whisper tiny of the release app: Whisper is always installed.
        let (_dir, speech) = with(&["tiny", "tinyasr-fr-de"]);
        assert_eq!(speech.choose(None, "fr").unwrap(), "tinyasr-fr-de");
        assert_eq!(speech.choose(None, "de").unwrap(), "tinyasr-fr-de");
        // English is not in the French pack, so Whisper stays.
        assert_eq!(speech.choose(None, "en").unwrap(), "tiny");
        // Automatic routes piece by piece.
        assert_eq!(speech.choose(None, "auto").unwrap(), ROUTE);
        // An explicit choice wins, Whisper or pack.
        assert_eq!(speech.choose(Some("tiny"), "fr").unwrap(), "tiny");
        assert_eq!(speech.choose(Some("tinyasr-fr-de"), "auto").unwrap(), "tinyasr-fr-de");
        assert!(speech.choose(Some("tinyasr-fr-de"), "en").is_err());
    }

    #[test]
    fn two_packs_each_take_their_own_language() {
        let (_dir, speech) = with(&["tiny", "tinyasr-en-es-it-pt", "tinyasr-fr-de"]);
        assert_eq!(speech.choose(None, "en").unwrap(), "tinyasr-en-es-it-pt");
        assert_eq!(speech.choose(None, "fr").unwrap(), "tinyasr-fr-de");
        assert_eq!(speech.choose(None, "ja").unwrap(), "tiny");
        assert_eq!(speech.choose(None, "auto").unwrap(), ROUTE);
        // A stored routing choice is kept while a pack is installed.
        assert_eq!(speech.choose(Some(ROUTE), "auto").unwrap(), ROUTE);
        assert!(!speech.english_only(ROUTE));
    }

    #[test]
    fn deleting_every_pack_returns_to_whisper() {
        let (dir, speech) = with(&["tiny", "tinyasr-fr-de"]);
        assert_eq!(speech.choose(None, "auto").unwrap(), ROUTE);
        std::fs::remove_file(dir.path().join("tinyasr").join("fr-de.tzf.gz")).unwrap();
        assert_eq!(speech.choose(None, "auto").unwrap(), "tiny");
        assert_eq!(speech.choose(None, "fr").unwrap(), "tiny");
        assert_eq!(speech.choose(Some(ROUTE), "auto").unwrap(), "tiny");
    }
}

#[cfg(test)]
mod fallback_tests {
    use super::*;

    #[test]
    fn an_english_only_whisper_model_stays_the_fallback() {
        let dir = tempfile::tempdir().unwrap();
        for id in ["tiny.en", "tinyasr-fr-de"] {
            let model = CATALOGUE.iter().find(|m| m.id == id).unwrap();
            let path = dir.path().join(model.file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::File::create(path).unwrap().set_len(model.bytes).unwrap();
        }
        for shared in SHARED {
            std::fs::File::create(dir.path().join("tinyasr").join(shared.file)).unwrap().set_len(shared.bytes).unwrap();
        }
        let speech = Speech::new(Models::new(dir.path()));
        assert_eq!(speech.whisper_choice("auto").as_deref(), Some("tiny.en"));
        assert_eq!(speech.whisper_choice("en").as_deref(), Some("tiny.en"));
        assert_eq!(speech.whisper_choice("fr"), None);
        assert_eq!(speech.choose(None, "fr").unwrap(), "tinyasr-fr-de");
        assert_eq!(speech.choose(None, "auto").unwrap(), ROUTE);
    }
}

#[cfg(test)]
mod language_tests {

    #[test]
    fn languages_only_tinyasr_knows_pass_request_validation() {
        for code in ["ku", "or", "yue", "auto", "fr"] {
            assert!(crate::engine::check_language(code).is_ok(), "{code}");
        }
        for code in ["xx", "KU", "klingon", ""] {
            assert!(crate::engine::check_language(code).is_err(), "{code}");
        }
    }
}

#[cfg(test)]
mod whisper_language_tests {
    use super::*;

    fn with(ids: &[&str]) -> (tempfile::TempDir, Arc<Speech>) {
        let dir = tempfile::tempdir().unwrap();
        for id in ids {
            let model = CATALOGUE.iter().find(|m| m.id == *id).unwrap();
            let path = dir.path().join(model.file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::File::create(path).unwrap().set_len(model.bytes).unwrap();
        }
        if ids.iter().any(|id| is_pack(id)) {
            for shared in SHARED {
                std::fs::File::create(dir.path().join("tinyasr").join(shared.file)).unwrap().set_len(shared.bytes).unwrap();
            }
        }
        let speech = Speech::new(Models::new(dir.path()));
        (dir, speech)
    }

    #[test]
    fn whisper_refuses_every_language_only_tinyasr_knows() {
        let mut only_tinyasr = vec![];
        for pack in PACKS {
            for code in pack.langs {
                let code = code.to_ascii_lowercase();
                let base = code.split('-').next().unwrap().to_string();
                assert!(crate::engine::check_language(&base).is_ok(), "{base} is refused before any model is chosen");
                if whisper_rs::get_lang_id(&base).is_none() && !only_tinyasr.contains(&base) {
                    only_tinyasr.push(base);
                }
            }
        }
        // The languages the review named, so the walk cannot pass by finding none.
        for code in ["ku", "or"] {
            assert!(only_tinyasr.iter().any(|c| c == code), "{code} should be TinyASR only: {only_tinyasr:?}");
        }
        eprintln!("languages only TinyASR knows: {only_tinyasr:?}");

        // Whisper named, with the language's own pack installed.
        for code in &only_tinyasr {
            let owner = PACKS.iter().find(|p| knows(p, code)).unwrap();
            let (_dir, speech) = with(&["tiny", owner.model.id]);
            assert!(speech.choose(Some("tiny"), code).is_err(), "tiny named with {code}");
            assert_eq!(speech.choose(Some(owner.model.id), code).unwrap(), owner.model.id, "{code} on its pack");
            assert_eq!(speech.choose(None, code).unwrap(), owner.model.id, "{code} with no model named");
        }
        // Whisper reached by fallback: a pack is installed, but none knows the language.
        for code in &only_tinyasr {
            let (_dir, speech) = with(&["tiny", "tinyasr-fr-de"]);
            if PACKS.iter().any(|p| p.model.id == "tinyasr-fr-de" && knows(p, code)) {
                continue;
            }
            assert!(speech.choose(None, code).is_err(), "fallback to tiny with {code}");
        }
        // No pack installed: Whisper is still refused for these languages.
        for code in &only_tinyasr {
            let (_dir, speech) = with(&["tiny"]);
            assert!(speech.choose(None, code).is_err(), "no pack, {code}");
            assert!(speech.choose(Some("tiny"), code).is_err(), "no pack, tiny named, {code}");
        }
        // Languages Whisper knows are unchanged.
        let (_dir, speech) = with(&["tiny"]);
        for code in ["auto", "en", "fr", "de"] {
            assert_eq!(speech.choose(None, code).unwrap(), "tiny", "{code}");
        }
    }
}

#[cfg(test)]
mod dialect_tests {
    use super::*;

    #[test]
    fn routing_keeps_a_dialect_and_the_pack_is_given_it_when_it_lists_it() {
        let ku = pack("tinyasr-ku").unwrap();
        let listed = ["ku-Kurmanji", "ku-Sorani"];
        assert_eq!(routed_language(ku, "ku-Sorani"), "ku-sorani");
        assert_eq!(routed_language(ku, "ku-Kurmanji"), "ku-kurmanji");
        assert_eq!(routed_language(ku, "ku"), "ku");
        assert_eq!(pack_language(ku, &routed_language(ku, "ku-Sorani"), &listed).unwrap(), "ku-Sorani");
        assert_eq!(pack_language(ku, &routed_language(ku, "ku-Kurmanji"), &listed).unwrap(), "ku-Kurmanji");
        assert_eq!(pack_language(ku, "ku", &listed).unwrap(), "ku");
        // A dialect the pack does not list falls back to the pack's own code.
        assert_eq!(pack_language(ku, "ku-other", &listed).unwrap(), "ku");
        assert!(pack_language(ku, "fr", &listed).is_err());
        let fr = pack("tinyasr-fr-de").unwrap();
        assert_eq!(routed_language(fr, "fr"), "fr");
        assert_eq!(pack_language(fr, "de", &["fr", "de"]).unwrap(), "de");
    }
}

#[cfg(test)]
mod bundled_routing_tests {
    use super::*;

    #[tokio::test]
    async fn carried_whisper_and_downloaded_packs_route_and_delete_together() {
        let home = tempfile::tempdir().unwrap();
        let carried = tempfile::tempdir().unwrap();
        let content = b"carried whisper tiny";
        let sha = ring::digest::digest(&ring::digest::SHA256, content);
        let sha: String = sha.as_ref().iter().map(|b| format!("{b:02x}")).collect();
        let mut tiny = CATALOGUE.iter().find(|m| m.id == "tiny").unwrap().clone();
        tiny.bytes = content.len() as u64;
        tiny.sha256 = sha.leak();
        let pack = pack("tinyasr-fr-de").unwrap();
        let catalogue: &'static [Model] = Vec::leak(vec![tiny.clone(), pack.model.clone()]);
        std::fs::write(carried.path().join(tiny.file), content).unwrap();

        let dir = home.path().join("models");
        let models = Models::from_source(&dir, catalogue, "http://127.0.0.1:9/");
        models.look_for_bundled_in(Some(carried.path().to_path_buf()));
        let speech = Speech::new(models.clone());
        let listed = |id: &str| {
            models
                .list()
                .into_iter()
                .find(|l| l.model.id == id)
                .unwrap()
        };

        // Carried Whisper is offered, but it is not used until the person chooses it.
        assert!(listed("tiny").bundled);
        assert_eq!(listed("tiny").status, crate::models::Status::Available);
        assert!(speech.choose(None, "auto").is_err());
        assert_eq!(speech.whisper_choice("auto"), None);

        models.download("tiny").unwrap();
        assert_eq!(models.path("tiny").unwrap(), carried.path().join(tiny.file));
        assert_eq!(speech.choose(None, "auto").unwrap(), "tiny");

        std::fs::create_dir_all(dir.join("tinyasr")).unwrap();
        std::fs::File::create(dir.join(pack.model.file))
            .unwrap()
            .set_len(pack.model.bytes)
            .unwrap();
        for shared in SHARED {
            std::fs::File::create(dir.join("tinyasr").join(shared.file))
                .unwrap()
                .set_len(shared.bytes)
                .unwrap();
        }
        let pack_listing = listed(pack.model.id);
        assert_eq!(pack_listing.status, crate::models::Status::Installed);
        assert!(!pack_listing.bundled);
        assert!(
            pack_listing.url.ends_with("/fr-de.tzf.gz") && !pack_listing.url.contains("tinyasr/"),
            "{}",
            pack_listing.url
        );

        // The downloaded pack takes its languages, and carried Whisper takes the rest.
        assert_eq!(speech.choose(None, "fr").unwrap(), pack.model.id);
        assert_eq!(speech.choose(None, "de").unwrap(), pack.model.id);
        assert_eq!(speech.choose(None, "ja").unwrap(), "tiny");
        assert_eq!(speech.choose(None, "auto").unwrap(), ROUTE);
        assert_eq!(speech.choose(Some("tiny"), "fr").unwrap(), "tiny");
        let router = Router {
            speech: speech.clone(),
            language: "auto".into(),
            expect: String::new(),
            stop: CancellationToken::new(),
            quit: speech.quit.clone(),
            current: None,
        };
        // No language can be identified here, so the piece falls back to the carried Whisper.
        assert_eq!(
            router.target(&[0.0; 160]).unwrap(),
            ("tiny".to_string(), "auto".to_string())
        );

        // Deleting the pack keeps the carried Whisper; deleting Whisper withdraws consent and keeps its file.
        models.delete(pack.model.id).await.unwrap();
        assert!(models.path(pack.model.id).is_err());
        for shared in SHARED {
            assert!(!dir.join("tinyasr").join(shared.file).exists());
        }
        assert_eq!(speech.choose(None, "fr").unwrap(), "tiny");
        assert_eq!(speech.choose(Some(ROUTE), "auto").unwrap(), "tiny");

        let gone = models.delete("tiny").await.unwrap();
        assert!(gone.bundled);
        assert_eq!(gone.status, crate::models::Status::Available);
        assert!(carried.path().join(tiny.file).is_file());
        assert!(speech.choose(None, "auto").is_err());
    }
}

#[cfg(test)]
mod switch_compatibility_tests {
    use super::*;

    #[test]
    fn a_previous_listener_is_reused_only_for_a_language_it_writes() {
        let dir = tempfile::tempdir().unwrap();
        let speech = Speech::new(Models::new(dir.path()));
        let router = Router {
            quit: speech.quit.clone(),
            speech,
            language: "auto".into(),
            expect: String::new(),
            stop: CancellationToken::new(),
            current: None,
        };
        let k = |m: &str, l: &str| (m.to_string(), l.to_string());
        let fr = k("tinyasr-fr-de", "fr");
        let en = k("tinyasr-en-es-it-pt", "en");
        assert!(!router.can_write(&fr, &en));
        assert!(!router.can_write(&fr, &k("tinyasr-fr-de", "de")));
        assert!(!router.can_write(&fr, &k("tiny", "auto")));
        assert!(router.can_write(&fr, &fr));
        assert!(router.can_write(&k("tinyasr-en-ru-uk", "en"), &en));
        assert!(router.can_write(&k("tinyasr-fr-de", "auto"), &fr));
        assert!(!router.can_write(&k("tinyasr-fr-de", "auto"), &en));
        assert!(!router.can_write(&k("tinyasr-ku", "ku-sorani"), &k("tinyasr-ku", "ku-kurmanji")));
        assert!(router.can_write(&k("tiny.en", "auto"), &en));
        assert!(!router.can_write(&k("tiny.en", "auto"), &fr));
        assert!(router.can_write(&k("tiny", "auto"), &fr));
        assert!(!router.can_write(&k("tiny", "auto"), &k("tinyasr-ku", "ku-sorani")));
    }
}
