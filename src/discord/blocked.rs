// An account Discord won't let anyone use: what its answers say, and the text a refused request carries for it.
use serde_json::Value;

const SCHEDULED_FOR_DELETION: u64 = 20011;
const DISABLED: u64 = 20013;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Blocked {
    Disabled,
    Deletion,
    Suspended,
}

impl Blocked {
    const ALL: [Self; 3] = [Self::Disabled, Self::Deletion, Self::Suspended];

    pub fn of(body: &Value) -> Option<Self> {
        if body["suspended_user_token"].is_string() {
            return Some(Self::Suspended);
        }
        match body["code"].as_u64()? {
            SCHEDULED_FOR_DELETION => Some(Self::Deletion),
            DISABLED => Some(Self::Disabled),
            _ => None,
        }
    }

    pub fn text(self) -> &'static str {
        match self {
            Self::Disabled => "Your Discord account is disabled",
            Self::Deletion => "Your Discord account is scheduled for deletion",
            Self::Suspended => "Your Discord account is suspended",
        }
    }

    pub fn from_text(error: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|b| b.text() == error)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn each_refusal_names_its_state_and_survives_as_text() {
        assert_eq!(Blocked::of(&json!({ "code": 20013, "message": "This user account is disabled" })), Some(Blocked::Disabled));
        assert_eq!(Blocked::of(&json!({ "code": 20011 })), Some(Blocked::Deletion));
        assert_eq!(Blocked::of(&json!({ "code": 0, "suspended_user_token": "t" })), Some(Blocked::Suspended));
        assert_eq!(Blocked::of(&json!({ "code": 0, "message": "401: Unauthorized" })), None);
        for blocked in Blocked::ALL {
            assert_eq!(Blocked::from_text(blocked.text()), Some(blocked));
        }
        assert_eq!(Blocked::from_text("connection reset"), None);
    }
}
