// What is signed in to the account (`GET /auth/sessions`) and which apps it authorised (`GET /oauth2/tokens`).
use super::*;

// One signed-in device. `id_hash` is what Log Out sends back, and what READY's `auth_session_id_hash` names
// for the session Waffle itself is.
#[derive(Clone, Debug, PartialEq)]
pub struct AuthSession {
    pub id_hash: String,
    pub os: Option<String>,
    pub platform: Option<String>,
    pub location: Option<String>,
    pub last_used: Option<chrono::DateTime<chrono::Utc>>,
}

pub fn parse_auth_sessions(body: &Value) -> Vec<AuthSession> {
    let text = |v: &Value| v.as_str().filter(|s| !s.is_empty()).map(str::to_owned);
    body["user_sessions"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|s| {
            let info = &s["client_info"];
            Some(AuthSession {
                id_hash: text(&s["id_hash"])?,
                os: text(&info["os"]),
                platform: text(&info["platform"]),
                location: text(&info["location"]).or_else(|| text(&info["ip"])),
                last_used: s["approx_last_used_time"].as_str().and_then(|t| chrono::DateTime::parse_from_rfc3339(t).ok()).map(|t| t.to_utc()),
            })
        })
        .collect()
}

// An app the account authorised: the token's id is a snowflake, so it also says when.
#[derive(Clone, Debug, PartialEq)]
pub struct AuthorizedApp {
    pub token_id: String,
    pub app_id: String,
    pub name: String,
    pub icon: Option<String>,
    pub description: Option<String>,
    pub terms_url: Option<String>,
    pub privacy_url: Option<String>,
    pub scopes: Vec<String>,
}

impl AuthorizedApp {
    pub fn authorized_at(&self) -> Option<chrono::DateTime<chrono::Utc>> {
        const DISCORD_EPOCH: i64 = 1_420_070_400_000;
        let id: u64 = self.token_id.parse().ok()?;
        chrono::DateTime::from_timestamp_millis((id >> 22) as i64 + DISCORD_EPOCH)
    }
}

pub fn parse_authorized_apps(body: &Value) -> Vec<AuthorizedApp> {
    let text = |v: &Value| v.as_str().filter(|s| !s.is_empty()).map(str::to_owned);
    body.as_array()
        .into_iter()
        .flatten()
        .filter_map(|t| {
            let app = &t["application"];
            Some(AuthorizedApp {
                token_id: text(&t["id"])?,
                app_id: text(&app["id"])?,
                name: text(&app["name"])?,
                icon: text(&app["icon"]),
                description: text(&app["description"]),
                terms_url: text(&app["terms_of_service_url"]),
                privacy_url: text(&app["privacy_policy_url"]),
                scopes: strings(&t["scopes"]),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_sessions_and_falls_back_to_the_ip() {
        let body = json!({ "user_sessions": [
            { "id_hash": "a", "approx_last_used_time": "2026-12-01T10:00:00.123000+00:00", "client_info": { "os": "Windows", "platform": "Discord Client", "location": "Berlin, Germany" } },
            { "id_hash": "b", "client_info": { "os": "", "ip": "1.2.3.4" } },
            { "client_info": {} },
        ] });
        let sessions = parse_auth_sessions(&body);
        assert_eq!(sessions.len(), 2, "a session without a hash can't be logged out, so it isn't listed");
        assert_eq!(sessions[0].location.as_deref(), Some("Berlin, Germany"));
        assert!(sessions[0].last_used.is_some());
        assert_eq!((sessions[1].os.clone(), sessions[1].location.as_deref()), (None, Some("1.2.3.4")));
    }

    #[test]
    fn reads_apps_and_dates_them_from_the_token_id() {
        let body = json!([{ "id": "1305842396315832330", "scopes": ["identify", "guilds"], "application": { "id": "9", "name": "Rhythm", "icon": "abc", "description": "" } }]);
        let apps = parse_authorized_apps(&body);
        assert_eq!((apps[0].name.as_str(), apps[0].scopes.len(), apps[0].description.clone()), ("Rhythm", 2, None));
        // (1305842396315832330 >> 22) + 1420070400000 = 1731407488660
        assert_eq!(apps[0].authorized_at().map(|t| t.timestamp_millis()), Some(1_731_407_488_660));
    }
}
