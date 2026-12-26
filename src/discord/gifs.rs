use super::*;

// One of the GIF picker's category tiles: Tenor's name for it and a picture to show on the tile.
#[derive(Clone, Debug, PartialEq)]
pub struct GifCategory {
    pub name: String,
    pub preview: String,
}

impl Client {
    /// The categories the GIF picker opens on, with a trending GIF to picture the "Trending GIFs" tile first.
    pub async fn gif_categories(&self) -> Result<Vec<GifCategory>, String> {
        let query = [("locale", "en-US"), ("media_format", "gif")];
        let body = self.run(self.request(crate::discord::Method::GET, "/gifs/trending").query(&query)).await?;
        Ok(parse_gif_categories(&body))
    }

    /// Other searches near `query`, for the end of its results.
    pub async fn gif_suggestions(&self, query: &str) -> Result<Vec<String>, String> {
        let query = [("q", query), ("limit", "5"), ("locale", "en-US")];
        let body = self.run(self.request(crate::discord::Method::GET, "/gifs/suggest").query(&query)).await?;
        Ok(body.as_array().into_iter().flatten().filter_map(|word| word.as_str().map(str::to_owned)).collect())
    }
}

pub(super) fn parse_gif_categories(body: &Value) -> Vec<GifCategory> {
    let trending = body["gifs"].as_array().and_then(|gifs| gifs.first()).and_then(|g| g["gif_src"].as_str().or(g["src"].as_str()));
    let categories = body["categories"].as_array().into_iter().flatten().filter_map(|c| Some(GifCategory { name: c["name"].as_str()?.to_owned(), preview: c["src"].as_str()?.to_owned() }));
    trending.map(|preview| GifCategory { name: TRENDING.to_owned(), preview: preview.to_owned() }).into_iter().chain(categories).collect()
}

/// The name of the first tile, which lists what's trending instead of searching.
pub const TRENDING: &str = "Trending GIFs";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trending_leads_the_categories_pictured_by_its_first_gif() {
        let body = json!({
            "categories": [{ "name": "Agree", "src": "https://t/agree.gif" }, { "name": "Dance", "src": "https://t/dance.gif" }],
            "gifs": [{ "gif_src": "https://t/hot.gif", "src": "https://t/hot.mp4" }, { "src": "https://t/second.mp4" }],
        });
        let names: Vec<_> = parse_gif_categories(&body).into_iter().map(|c| (c.name, c.preview)).collect();
        assert_eq!(names, [(TRENDING.into(), "https://t/hot.gif".into()), ("Agree".into(), "https://t/agree.gif".into()), ("Dance".into(), "https://t/dance.gif".into())]);
        assert!(parse_gif_categories(&json!({})).is_empty(), "nothing to show without either list");
    }
}
