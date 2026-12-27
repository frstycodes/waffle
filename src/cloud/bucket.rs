//! An S3 bucket: what people paste into its form, and the links it gives.
use serde::{Deserialize, Serialize};

#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct Bucket {
    // Empty for Amazon's own.
    pub endpoint: String,
    pub region: String,
    pub name: String,
    pub access_key: String,
    // Where the bucket's files open for anyone. Without it, links are signed and stop working after a week.
    pub public: Option<String>,
}

impl Bucket {
    /// The bucket as typed in the form, tidied: a missing `https://`, a bucket pasted as part of the address, and the
    /// region many addresses carry. Err says which part is missing.
    pub fn from_typed(endpoint: &str, name: &str, region: &str, access_key: &str, public: &str) -> Result<Self, &'static str> {
        let (mut endpoint, mut name) = (address(endpoint), name.trim().trim_matches('/').to_owned());
        if let Some((scheme, rest)) = endpoint.clone().split_once("://")
            && let Some((host, path)) = rest.split_once('/')
        {
            endpoint = format!("{scheme}://{host}");
            if name.is_empty() {
                name = path.split('/').next().unwrap_or_default().to_owned();
            }
        }
        let region = match region.trim() {
            "" => region_of(&endpoint).unwrap_or_default(),
            typed => typed.to_owned(),
        };
        if name.is_empty() {
            return Err("Fill in the bucket's name.");
        }
        if endpoint.is_empty() && region.is_empty() {
            return Err("Fill in the endpoint, or the region for Amazon S3.");
        }
        if access_key.trim().is_empty() {
            return Err("Fill in the access key ID.");
        }
        Ok(Self { endpoint, region, name, access_key: access_key.trim().to_owned(), public: Some(address(public)).filter(|p| !p.is_empty()) })
    }

    pub fn host(&self) -> &str {
        self.endpoint.split_once("://").map_or("Amazon S3", |(_, host)| host)
    }

    // rclone's name for who runs it, which settles each one's quirks.
    pub(super) fn provider(&self) -> &'static str {
        match self.host() {
            "Amazon S3" => "AWS",
            host if host.ends_with(".amazonaws.com") => "AWS",
            host if host.ends_with(".r2.cloudflarestorage.com") => "Cloudflare",
            _ => "Other",
        }
    }

    pub(super) fn public_link(&self, path: &str) -> Option<String> {
        const KEPT: &percent_encoding::AsciiSet = &percent_encoding::NON_ALPHANUMERIC.remove(b'/').remove(b'-').remove(b'_').remove(b'.').remove(b'~');
        Some(format!("{}/{}", self.public.as_ref()?, percent_encoding::utf8_percent_encode(path, KEPT)))
    }
}

fn address(typed: &str) -> String {
    let typed = typed.trim().trim_end_matches('/');
    match typed.is_empty() || typed.contains("://") {
        true => typed.to_owned(),
        false => format!("https://{typed}"),
    }
}

// `s3.us-west-004.backblazeb2.com`, `nyc3.digitaloceanspaces.com`, `<account>.r2.cloudflarestorage.com`.
fn region_of(endpoint: &str) -> Option<String> {
    let host = endpoint.split_once("://")?.1;
    if host.ends_with(".r2.cloudflarestorage.com") {
        return Some("auto".into());
    }
    if let Some(region) = host.strip_suffix(".digitaloceanspaces.com") {
        return Some(region.to_owned());
    }
    let (region, owner) = host.strip_prefix("s3.")?.split_once('.')?;
    ["backblazeb2.com", "amazonaws.com", "wasabisys.com"].contains(&owner).then(|| region.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bucket_is_read_from_what_people_paste() {
        let r2 = Bucket::from_typed("abc.r2.cloudflarestorage.com/clips/", "", "", " AK ", "files.example.com/").unwrap();
        assert_eq!((r2.endpoint.as_str(), r2.name.as_str(), r2.region.as_str(), r2.access_key.as_str()), ("https://abc.r2.cloudflarestorage.com", "clips", "auto", "AK"));
        assert_eq!((r2.provider(), r2.public.as_deref()), ("Cloudflare", Some("https://files.example.com")));
        let b2 = Bucket::from_typed("https://s3.us-west-004.backblazeb2.com", "b", "", "AK", "").unwrap();
        assert_eq!((b2.region.as_str(), b2.provider(), b2.public), ("us-west-004", "Other", None));
        let aws = Bucket::from_typed("", "b", "eu-north-1", "AK", "").unwrap();
        assert_eq!((aws.endpoint.as_str(), aws.provider()), ("", "AWS"));
        let home = Bucket::from_typed("http://nas.local:9000", "b", "", "AK", "").unwrap();
        assert_eq!((home.endpoint.as_str(), home.region.as_str()), ("http://nas.local:9000", ""));
    }

    #[test]
    fn a_bucket_says_what_is_missing() {
        assert!(Bucket::from_typed("https://a.example", "", "", "AK", "").unwrap_err().contains("bucket"));
        assert!(Bucket::from_typed("", "b", "", "AK", "").unwrap_err().contains("endpoint"));
        assert!(Bucket::from_typed("https://a.example", "b", "", " ", "").unwrap_err().contains("access key"));
    }

    #[test]
    fn a_public_link_escapes_the_name_only() {
        let bucket = Bucket { public: Some("https://f.example".into()), ..Default::default() };
        assert_eq!(bucket.public_link("waffle/ab/my file (1).zip").unwrap(), "https://f.example/waffle/ab/my%20file%20%281%29.zip");
    }
}
