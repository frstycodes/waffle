// A playlist's own cover photo, sent as Spotify's own client sends it: the picked file cut square as a JPEG,
// posted to image-upload for a token, and the token registered on the playlist for the picture its attributes name.
use std::io::Cursor;

use image::{DynamicImage, codecs::jpeg::JpegEncoder, imageops::FilterType};
use librespot_core::Session;
use librespot_protocol::playlist4_external::{RegisterPlaylistImageRequest, RegisterPlaylistImageResponse};
use protobuf::Message as _;

// Spotify draws covers at most this big; anything larger only costs bytes.
const SIDE: u32 = 640;
// Not verified: image-upload's own limit; 256 KB is the Web API's, and covers fit it easily.
const MAX_JPEG: usize = 256 * 1024;
// Pictures past this are refused before they're decoded.
pub const MAX_FILE: u64 = 20 * 1024 * 1024;

// What Save does to the cover.
#[derive(Clone, Debug, PartialEq)]
pub enum Cover {
    Keep,
    // The JPEG, ready to send.
    Set(Vec<u8>),
    Remove,
}

// The picked file as Spotify takes it: centre-cropped square, at most 640px, as good a JPEG as fits.
pub fn jpeg(bytes: &[u8]) -> Result<Vec<u8>, String> {
    let picture = image::load_from_memory(bytes).map_err(|_| "That file isn't a picture Waffle can read.".to_owned())?;
    let square = crop_square(picture).resize_exact(SIDE, SIDE, FilterType::Lanczos3).to_rgb8();
    for quality in [90, 80, 70, 60, 45, 30] {
        let mut out = Cursor::new(Vec::new());
        JpegEncoder::new_with_quality(&mut out, quality).encode_image(&square).map_err(|e| e.to_string())?;
        let encoded = out.into_inner();
        if encoded.len() <= MAX_JPEG {
            return Ok(encoded);
        }
    }
    Err("That picture is too detailed to upload. Try another.".to_owned())
}

fn crop_square(picture: DynamicImage) -> DynamicImage {
    let side = picture.width().min(picture.height());
    picture.crop_imm((picture.width() - side) / 2, (picture.height() - side) / 2, side, side)
}

// The picture a playlist's attributes take, for `jpeg` uploaded.
pub async fn upload(session: &Session, token: &str, uri: &str, jpeg: Vec<u8>) -> Result<Vec<u8>, String> {
    const UPLOAD: &str = "https://image-upload.spotify.com/v4/playlist";
    let sent = reqwest::Client::new().post(UPLOAD).bearer_auth(token).header("content-type", "image/jpeg").body(jpeg).send().await.map_err(|e| format!("POST {UPLOAD}: {e}"))?;
    let status = sent.status();
    let body: serde_json::Value = sent.json().await.map_err(|e| format!("POST {UPLOAD}: {status}: {e}"))?;
    let upload_token = body["uploadToken"].as_str().ok_or_else(|| format!("POST {UPLOAD}: {status}: no uploadToken in {body}"))?;
    let id = uri.trim_start_matches("spotify:playlist:");
    let request = RegisterPlaylistImageRequest { upload_token: Some(upload_token.to_owned()), ..Default::default() };
    let bytes = super::rootlist::post(session, &format!("/playlist/v2/playlist/{id}/register-image"), &request).await?;
    let picture = RegisterPlaylistImageResponse::parse_from_bytes(&bytes).map_err(|e| e.to_string())?.picture.unwrap_or_default();
    match picture.is_empty() {
        true => Err("register-image sent no picture".to_owned()),
        false => Ok(picture),
    }
}

// Where Spotify serves a registered picture: its bytes, in hex, are the image's id.
pub fn url(picture: &[u8]) -> String {
    let id: String = picture.iter().map(|b| format!("{b:02x}")).collect();
    format!("https://i.scdn.co/image/{id}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn any_picture_fits_spotifys_limit_as_a_square() {
        // Noise is the worst case for JPEG: it compresses least.
        let noisy = image::RgbImage::from_fn(1600, 900, |x, y| image::Rgb([(x * 7 + y * 13) as u8, (x * y) as u8, (x ^ y) as u8]));
        let mut png = Cursor::new(Vec::new());
        DynamicImage::ImageRgb8(noisy).write_to(&mut png, image::ImageFormat::Png).unwrap();
        let sent = jpeg(&png.into_inner()).unwrap();
        assert!(sent.len() <= MAX_JPEG);
        let back = image::load_from_memory(&sent).unwrap();
        assert_eq!((back.width(), back.height()), (SIDE, SIDE));
        assert!(jpeg(b"not a picture").is_err());
        assert_eq!(url(&[0xab, 0x67, 0x0f]), "https://i.scdn.co/image/ab670f");
    }
}

#[cfg(test)]
mod live {
    use librespot_protocol::playlist4_external::SelectedListContent;

    use super::super::{create, rootlist, write};
    use super::*;

    // Run by hand: makes a playlist, renames it, gives it a photo, reads it back, then takes it out of your library.
    #[tokio::test]
    #[ignore = "creates and removes a playlist in your own Spotify account"]
    async fn a_playlist_takes_its_new_details_and_photo() {
        let session = super::super::link::bare_session().await.expect("a Spotify session kept by a debug build");
        let uri = create::new_playlist(&session, None, &rootlist::Place::Top).await.expect("a new playlist");
        let red = image::RgbImage::from_pixel(300, 300, image::Rgb([220, 40, 40]));
        let mut png = Cursor::new(Vec::new());
        DynamicImage::ImageRgb8(red).write_to(&mut png, image::ImageFormat::Png).unwrap();
        let token = session.login5().auth_token().await.map(|t| t.access_token);
        let uploaded = match &token {
            Ok(t) => upload(&session, t, &uri, jpeg(&png.into_inner()).unwrap()).await,
            Err(e) => Err(e.to_string()),
        };
        let picture = uploaded.clone().map_or(write::Picture::Keep, write::Picture::Set);
        let edited = write::edit_details(&session, &uri, "Waffle edit test", "From Waffle", picture).await;
        let id = uri.trim_start_matches("spotify:playlist:");
        let bytes = session.spclient().request(&reqwest::Method::GET, &format!("/playlist/v2/playlist/{id}"), None, None).await;
        let back = bytes.ok().and_then(|b| SelectedListContent::parse_from_bytes(&b).ok());
        rootlist::remove(&session, std::slice::from_ref(&uri)).await.expect("the test playlist removed");
        let attributes = back.as_ref().map(|b| b.attributes.clone());
        if let Ok(picture) = &uploaded {
            let served = reqwest::get(url(picture)).await.map(|r| r.status());
            eprintln!("served: {served:?}");
        }
        eprintln!("edited: {edited:?}\nuploaded: {uploaded:?}\nattributes: {attributes:?}");
        edited.expect("details saved");
        uploaded.expect("photo uploaded");
    }
}
