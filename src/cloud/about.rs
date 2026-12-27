//! What a storage says about itself: how much room it has, and whose account it is.
use serde_json::Value;

use super::{
    Linked,
    kept::Space,
    rclone::{self, Failed},
    storage::{REMOTE, Storage},
};
use crate::discord;

impl Storage {
    /// Its room, or None for a bucket and an account without a limit, which don't say.
    pub async fn space(&self) -> Result<Option<Space>, Failed> {
        if matches!(self.linked, Linked::S3(_)) {
            return Ok(None);
        }
        let mut about = self.rclone()?;
        about.args(["about", &format!("{REMOTE}:"), "--json"]);
        Ok(space_of(&rclone::run(about, None).await?))
    }

    /// The email the account goes by. rclone doesn't tell, so the service is asked with the sign-in rclone holds.
    pub async fn who(&self) -> Option<String> {
        let mut dump = self.rclone().ok()?;
        dump.args(["config", "dump"]);
        let remote = serde_json::from_str::<Value>(&rclone::run(dump, None).await.ok()?).ok()?[REMOTE].take();
        let token = serde_json::from_str::<Value>(remote["token"].as_str()?).ok()?["access_token"].as_str()?.to_owned();
        // Not verified: that each service answers this with only the access Waffle asks for. Without an answer the
        // storage goes by its service's name.
        let client = reqwest::Client::new();
        let asked = match self.linked {
            Linked::GoogleDrive { .. } => client.get("https://www.googleapis.com/drive/v3/about?fields=user(emailAddress)").bearer_auth(token),
            Linked::OneDrive { .. } => client.get("https://graph.microsoft.com/v1.0/me/drive?$select=owner").bearer_auth(token),
            Linked::PCloud { .. } => {
                // Accounts live in the US or in Europe, each with its own address.
                let host = remote["hostname"].as_str().filter(|host| !host.is_empty()).unwrap_or("api.pcloud.com");
                client.post(format!("https://{host}/userinfo")).form(&[("access_token", token)])
            }
            Linked::S3(_) => return None,
        };
        let answer = discord::runtime().spawn(async move { asked.send().await?.error_for_status()?.json::<Value>().await }).await;
        email_in(&answer.ok()?.ok()?)
    }

    /// Where to look at Waffle's folder in the browser. A bucket has no such page.
    pub async fn folder(&self) -> Option<String> {
        match self.linked {
            Linked::GoogleDrive { .. } => {
                let mut list = self.rclone().ok()?;
                list.args(["lsjson", &format!("{REMOTE}:"), "--dirs-only"]);
                let id = rclone::run(list, None).await.ok().and_then(|said| folder_id(&said));
                Some(id.map_or_else(|| "https://drive.google.com/drive/my-drive".into(), |id| format!("https://drive.google.com/drive/folders/{id}")))
            }
            Linked::OneDrive { .. } => Some("https://onedrive.live.com/".into()),
            Linked::PCloud { .. } => Some("https://my.pcloud.com/".into()),
            Linked::S3(_) => None,
        }
    }
}

fn space_of(said: &str) -> Option<Space> {
    let about = serde_json::from_str::<Value>(said).ok()?;
    let (total, free, used) = (about["total"].as_u64()?, about["free"].as_u64(), about["used"].as_u64());
    Some(Space { total, free: free.or_else(|| Some(total.saturating_sub(used?)))?.min(total) }).filter(|space| space.total > 0)
}

fn email_in(answer: &Value) -> Option<String> {
    let owner = &answer["owner"]["user"];
    let said = [&answer["user"]["emailAddress"], &answer["email"], &owner["email"], &owner["displayName"]];
    said.into_iter().filter_map(Value::as_str).map(str::trim).find(|name| !name.is_empty()).map(str::to_owned)
}

fn folder_id(said: &str) -> Option<String> {
    let folders = serde_json::from_str::<Vec<Value>>(said).ok()?;
    folders.iter().find(|folder| folder["Name"] == "Waffle")?["ID"].as_str().map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn room_is_read_from_what_each_service_says() {
        assert_eq!(space_of(r#"{"total":100,"used":30,"other":10,"free":60}"#), Some(Space { total: 100, free: 60 }));
        assert_eq!(space_of(r#"{"total":100,"used":30}"#), Some(Space { total: 100, free: 70 }));
        assert_eq!(space_of(r#"{"used":30}"#), None, "an account without a limit");
        assert_eq!(space_of("nonsense"), None);
    }

    #[test]
    fn whose_account_it_is_comes_in_three_shapes() {
        let said = |answer| email_in(&answer);
        assert_eq!(said(json!({"user": {"emailAddress": "a@example.com"}})).as_deref(), Some("a@example.com"));
        assert_eq!(said(json!({"owner": {"user": {"displayName": "Moss", "id": "1"}}})).as_deref(), Some("Moss"));
        assert_eq!(said(json!({"result": 0, "email": "p@example.com"})).as_deref(), Some("p@example.com"));
        assert_eq!(said(json!({"result": 1000, "error": "Log in required."})), None);
    }

    #[test]
    fn waffles_folder_is_found_by_name() {
        assert_eq!(folder_id(r#"[{"Name":"Other","ID":"x"},{"Name":"Waffle","ID":"y"}]"#).as_deref(), Some("y"));
        assert_eq!(folder_id("[]"), None);
    }
}
