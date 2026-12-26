// Which of a file's tracks play, and what they're called.
use super::{
    demux::{AudioCodec, Kind, Track},
    sound::SoundDecoder,
};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Chosen {
    pub audio: Option<usize>,
    pub text: Option<usize>,
    // The file has sound, but only in this codec, which nothing here plays.
    pub unheard: Option<String>,
}

// The file's own defaults, as far as they can be played.
pub fn choose(tracks: &[Track]) -> Chosen {
    let of = |wanted: fn(&Kind) -> bool| {
        tracks
            .iter()
            .enumerate()
            .filter(move |(_, track)| wanted(&track.kind))
            .collect::<Vec<_>>()
    };
    let sounds = of(|kind| matches!(kind, Kind::Audio(_)));
    let default = sounds
        .iter()
        .find(|(_, track)| track.default)
        .or(sounds.first());
    // A stand-in for a default that can't be played is best in the same language.
    let stand_in = sounds
        .iter()
        .filter(|(_, track)| plays(track))
        .min_by_key(|(_, track)| {
            default.is_some_and(|(_, default)| default.language != track.language)
        });
    let audio = default
        .filter(|(_, track)| plays(track))
        .or(stand_in)
        .map(|(i, _)| *i);
    let unheard = match (&audio, default.map(|(_, track)| &track.kind)) {
        (None, Some(Kind::Audio(sound))) => match &sound.codec {
            AudioCodec::Other(name) => Some(name.clone()),
            _ => Some("damaged".into()),
        },
        _ => None,
    };
    let texts = of(|kind| matches!(kind, Kind::Text { .. }));
    let text = texts
        .iter()
        .find(|(_, track)| track.default)
        .or(texts.iter().find(|(_, track)| track.forced))
        .map(|(i, _)| *i);
    Chosen {
        audio,
        text,
        unheard,
    }
}

pub fn plays(track: &Track) -> bool {
    matches!(&track.kind, Kind::Audio(sound) if SoundDecoder::new(sound).is_ok())
}

// What a track is listed as: its language and its own name, or its number among its kind.
pub fn label(track: &Track, number: usize) -> String {
    let language = track.language.as_deref().map(language);
    let title = track
        .title
        .as_deref()
        .map(str::trim)
        .filter(|title| !title.is_empty() && !is_handler(title));
    let name = match (language, title) {
        (Some(language), Some(title))
            if title.to_lowercase().contains(&language.to_lowercase()) =>
        {
            title.to_owned()
        }
        (Some(language), Some(title)) => format!("{language}, {title}"),
        (Some(language), None) => language,
        (None, Some(title)) => title.to_owned(),
        (None, None) => format!("Track {number}"),
    };
    if track.forced && !name.to_lowercase().contains("forced") {
        format!("{name} (forced)")
    } else {
        name
    }
}

// The names encoders give every track.
fn is_handler(title: &str) -> bool {
    title.ends_with("Handler") || title.starts_with("Core Media")
}

// ISO 639's two and three letters, and either kind of three where there are two.
fn language(code: &str) -> String {
    let short = code
        .split(['-', '_'])
        .next()
        .unwrap_or(code)
        .to_ascii_lowercase();
    let name = match short.as_str() {
        "en" | "eng" => "English",
        "ja" | "jpn" => "Japanese",
        "es" | "spa" => "Spanish",
        "fr" | "fra" | "fre" => "French",
        "de" | "deu" | "ger" => "German",
        "it" | "ita" => "Italian",
        "pt" | "por" => "Portuguese",
        "ru" | "rus" => "Russian",
        "uk" | "ukr" => "Ukrainian",
        "zh" | "zho" | "chi" => "Chinese",
        "ko" | "kor" => "Korean",
        "ar" | "ara" => "Arabic",
        "hi" | "hin" => "Hindi",
        "ne" | "nep" => "Nepali",
        "bn" | "ben" => "Bengali",
        "ta" | "tam" => "Tamil",
        "te" | "tel" => "Telugu",
        "ur" | "urd" => "Urdu",
        "tr" | "tur" => "Turkish",
        "pl" | "pol" => "Polish",
        "nl" | "nld" | "dut" => "Dutch",
        "sv" | "swe" => "Swedish",
        "no" | "nor" | "nob" => "Norwegian",
        "da" | "dan" => "Danish",
        "fi" | "fin" => "Finnish",
        "cs" | "ces" | "cze" => "Czech",
        "hu" | "hun" => "Hungarian",
        "ro" | "ron" | "rum" => "Romanian",
        "el" | "ell" | "gre" => "Greek",
        "he" | "heb" => "Hebrew",
        "th" | "tha" => "Thai",
        "vi" | "vie" => "Vietnamese",
        "id" | "ind" => "Indonesian",
        "ms" | "msa" | "may" => "Malay",
        "fil" | "tgl" | "tl" => "Filipino",
        _ => return code.to_uppercase(),
    };
    name.into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::playback::demux::{Audio, Pcm, TextCodec};

    fn sound(codec: AudioCodec, default: bool, language: &str) -> Track {
        Track {
            kind: Kind::Audio(Audio {
                codec,
                rate: 48_000,
                channels: 2,
                setup: Vec::new(),
            }),
            default,
            forced: false,
            title: None,
            language: Some(language.into()),
        }
    }

    fn words(default: bool, forced: bool) -> Track {
        Track {
            kind: Kind::Text {
                codec: TextCodec::Srt,
                head: Vec::new(),
            },
            default,
            forced,
            title: None,
            language: None,
        }
    }

    const PLAIN: AudioCodec = AudioCodec::Pcm(Pcm::U8);

    #[test]
    fn the_files_defaults_are_played() {
        let tracks = [
            sound(PLAIN, false, "jpn"),
            sound(PLAIN, true, "eng"),
            words(false, false),
            words(true, false),
        ];
        assert_eq!(
            choose(&tracks),
            Chosen {
                audio: Some(1),
                text: Some(3),
                unheard: None
            }
        );
        assert_eq!(
            choose(&[sound(PLAIN, false, "jpn"), words(false, false)]),
            Chosen {
                audio: Some(0),
                text: None,
                unheard: None
            }
        );
        assert_eq!(
            choose(&[words(false, false), words(false, true)]).text,
            Some(1)
        );
        assert_eq!(choose(&[]), Chosen::default());
    }

    #[test]
    fn a_default_that_cant_be_played_has_a_stand_in() {
        let dts = || AudioCodec::Other("DTS".into());
        let tracks = [
            sound(dts(), true, "eng"),
            sound(PLAIN, false, "jpn"),
            sound(PLAIN, false, "eng"),
        ];
        assert_eq!(choose(&tracks).audio, Some(2));
        assert_eq!(
            choose(&tracks[..1]),
            Chosen {
                audio: None,
                text: None,
                unheard: Some("DTS".into())
            }
        );
    }

    #[test]
    fn tracks_are_named_for_people() {
        let named = |title: Option<&str>, language: Option<&str>| {
            label(
                &Track {
                    title: title.map(Into::into),
                    language: language.map(Into::into),
                    ..words(false, false)
                },
                2,
            )
        };
        assert_eq!(named(None, Some("jpn")), "Japanese");
        assert_eq!(
            named(Some("Commentary"), Some("en-US")),
            "English, Commentary"
        );
        assert_eq!(named(Some("English 5.1"), Some("eng")), "English 5.1");
        assert_eq!(named(Some("SoundHandler"), None), "Track 2");
        assert_eq!(named(None, Some("tlh")), "TLH");
        assert_eq!(label(&words(false, true), 1), "Track 1 (forced)");
    }
}
