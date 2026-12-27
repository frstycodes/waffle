//! A file someone sent through their storage, read back out of the message that carries its link (`share::line`).
use reqwest::Url;

use super::{Provider, storage::shared_page};

/// Where a link's file is, and so how it's fetched.
#[derive(Clone, Debug, PartialEq)]
pub enum Place {
    Google { id: String },
    // The page it's shared by.
    OneDrive { page: String },
    // Links are kept apart in Europe and the US.
    PCloud { code: String, europe: bool },
    // A bucket, or any other address: it answers with the file itself.
    Web { host: String },
}

#[derive(Clone, Debug, PartialEq)]
pub struct SharedFile {
    pub name: String,
    // As the message says it, "3.20 GB".
    pub size: String,
    pub url: String,
    pub until: Option<i64>,
    pub place: Place,
}

impl SharedFile {
    pub fn provider(&self) -> Provider {
        match self.place {
            Place::Google { .. } => Provider::GoogleDrive,
            Place::OneDrive { .. } => Provider::OneDrive,
            Place::PCloud { .. } => Provider::PCloud,
            Place::Web { .. } => Provider::S3,
        }
    }

    /// Where it comes from: the service, or the address when it's nobody known, since anyone can write such a message.
    pub fn from(&self) -> &str {
        match &self.place {
            Place::Web { host } => host,
            _ => self.provider().label(),
        }
    }

    pub fn ended(&self, now: i64) -> bool {
        self.until.is_some_and(|until| until <= now)
    }
}

fn place(url: &str) -> Option<Place> {
    let page = shared_page(url);
    let parsed = Url::parse(page.as_deref().unwrap_or(url)).ok().filter(|url| matches!(url.scheme(), "https" | "http"))?;
    let host = parsed.host_str()?.to_owned();
    let asked = |key: &str| parsed.query_pairs().find(|(k, _)| k == key).map(|(_, value)| value.into_owned()).filter(|value| !value.is_empty());
    let pcloud = |host: &str| host == "pcloud.link" || host.ends_with(".pcloud.link") || host.ends_with(".pcloud.com");
    Some(match host.as_str() {
        "drive.google.com" => Place::Google { id: asked("id")? },
        "1drv.ms" => Place::OneDrive { page: parsed.into() },
        _ if pcloud(&host) && asked("code").is_some() => Place::PCloud { code: asked("code")?, europe: host.starts_with("e.") },
        _ => Place::Web { host },
    })
}

/// Whether an embed only shows the page of a file that has a card.
pub fn is_page(url: &str) -> bool {
    const PAGES: [&str; 6] = ["drive.google.com", "1drv.ms", "onedrive.live.com", "api.onedrive.com", "pcloud.link", "pcloud.com"];
    let host = Url::parse(url).ok().and_then(|url| url.host_str().map(str::to_owned)).unwrap_or_default();
    PAGES.iter().any(|page| host.strip_suffix(page).is_some_and(|rest| rest.is_empty() || rest.ends_with('.')))
}

// "**ep4.mov** (8.60 GB) [Download](https://…) until <t:1798329600:D>", and nothing else on the line.
fn read(line: &str) -> Option<SharedFile> {
    let (name, rest) = line.strip_prefix("**")?.split_once("** (")?;
    let (size, rest) = rest.split_once(") [Download](")?;
    let (url, rest) = rest.split_once(')')?;
    let until = match rest.trim_end() {
        "" => None,
        rest => Some(rest.strip_prefix(" until <t:")?.strip_suffix(":D>")?.parse().ok()?),
    };
    let (number, unit) = size.split_once(' ')?;
    if number.parse::<f64>().is_err() || !matches!(unit, "bytes" | "B" | "KB" | "MB" | "GB" | "TB") || url.contains(char::is_whitespace) {
        return None;
    }
    let mut plain = String::new();
    let mut letters = name.chars();
    while let Some(c) = letters.next() {
        plain.extend(if c == '\\' { letters.next() } else { Some(c) }.filter(|c| *c != '\u{200b}'));
    }
    (!plain.trim().is_empty()).then_some(SharedFile { name: plain, size: size.into(), url: url.into(), until, place: place(url)? })
}

/// The files `content` carries links to, and what else it says.
pub fn split(content: &str) -> (String, Vec<SharedFile>) {
    if !content.contains(") [Download](") {
        return (content.to_owned(), Vec::new());
    }
    let (mut text, mut files, mut code) = (Vec::new(), Vec::<SharedFile>::new(), false);
    for line in content.split('\n') {
        code ^= line.matches("```").count() % 2 == 1;
        match read(line).filter(|_| !code) {
            Some(file) if files.iter().any(|other| other.url == file.url) => {}
            Some(file) => files.push(file),
            None => text.push(line),
        }
    }
    (text.join("\n").trim_end().to_owned(), files)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cloud::{kept::tests::sent, share};

    #[test]
    fn what_waffle_writes_reads_back() {
        let made = |name: &str, url: &str, until| super::super::kept::Sent { name: name.into(), url: url.into(), until, ..sent("1", "p", 3 << 30) };
        let line = share::line(&made("a*b_[c] @me.zip", "https://files.example.com/a(1).zip?X-Amz=1", Some(1_798_329_600)));
        let (text, files) = split(&format!("look at this\n{line}"));
        assert_eq!(text, "look at this");
        let [file] = &files[..] else { panic!("{files:?}") };
        assert_eq!((file.name.as_str(), file.size.as_str(), file.until), ("a*b_[c] @me.zip", "3.00 GB", Some(1_798_329_600)));
        assert_eq!((file.url.as_str(), file.from()), ("https://files.example.com/a%281%29.zip?X-Amz=1", "files.example.com"));
        assert!(file.ended(1_798_329_600) && !file.ended(1_798_329_599));
        assert_eq!(split(&share::line(&made("ep4.mov", "https://drive.google.com/open?id=x1", None))).0, "");
    }

    #[test]
    fn each_service_is_known_by_its_address() {
        let google = |id: &str| Some(Place::Google { id: id.into() });
        assert_eq!(place("https://drive.google.com/open?id=x1"), google("x1"));
        assert_eq!(place("https://e.pcloud.link/publink/show?code=XZ1"), Some(Place::PCloud { code: "XZ1".into(), europe: true }));
        assert_eq!(place("https://u.pcloud.link/publink/show?code=XZ1"), Some(Place::PCloud { code: "XZ1".into(), europe: false }));
        assert_eq!(place("https://1drv.ms/u/c/1/A"), Some(Place::OneDrive { page: "https://1drv.ms/u/c/1/A".into() }));
        assert_eq!(place("https://drive.google.com.evil.example/open?id=x1"), Some(Place::Web { host: "drive.google.com.evil.example".into() }));
        assert_eq!(place("file:///etc/passwd"), None);
        assert!(is_page("https://drive.google.com/file/d/x1/view") && is_page("https://e.pcloud.link/x") && !is_page("https://notpcloud.link/x"));
    }

    #[test]
    fn ordinary_messages_stay_as_they_are() {
        for text in ["**bold** (really) [Download](https://a.example)", "see **a.zip** (3.00 GB) [Download](https://a.example)", "**a.zip** (3.00 GB) [Download](https://a.example) now", "```\n**a.zip** (3.00 GB) [Download](https://a.example)\n```"] {
            assert_eq!(split(text), (text.to_owned(), Vec::new()));
        }
    }
}
