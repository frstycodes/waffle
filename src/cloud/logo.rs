//! Each storage's own mark, in its own colours.
use gpui_kit::{AnyElement, IntoElement, Pixels, Styled, StyledImage, img};

use super::Provider;

/// Bundled like the other brand art; see `icons::Assets`. Google Drive's and OneDrive's are their current marks, from
/// Wikimedia Commons, and pCloud's is from its own site. The bucket is Waffle's own drawing.
pub const LOGOS: [(&str, &[u8]); 4] = [
    ("cloud/googledrive.svg", include_bytes!("../../assets/icons/cloud/googledrive.svg")),
    ("cloud/onedrive.svg", include_bytes!("../../assets/icons/cloud/onedrive.svg")),
    ("cloud/pcloud.svg", include_bytes!("../../assets/icons/cloud/pcloud.svg")),
    ("cloud/s3.svg", include_bytes!("../../assets/icons/cloud/s3.svg")),
];

pub(crate) fn picture(provider: Provider) -> &'static str {
    let file = match provider {
        Provider::GoogleDrive => 0,
        Provider::OneDrive => 1,
        Provider::PCloud => 2,
        Provider::S3 => 3,
    };
    LOGOS[file].0
}

pub(crate) fn logo(provider: Provider, size: Pixels) -> AnyElement {
    img(picture(provider)).flex_none().size(size).object_fit(gpui_kit::ObjectFit::Contain).into_any_element()
}
