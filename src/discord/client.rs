use super::*;

#[derive(Clone)]
pub struct Client {
    pub(super) token: String,
    pub(super) commands: mpsc::UnboundedSender<Value>,
    // The voice engine's view of this gateway: it sends its own ops and sees VOICE_* / STREAM_* dispatches.
    pub voice: crate::voice::GatewayHandle,
    // Read acks waiting on their channel's timer (pacing.rs), newest message per channel.
    pub(super) acks: std::sync::Arc<std::sync::Mutex<HashMap<String, String>>>,
    pub(super) subscriptions: pacing::SharedSubscriptions,
    pub(super) turns: pacing::SendTurns,
}

// The most read states Discord takes in one ack-bulk (docs.discord.food, Bulk Acknowledge).
const ACK_BULK_MAX: usize = 100;

// One runtime for the gateway, REST and QR sign-in; GPUI awaits its results on its own executor.
pub fn runtime() -> &'static Runtime {
    static RUNTIME: OnceLock<Runtime> = OnceLock::new();
    RUNTIME.get_or_init(|| Runtime::new().expect("tokio runtime"))
}

pub fn connect(token: String) -> (Client, mpsc::UnboundedReceiver<Event>) {
    let (commands, command_rx) = mpsc::unbounded();
    let (voice, voice_out) = crate::voice::GatewayHandle::new();
    let subscriptions = pacing::SharedSubscriptions::default();
    let client = Client { token: token.clone(), commands, voice: voice.clone(), acks: Default::default(), subscriptions: subscriptions.clone(), turns: Default::default() };
    let (tx, rx) = mpsc::unbounded();
    runtime().spawn(run_gateway(token, tx, Outbound { commands: command_rx, voice, voice_out, subscriptions }));
    (client, rx)
}

// Ends the sign-in on Discord's side, so its token stops working wherever a copy is left. Runs on its own:
// signing out doesn't wait for it, or fail with it.
pub fn log_out(token: &str) {
    let body = json!({ "provider": null, "token": null, "voip_provider": null, "voip_token": null });
    let request = transport::request(crate::discord::Method::POST, format!("{API}/auth/logout")).header("Authorization", token).header(transport::header::REFERER, "https://discord.com/channels/@me").json(&body);
    runtime().spawn(async move {
        if let Err(error) = send(request).await {
            eprintln!("sign out: Discord kept the session: {error}");
        }
    });
}

// Which stretch of a channel's messages to ask for: the newest, or one beside a message.
#[derive(Clone, Copy)]
pub enum Page<'a> {
    Latest,
    Before(&'a str),
    After(&'a str),
    Around(&'a str),
}

impl Page<'_> {
    pub(super) fn path(self, channel_id: &str) -> String {
        let beside = match self {
            Page::Latest => String::new(),
            Page::Before(id) => format!("&before={id}"),
            Page::After(id) => format!("&after={id}"),
            Page::Around(id) => format!("&around={id}"),
        };
        format!("/channels/{channel_id}/messages?limit=50{beside}")
    }
}

impl Client {
    // Every API request carries the token and the web client's headers (identity.rs).
    fn authorized(&self, req: transport::Request) -> transport::Request {
        req.header("Authorization", &self.token).header(transport::header::REFERER, "https://discord.com/channels/@me")
    }

    pub(super) fn request(&self, method: crate::discord::Method, path: &str) -> transport::Request {
        self.authorized(transport::request(method, format!("{API}{path}")))
    }

    pub(super) async fn run(&self, req: transport::Request) -> Result<Value, String> {
        runtime().spawn(send(req)).await.map_err(|e| e.to_string())?
    }

    /// Sends a raw gateway payload (lazy member list, member requests, voice state updates).
    pub fn gateway(&self, payload: Value) {
        if !unmade::names_unmade(&payload.to_string()) {
            let _ = self.commands.unbounded_send(payload);
        }
    }

    // Discord's REQUEST_CHANNEL_INFO (op 43): voice channel statuses and start times, answered by CHANNEL_INFO.
    pub fn request_channel_info(&self, guild_id: &str) {
        self.gateway(json!({ "op": 43, "d": { "guild_id": guild_id, "fields": ["status", "voice_start_time"] } }));
    }

    // Discord's REQUEST_SOUNDBOARD_SOUNDS (op 31): each server's soundboard, answered by SOUNDBOARD_SOUNDS.
    pub fn request_soundboard_sounds(&self, guild_ids: &[String]) {
        self.gateway(json!({ "op": 31, "d": { "guild_ids": guild_ids } }));
    }

    pub async fn default_soundboard_sounds(&self) -> Result<Vec<SoundboardSound>, String> {
        let body = self.run(self.request(crate::discord::Method::GET, "/soundboard-default-sounds")).await?;
        Ok(body.as_array().into_iter().flatten().filter_map(SoundboardSound::parse).collect())
    }

    // Plays `sound` to everyone in the voice channel. Dropping the future cancels the request, as
    // Discord's client does when you leave the channel before it went out.
    pub async fn send_soundboard_sound(&self, channel_id: &str, sound: &SoundboardSound) -> Result<(), String> {
        let req = self.request(crate::discord::Method::POST, &format!("/channels/{channel_id}/send-soundboard-sound")).json(&soundboard_play_body(sound));
        let mut send = AbortOnDrop(runtime().spawn(send(req)));
        (&mut send.0).await.map_err(|e| e.to_string())?.map(|_| ())
    }

    // The sound file from the CDN: an mp3 or ogg, which its URL doesn't say.
    pub async fn soundboard_file(&self, sound_id: &str) -> Result<bytes::Bytes, String> {
        let get = transport::plain(crate::discord::Method::GET, soundboard_url(sound_id));
        let mut fetch = AbortOnDrop(runtime().spawn(async move {
            let res = get.send().await?.error_for_status()?;
            Ok::<_, transport::Error>(res.bytes().await?)
        }));
        (&mut fetch.0).await.map_err(|e| e.to_string())?.map_err(|e| e.to_string())
    }

    /// Members per role across the server, by role id.
    pub async fn role_member_counts(&self, guild_id: &str) -> Result<HashMap<String, u32>, String> {
        let body = self.run(self.request(crate::discord::Method::GET, &format!("/guilds/{guild_id}/roles/member-counts"))).await?;
        Ok(body.as_object().into_iter().flatten().filter_map(|(role, count)| Some((role.clone(), count.as_u64()? as u32))).collect())
    }

    /// The ids of a role's members, as many as the server sends.
    // Not verified: the cap on how many ids one response carries (the client sets none).
    pub async fn role_member_ids(&self, guild_id: &str, role_id: &str) -> Result<Vec<String>, String> {
        let body = self.run(self.request(crate::discord::Method::GET, &format!("/guilds/{guild_id}/roles/{role_id}/member-ids"))).await?;
        Ok(strings(&body))
    }

    // Discord's REQUEST_FORUM_UNREADS (op 28): unread counts since each ack, answered by FORUM_UNREADS. Callers send at most 180.
    pub fn request_forum_unreads(&self, guild_id: &str, forum_id: &str, threads: &[(String, u64)]) {
        let threads: Vec<Value> = threads.iter().map(|(id, ack)| json!({ "thread_id": id, "ack_message_id": ack.to_string() })).collect();
        self.gateway(json!({ "op": 28, "d": { "guild_id": guild_id, "channel_id": forum_id, "threads": threads } }));
    }

    pub fn request_members(&self, guild_id: &str, user_ids: Vec<String>) {
        self.gateway(json!({ "op": 8, "d": { "guild_id": guild_id, "user_ids": user_ids, "presences": false } }));
    }

    // Members whose username or nickname starts with `query`; they arrive as GUILD_MEMBERS_CHUNK.
    // Not verified: a user account's op 8 is believed to accept `query` and `limit` as a bot's does.
    pub fn search_members(&self, guild_id: &str, query: &str, limit: u32) {
        self.gateway(json!({ "op": 8, "d": { "guild_id": guild_id, "query": query, "limit": limit, "presences": false } }));
    }

    /// Oldest first. `before` pages back through history; `around` loads the window a reply jumps to.
    pub async fn messages(&self, channel_id: &str, page: Page<'_>) -> Result<Vec<Message>, String> {
        let path = page.path(channel_id);
        let body = self.run(self.request(crate::discord::Method::GET, &path)).await?;
        let mut messages: Vec<Message> = body.as_array().into_iter().flatten().filter_map(parse_message).collect();
        messages.reverse();
        Ok(messages)
    }

    /// `ping_author`: whether a reply mentions the person replied to (Discord's "@ ON / OFF").
    pub async fn send_message(&self, channel_id: &str, content: &str, nonce: &str, reply_to: Option<&str>, ping_author: bool, options: SendOptions) -> Result<Message, String> {
        let _turn = self.turns.take(channel_id).await;
        let mut body = message_body(content, nonce, reply_to, ping_author, &[]);
        options.apply(&mut body);
        let req = self.request(crate::discord::Method::POST, &format!("/channels/{channel_id}/messages")).json(&body);
        self.run(req).await.and_then(|v| parse_message(&v).ok_or_else(|| "Unexpected response".into()))
    }

    /// Forwards `original` into `channel_id`: a message that is only a type-1 reference to it. `guild_id` is
    /// the original's server, which history loaded over REST doesn't carry on the message.
    /// `only` narrows it to some of its attachments and embeds (`forward_only`).
    pub async fn forward_message(&self, channel_id: &str, original: &Message, guild_id: Option<&str>, only: Option<&Value>, nonce: &str) -> Result<Message, String> {
        let mut body = forward_body(original, guild_id, nonce);
        if let Some(only) = only {
            body["message_reference"]["forward_only"] = only.clone();
        }
        let req = self.request(crate::discord::Method::POST, &format!("/channels/{channel_id}/messages")).json(&body);
        self.run(req).await.and_then(|v| parse_message(&v).ok_or_else(|| "Unexpected response".into()))
    }

    /// A message that is one sticker, as Discord's picker sends it: no text.
    pub async fn send_sticker(&self, channel_id: &str, sticker_id: &str, nonce: &str, reply_to: Option<&str>, ping_author: bool) -> Result<Message, String> {
        let mut body = message_body("", nonce, reply_to, ping_author, &[]);
        body["sticker_ids"] = json!([sticker_id]);
        let req = self.request(crate::discord::Method::POST, &format!("/channels/{channel_id}/messages")).json(&body);
        self.run(req).await.and_then(|v| parse_message(&v).ok_or_else(|| "Unexpected response".into()))
    }

    /// Discord's "Wave to say hi!": a sticker sent as a reply to a join notice, pinging the joiner.
    pub async fn greet(&self, channel_id: &str, guild_id: &str, message_id: &str, sticker_id: &str) -> Result<Message, String> {
        let body = json!({ "sticker_ids": [sticker_id], "message_reference": { "guild_id": guild_id, "channel_id": channel_id, "message_id": message_id } });
        let req = self.request(crate::discord::Method::POST, &format!("/channels/{channel_id}/greet")).json(&body);
        self.run(req).await.and_then(|v| parse_message(&v).ok_or_else(|| "Unexpected response".into()))
    }

    /// A message that is one poll.
    pub async fn send_poll(&self, channel_id: &str, poll: &PollDraft, nonce: &str) -> Result<Message, String> {
        let mut body = message_body("", nonce, None, false, &[]);
        body["poll"] = poll.body();
        let req = self.request(crate::discord::Method::POST, &format!("/channels/{channel_id}/messages")).json(&body);
        self.run(req).await.and_then(|v| parse_message(&v).ok_or_else(|| "Unexpected response".into()))
    }

    /// The server's index (a DM's comes from the channel) merged with your user-installed apps' index,
    /// as Discord's client merges them. Either alone still lists; both failing is the context's error.
    pub async fn command_index(&self, channel_id: &str, guild_id: Option<&str>) -> Result<crate::app_commands::CommandIndex, String> {
        use crate::app_commands::{CommandIndex, parse_index};
        let path = match guild_id {
            Some(g) => format!("/guilds/{g}/application-command-index"),
            None => format!("/channels/{channel_id}/application-command-index"),
        };
        let context = runtime().spawn(fetch_index(self.request(crate::discord::Method::GET, &path)));
        let user = runtime().spawn(fetch_index(self.request(crate::discord::Method::GET, "/users/@me/application-command-index")));
        let (context, user) = futures::join!(context, user);
        let (context, user) = (context.map_err(|e| e.to_string())?.map(|v| parse_index(&v)), user.map_err(|e| e.to_string())?.map(|v| parse_index(&v)));
        match (context, user) {
            (Ok(context), Ok(user)) => Ok(CommandIndex::merge(context, user)),
            (Ok(only), Err(_)) | (Err(_), Ok(only)) => Ok(only),
            (Err(error), Err(_)) => Err(error),
        }
    }

    /// Answers 204; what happens next arrives as INTERACTION_* dispatches matched by the body's nonce.
    /// No retries: a refusal is the interaction's failure. Component presses and autocomplete give up
    /// after 3 s, as Discord's client does; commands and modal submits wait.
    pub async fn interact(&self, body: Value) -> Result<(), InteractError> {
        let mut req = self.request(crate::discord::Method::POST, "/interactions").json(&body);
        if matches!(body["type"].as_u64(), Some(3 | 4)) {
            req = req.timeout(Duration::from_secs(3));
        }
        runtime().spawn(send_interaction(req)).await.unwrap_or_else(|_| Err(InteractError::default()))
    }

    /// Uploads files for an app command's ATTACHMENT options or a form's file fields the way messages do (Cloud Uploads): a slot
    /// per file, a PUT of each, and the uploaded names to pass to `app_commands::attach_files`.
    pub async fn stage_files(&self, channel_id: &str, files: &[Upload]) -> Result<Vec<crate::app_commands::CommandAttachment>, String> {
        let uploaded = self.put_uploads(channel_id, files).await?;
        Ok(uploaded
            .into_iter()
            .map(|a| crate::app_commands::CommandAttachment { spoiler: a.spoiler || a.filename.starts_with("SPOILER_"), filename: a.filename, uploaded_filename: a.uploaded_filename })
            .collect())
    }

    // A slot per file, an abortable PUT of each, and each file as Create Message names it.
    pub(super) async fn put_uploads(&self, channel_id: &str, files: &[Upload]) -> Result<Vec<SentAttachment>, String> {
        let req = self.request(crate::discord::Method::POST, &format!("/channels/{channel_id}/attachments")).json(&attachments_request(files));
        let slots = self.run(req).await?;
        let slots = parse_upload_slots(&slots, files.len())?;
        for (file, (url, _)) in files.iter().zip(&slots) {
            // Cancel drops this future; the guard stops the PUT with it.
            let mut put = AbortOnDrop(runtime().spawn(put_file(url.clone(), file.path.clone(), file.sent.clone())));
            (&mut put.0).await.map_err(|e| e.to_string())??;
        }
        Ok(files
            .iter()
            .zip(slots)
            .map(|(f, (_, uploaded_filename))| SentAttachment { filename: f.name.clone(), uploaded_filename, description: f.description.clone(), spoiler: f.spoiler })
            .collect())
    }

    /// The FRECENCY_AND_FAVORITES settings proto (type 2) as bytes: `GET /users/@me/settings-proto/2`
    /// answers `{settings: base64}`, as Discord's client reads it (`web#594061`).
    pub async fn frecency_settings(&self) -> Result<Vec<u8>, String> {
        use base64::Engine;
        let body = self.run(self.request(crate::discord::Method::GET, "/users/@me/settings-proto/2")).await?;
        let settings = body["settings"].as_str().ok_or("No settings in the answer")?;
        base64::engine::general_purpose::STANDARD.decode(settings).map_err(|e| e.to_string())
    }

    /// Discord's own packs, for everyone.
    pub async fn sticker_packs(&self) -> Result<Vec<StickerPack>, String> {
        let body = self.run(self.request(crate::discord::Method::GET, "/sticker-packs")).await?;
        Ok(body["sticker_packs"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|p| StickerPack { name: p["name"].as_str().unwrap_or_default().to_owned(), stickers: p["stickers"].as_array().into_iter().flatten().filter_map(Sticker::parse).collect() })
            .filter(|p| !p.stickers.is_empty())
            .collect())
    }

    /// Recent messages that mention you, across servers (the title bar's Inbox).
    /// Recent mentions of you; `everyone` and `roles` include @everyone/@here and role mentions, `guild_id`
    /// keeps one server's.
    pub async fn mentions(&self, everyone: bool, roles: bool, guild_id: Option<&str>, before: Option<&str>) -> Result<Vec<Message>, String> {
        let mut path = format!("/users/@me/mentions?limit=25&roles={roles}&everyone={everyone}");
        if let Some(guild) = guild_id {
            path.push_str(&format!("&guild_id={guild}"));
        }
        if let Some(before) = before {
            path.push_str(&format!("&before={before}"));
        }
        let body = self.run(self.request(crate::discord::Method::GET, &path)).await?;
        Ok(body.as_array().into_iter().flatten().filter_map(parse_message).collect())
    }

    /// One of your settings-proto blobs (base64), by Discord's settings type.
    pub async fn settings_proto(&self, kind: u8) -> Result<String, String> {
        let body = self.run(self.request(crate::discord::Method::GET, &format!("/users/@me/settings-proto/{kind}"))).await?;
        body["settings"].as_str().map(str::to_owned).ok_or_else(|| "Unexpected response".into())
    }

    /// Merges `settings` (base64, only the fields to change) into a settings-proto blob.
    pub async fn patch_settings_proto(&self, kind: u8, settings: String) -> Result<(), String> {
        let req = self.request(crate::discord::Method::PATCH, &format!("/users/@me/settings-proto/{kind}")).json(&serde_json::json!({ "settings": settings }));
        self.run(req).await.map(drop)
    }

    /// Your bookmarked messages, newest first, 25 a page, and where the next page starts when there is one.
    pub async fn saved_messages(&self, before: Option<&str>) -> Result<(Vec<Message>, Option<String>), String> {
        let before = before.map(|b| format!("&before={}", percent_encoding::utf8_percent_encode(b, URI_COMPONENT))).unwrap_or_default();
        let body = self.run(self.request(crate::discord::Method::GET, &format!("/users/@me/saved-messages/bookmarks?limit=25{before}"))).await?;
        Ok(bookmarks(&body))
    }

    /// The ids of the messages you saved, as the client loads them on connect.
    pub async fn saved_message_ids(&self) -> Result<Vec<String>, String> {
        let body = self.run(self.request(crate::discord::Method::GET, "/users/@me/saved-messages?bookmark_ids=true")).await?;
        Ok(bookmark_ids(&body["bookmark_ids"]))
    }

    /// Discord's GIF search; an empty query returns what's trending. Shapes from memory: Not verified.
    pub async fn gifs(&self, query: &str) -> Result<Vec<Gif>, String> {
        let mut url = reqwest::Url::parse(&format!("{API}/gifs/{}", if query.is_empty() { "trending-gifs" } else { "search" })).map_err(|e| e.to_string())?;
        url.query_pairs_mut().append_pair("provider", "tenor").append_pair("locale", "en-US").append_pair("media_format", "gif");
        if !query.is_empty() {
            url.query_pairs_mut().append_pair("q", query);
        }
        let body = self.run(self.authorized(transport::request(crate::discord::Method::GET, url))).await?;
        Ok(body
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|g| {
                Some(Gif {
                    url: g["url"].as_str()?.to_owned(),
                    preview: g["gif_src"].as_str().or(g["src"].as_str())?.to_owned(),
                    width: g["width"].as_f64().unwrap_or(200.) as f32,
                    height: g["height"].as_f64().unwrap_or(150.) as f32,
                })
            })
            .collect())
    }

    /// The member list's Activity feed: everyone this account knows, not one server's; the panel keeps
    /// the entries whose author is in the open server. `refresh_token` is the last answer's and `feature=inbox`
    /// what Discord's own client sends for this feed.
    pub async fn activity_feed(&self, refresh_token: Option<&str>) -> Result<Feed, String> {
        let mut query = vec![("for_game_profile", "false"), ("feature", "inbox")];
        query.extend(refresh_token.map(|t| ("refresh_token", t)));
        let body = self.run(self.request(crate::discord::Method::GET, "/content-inventory/users/@me").query(&query)).await?;
        Ok(parse_activity_feed(&body))
    }

    /// Newest pin first. Discord moved pins to `/messages/pins`, which wraps each as `{ pinned_at, message }`;
    /// the old `/pins` route is deprecated.
    /// One page of 50, older than `before` (a `pinned_at`) when given, and the `before` that fetches the next
    /// page, None on the last.
    pub async fn pins(&self, channel_id: &str, before: Option<&str>) -> Result<(Vec<Message>, Option<String>), String> {
        let mut query = vec![("limit", "50")];
        query.extend(before.map(|b| ("before", b)));
        let body = self.run(self.request(crate::discord::Method::GET, &format!("/channels/{channel_id}/messages/pins")).query(&query)).await?;
        Ok((parse_pins(&body), pins_next_page(&body)))
    }

    pub async fn edit_message(&self, channel_id: &str, id: &str, content: &str) -> Result<(), String> {
        let req = self.request(crate::discord::Method::PATCH, &format!("/channels/{channel_id}/messages/{id}")).json(&json!({ "content": content }));
        self.run(req).await.map(|_| ())
    }

    // `PUT /channels/{id}/voice-status`, 204 on success; "" clears it. Discord's refusal comes back as its message.
    pub async fn set_voice_channel_status(&self, channel_id: &str, status: &str) -> Result<(), String> {
        let req = self.request(crate::discord::Method::PUT, &format!("/channels/{channel_id}/voice-status")).json(&json!({ "status": status }));
        self.run(req).await.map(|_| ())
    }

    pub async fn delete_message(&self, channel_id: &str, id: &str) -> Result<(), String> {
        self.run(self.request(crate::discord::Method::DELETE, &format!("/channels/{channel_id}/messages/{id}"))).await.map(|_| ())
    }

    /// One page of who reacted with `emoji`, in reaction order, starting after the user id `after`.
    pub async fn reactors(&self, channel_id: &str, message_id: &str, emoji: &Emoji, after: Option<&str>, limit: usize) -> Result<Vec<Reactor>, String> {
        let after = after.map(|id| format!("&after={id}")).unwrap_or_default();
        let path = format!("/channels/{channel_id}/messages/{message_id}/reactions/{}?limit={limit}{after}", emoji.path());
        let body = self.run(self.request(crate::discord::Method::GET, &path)).await?;
        let reactor = |v: &Value| Reactor { user: parse_user(v), username: v["username"].as_str().unwrap_or_default().to_owned() };
        Ok(body.as_array().map(|users| users.iter().map(reactor).collect()).unwrap_or_default())
    }

    /// One page of who voted for poll answer `answer_id`, starting after the user id `after`.
    pub async fn poll_voters(&self, channel_id: &str, message_id: &str, answer_id: u32, after: Option<&str>, limit: usize) -> Result<Vec<User>, String> {
        let after = after.map(|id| format!("&after={id}")).unwrap_or_default();
        // type 2 is the reaction type Discord gives votes
        let path = format!("/channels/{channel_id}/polls/{message_id}/answers/{answer_id}?limit={limit}&type=2{after}");
        let body = self.run(self.request(crate::discord::Method::GET, &path)).await?;
        Ok(body["users"].as_array().map(|users| users.iter().map(parse_user).collect()).unwrap_or_default())
    }

    pub async fn typing(&self, channel_id: &str) {
        let _ = self.run(self.request(crate::discord::Method::POST, &format!("/channels/{channel_id}/typing"))).await;
    }

    pub async fn ack(&self, channel_id: &str, message_id: &str) -> Result<(), String> {
        let req = self.request(crate::discord::Method::POST, &format!("/channels/{channel_id}/messages/{message_id}/ack")).json(&json!({ "token": null }));
        self.run(req).await.map(|_| ())
    }

    /// Discord's Mark Unread: acks `ack_id`, just before the message marked, with the mentions after it.
    /// The gateway echoes it to every device as a manual MESSAGE_ACK.
    pub async fn ack_manual(&self, channel_id: &str, ack_id: u64, mention_count: u32) -> Result<(), String> {
        // A read ack still waiting to go would undo it.
        if let Ok(mut acks) = self.acks.lock() {
            acks.remove(channel_id);
        }
        let req = self.request(crate::discord::Method::POST, &format!("/channels/{channel_id}/messages/{ack_id}/ack")).json(&json!({ "manual": true, "mention_count": mention_count }));
        self.run(req).await.map(|_| ())
    }

    /// Clears one mention from Recent Mentions on every device; the channel's read state stays.
    pub async fn delete_mention(&self, message_id: &str) -> Result<(), String> {
        self.run(self.request(crate::discord::Method::DELETE, &format!("/users/@me/mentions/{message_id}"))).await.map(|_| ())
    }

    pub async fn profile(&self, user_id: &str, guild_id: Option<&str>) -> Result<Profile, String> {
        let mut path = format!("/users/{user_id}/profile?with_mutual_guilds=true&with_mutual_friends=true");
        if let Some(guild) = guild_id {
            path.push_str(&format!("&guild_id={guild}"));
        }
        let body = self.run(self.request(crate::discord::Method::GET, &path)).await?;
        let mut profile = parse_profile(user_id, &body);
        // No note answers 404, which reads as none; anything else leaves it unknown.
        let note = runtime().spawn(send_or_gone(self.request(crate::discord::Method::GET, &format!("/users/@me/notes/{user_id}")))).await.map_err(|e| e.to_string())?;
        profile.note_failed = note.is_err();
        profile.note = note.ok().flatten().and_then(|n| n["note"].as_str().map(str::to_owned)).filter(|n| !n.is_empty());
        Ok(profile)
    }

    /// A profile frame's layers, from the collectibles product its sku names.
    pub async fn profile_frame(&self, sku: &str) -> Result<Option<ProfileFrame>, String> {
        let body = self.run(self.request(crate::discord::Method::GET, &format!("/collectibles-products/{sku}"))).await?;
        Ok(parse_profile_frame(sku, &body))
    }

    /// What they've been doing lately: their content outbox, for the full profile's Recent activity.
    pub async fn recent_activity(&self, user_id: &str) -> Result<Vec<RecentEntry>, String> {
        let body = self.run(self.request(crate::discord::Method::GET, &format!("/content-inventory/users/{user_id}/outbox"))).await?;
        Ok(parse_outbox(&body))
    }

    // A profile effect's layers, from the collectibles product its sku names.
    pub async fn profile_effect(&self, sku: &str) -> Result<Vec<EffectLayer>, String> {
        let body = self.run(self.request(crate::discord::Method::GET, &format!("/collectibles-products/{sku}"))).await?;
        Ok(parse_profile_effect(&body))
    }

    /// Opens (or finds) the DM channel with a user.
    pub async fn open_dm(&self, user_id: &str) -> Result<Channel, String> {
        self.open_private(&[user_id.to_owned()]).await
    }

    /// The DM with one recipient, or a new group DM with several (type 3 in the answer).
    pub async fn open_private(&self, recipients: &[String]) -> Result<Channel, String> {
        let req = self.request(crate::discord::Method::POST, "/users/@me/channels").json(&json!({ "recipients": recipients }));
        let body = self.run(req).await?;
        parse_dm(&body, &Value::Null).ok_or_else(|| "Unexpected response".into())
    }

    /// The status you show. `since` is when you went idle (Unix milliseconds, 0 while here); `afk` has Discord push
    /// to your phone. `activities` ride along, or the update would wipe your custom status and what you're doing.
    pub fn send_presence(&self, status: Status, since: u64, afk: bool, activities: Vec<Value>) {
        self.gateway(json!({ "op": 3, "d": { "status": status_wire(status), "since": since, "activities": activities, "afk": afk } }));
    }

    /// A token for your linked Spotify account's player API, as Discord's client gets one; None while no Spotify
    /// account is linked with "Display Spotify as your status" on.
    pub async fn spotify_token(&self) -> Result<Option<String>, String> {
        let connections = self.run(self.request(crate::discord::Method::GET, "/users/@me/connections")).await?;
        let linked = connections.as_array().into_iter().flatten().find(|c| c["type"] == "spotify" && c["show_activity"] != false);
        let Some(id) = linked.and_then(|c| c["id"].as_str()) else { return Ok(None) };
        let body = self.run(self.request(crate::discord::Method::GET, &format!("/users/@me/connections/spotify/{id}/access-token"))).await?;
        Ok(body["access_token"].as_str().map(str::to_owned))
    }

    /// Plays on your active Spotify player: `{uris, position_ms}`.
    pub async fn spotify_play(&self, body: Value, token: &str) -> Result<(), String> {
        let req = transport::plain(crate::discord::Method::PUT, "https://api.spotify.com/v1/me/player/play").header(transport::header::AUTHORIZATION, format!("Bearer {token}")).json(&body);
        self.run(req).await.map(|_| ())
    }

    /// Spotify's Web API with your linked account's token: `GET /me/player` (null when nothing plays: 204),
    /// `PUT /me/notifications/player` (the dealer socket's subscription). A PUT goes with an empty body, which
    /// Spotify's player wants.
    pub async fn spotify(&self, method: crate::discord::Method, path: &str, token: &str) -> Result<Value, String> {
        let put = matches!(method, crate::discord::Method::PUT);
        let req = transport::plain(method, format!("https://api.spotify.com/v1{path}")).header(transport::header::AUTHORIZATION, format!("Bearer {token}"));
        self.run(if put { req.body("") } else { req }).await
    }

    /// An application's icon hash; `/rpc` is the public subset of the application, readable by anyone.
    pub async fn app_icon(&self, app_id: &str) -> Result<Option<String>, String> {
        let body = self.run(self.request(crate::discord::Method::GET, &format!("/applications/{app_id}/rpc"))).await?;
        Ok(body["icon"].as_str().map(str::to_owned))
    }

    /// Saves account settings: `patch` holds only the fields that changed.
    // Not verified: the legacy endpoint still accepting each field Settings sends (it accepts `status`).
    pub async fn set_account_settings(&self, patch: Value) -> Result<(), String> {
        let req = self.request(crate::discord::Method::PATCH, "/users/@me/settings").json(&patch);
        self.run(req).await.map(|_| ())
    }

    /// Changes your account (PATCH /users/@me): display name, username (with `password`), avatar, banner.
    /// Images go as data URIs. Returns the updated user.
    pub async fn modify_me(&self, patch: Value) -> Result<Value, String> {
        let req = self.request(crate::discord::Method::PATCH, "/users/@me").json(&patch);
        self.run(req).await
    }

    /// Your profile as its editor loads it, raw: `GET /users/{id}/profile`, with the server profile when `guild_id` is set.
    pub async fn my_profile(&self, user_id: &str, guild_id: Option<&str>) -> Result<Value, String> {
        let guild = guild_id.map(|g| format!("&guild_id={g}")).unwrap_or_default();
        self.run(self.request(crate::discord::Method::GET, &format!("/users/{user_id}/profile?with_mutual_guilds=false{guild}"))).await
    }

    /// Saves your main profile (PATCH /users/@me/profile): `bio`, `pronouns`, `accent_color`. Returns the profile.
    pub async fn modify_my_profile(&self, patch: Value) -> Result<Value, String> {
        self.run(self.request(crate::discord::Method::PATCH, "/users/@me/profile").json(&patch)).await
    }

    /// Saves your profile on one server (PATCH /guilds/{id}/profile/@me): `pronouns`, and for Nitro `bio` and `banner`.
    pub async fn modify_guild_profile(&self, guild_id: &str, patch: Value) -> Result<Value, String> {
        self.run(self.request(crate::discord::Method::PATCH, &format!("/guilds/{guild_id}/profile/@me")).json(&patch)).await
    }

    /// Saves your member entry on one server (PATCH /guilds/{id}/members/@me): `nick`, and for Nitro the server avatar.
    pub async fn modify_my_member(&self, guild_id: &str, patch: Value) -> Result<Value, String> {
        self.run(self.request(crate::discord::Method::PATCH, &format!("/guilds/{guild_id}/members/@me")).json(&patch)).await
    }

    /// Wears a server's tag next to your name, or none.
    pub async fn set_server_tag(&self, guild_id: Option<&str>) -> Result<Value, String> {
        let body = json!({ "identity_guild_id": guild_id, "identity_enabled": guild_id.is_some() });
        self.run(self.request(crate::discord::Method::PUT, "/users/@me/clan").json(&body)).await
    }

    /// A server's public profile, which carries its tag and badge.
    // Not verified: `GET /guilds/{id}/profile` and its `tag` / `badge` fields.
    pub async fn guild_profile(&self, guild_id: &str) -> Result<Value, String> {
        self.run(self.request(crate::discord::Method::GET, &format!("/guilds/{guild_id}/profile"))).await
    }

    /// What you own in the Shop: `[{sku_id, name, items: [{type, sku_id, ...}], expires_at}]`.
    pub async fn collectibles_purchases(&self) -> Result<Value, String> {
        self.run(self.request(crate::discord::Method::GET, "/users/@me/collectibles-purchases")).await
    }

    /// Joins a public server from its profile (PUT /guilds/{id}/members/@me).
    pub async fn join_guild(&self, guild_id: &str) -> Result<Value, ApiError> {
        self.thread_call(crate::discord::Method::PUT, format!("/guilds/{guild_id}/members/@me"), Some(json!({}))).await
    }

    /// Looks around a public server without joining it, for as long as this gateway session lasts.
    pub async fn preview_guild(&self, guild_id: &str, session: &str) -> Result<Value, ApiError> {
        self.thread_call(crate::discord::Method::PUT, format!("/guilds/{guild_id}/members/@me?lurker=true&session_id={session}"), Some(json!({}))).await
    }

    /// Your last avatars: `{avatars: [{id, storage_hash, description}]}`.
    pub async fn recent_avatars(&self) -> Result<Value, String> {
        self.run(self.request(crate::discord::Method::GET, "/users/@me/avatars")).await
    }

    pub async fn delete_recent_avatar(&self, avatar_id: &str) -> Result<(), String> {
        self.run(self.request(crate::discord::Method::DELETE, &format!("/users/@me/avatars/{avatar_id}"))).await.map(|_| ())
    }

    /// Any REST call the menus make: moderation, relationships, notes. `body` None sends no JSON.
    pub async fn call(&self, method: crate::discord::Method, path: String, body: Option<Value>) -> Result<Value, String> {
        self.call_with_reason(method, path, body, None).await
    }

    /// The same, with a moderation reason for the audit log, URI-encoded as Discord's client sends it.
    pub async fn call_with_reason(&self, method: crate::discord::Method, path: String, body: Option<Value>, reason: Option<&str>) -> Result<Value, String> {
        let req = self.request(method, &path);
        let req = match reason {
            Some(reason) => req.header("X-Audit-Log-Reason", audit_reason(reason)),
            None => req,
        };
        let req = match body {
            Some(body) => req.json(&body),
            None => req,
        };
        self.run(req).await
    }

    /// A call whose failure the caller reads itself: Discord's status and body as sent, with none of `call`'s
    /// retries (a publish's 429 carries the minutes to wait in `retry_after`).
    pub async fn call_raw(&self, method: crate::discord::Method, path: String, body: Option<Value>) -> Result<(u16, Value), String> {
        let req = self.request(method, &path);
        let req = match body {
            Some(body) => req.json(&body),
            None => req,
        };
        let sent = async move {
            let res = req.send().await.map_err(|e| e.to_string())?;
            let status = res.status().as_u16();
            Ok((status, res.json().await.unwrap_or(Value::Null)))
        };
        runtime().spawn(sent).await.map_err(|e| e.to_string())?
    }

    /// The message a link points at, through the history endpoint (`around`, one message), as Discord's
    /// client does. None: it's gone, or the channel isn't one you can read (403, or no history access, which
    /// returns an empty list).
    pub async fn linked_message(&self, channel_id: &str, message_id: &str) -> Result<Option<Message>, String> {
        let req = self.request(crate::discord::Method::GET, &format!("/channels/{channel_id}/messages?around={message_id}&limit=1"));
        let body = runtime().spawn(send_or_gone(req)).await.map_err(|e| e.to_string())??;
        Ok(body.and_then(|b| b.as_array()?.iter().filter_map(parse_message).find(|m| m.id == message_id)))
    }

    /// An invite's server card. None: the code is unknown or expired (404).
    pub async fn invite(&self, code: &str) -> Result<Option<Invite>, String> {
        let req = self.request(crate::discord::Method::GET, &format!("/invites/{code}?with_counts=true"));
        let body = runtime().spawn(send_or_gone(req)).await.map_err(|e| e.to_string())??;
        Ok(body.as_ref().and_then(parse_invite_card))
    }

    /// Accepts an invite (`POST /invites/{code}`): a server's, a group DM's or a friend's; already in succeeds too.
    /// Discord usually wants a captcha first (see `call_with_captcha`).
    pub async fn join_invite(&self, code: &str, captchas: mpsc::UnboundedSender<crate::captcha::Page>) -> Result<Accepted, ApiError> {
        let body = self.call_with_captcha(crate::discord::Method::POST, format!("/invites/{code}"), Some(json!({})), captchas).await?;
        Accepted::parse(&body).ok_or_else(|| ApiError::from("Unexpected response".to_owned()))
    }

    /// A call Discord may answer with a captcha (joining a server, sending a friend request): its page goes
    /// out on `captchas` to be shown, and the call is retried with the solved key, as the sign-in
    /// does (`auth::exchange_ticket`). Other failures read as `send` words them.
    pub async fn call_with_captcha(&self, method: crate::discord::Method, path: String, body: Option<Value>, captchas: mpsc::UnboundedSender<crate::captcha::Page>) -> Result<Value, ApiError> {
        let client = self.clone();
        runtime().spawn(async move { client.captcha_loop(method, &path, body, captchas).await }).await.map_err(|e| ApiError::from(e.to_string()))?
    }

    pub(super) async fn captcha_loop(&self, method: crate::discord::Method, path: &str, body: Option<Value>, captchas: mpsc::UnboundedSender<crate::captcha::Page>) -> Result<Value, ApiError> {
        let mut solved: Option<(crate::captcha::Challenge, String)> = None;
        for _ in 0..3 {
            let mut req = self.request(method.clone(), path);
            if let Some(body) = &body {
                req = req.json(body);
            }
            if let Some((challenge, answer)) = &solved {
                for (name, value) in challenge.headers(answer) {
                    req = req.header(name, value);
                }
            }
            let res = req.send().await.map_err(|e| e.to_string())?;
            let status = res.status();
            let body: Value = res.json().await.unwrap_or(Value::Null);
            if status.is_success() {
                return Ok(body);
            }
            let Some(challenge) = crate::captcha::Challenge::from_response(&body) else {
                eprintln!("http: {status} {path} (code {}): {body}", body["code"]);
                return Err(ApiError { status: status.as_u16(), code: body["code"].as_u64(), text: error_text(status.as_u16(), &body) });
            };
            let (page, pending) = crate::captcha::serve(&challenge).await?;
            let _ = captchas.unbounded_send(page);
            solved = Some((challenge, pending.solved().await?));
        }
        Err(ApiError::from("Discord kept asking for a captcha".to_owned()))
    }

    /// Marks several channels read at once (a server's "Mark As Read").
    // A form upload with one file, as sticker creation takes it.
    pub async fn call_form(&self, path: String, fields: Vec<(&'static str, String)>, file_name: String, bytes: Vec<u8>) -> Result<Value, String> {
        let form = fields.into_iter().fold(transport::multipart::Form::new(), |form, (key, value)| form.text(key, value));
        let form = form.part("file", transport::multipart::Part::bytes(bytes).file_name(file_name));
        self.run(self.request(crate::discord::Method::POST, &path).multipart(form)).await
    }

    // A JSON body with files, as `payload_json` and `files[n]` parts; the body names each by its index.
    pub async fn call_files(&self, path: String, payload: Value, files: Vec<Upload>) -> Result<Value, String> {
        let payload = payload.to_string();
        if unmade::names_unmade(&payload) {
            return Err(unmade::REFUSED.to_owned());
        }
        let req = self.request(crate::discord::Method::POST, &path);
        let sent = async move {
            let mut form = transport::multipart::Form::new().text("payload_json", payload);
            for (i, file) in files.into_iter().enumerate() {
                let bytes = std::fs::read(&file.path).map_err(|e| format!("{}: {e}", file.name))?;
                form = form.part(format!("files[{i}]"), transport::multipart::Part::bytes(bytes).file_name(file.name));
            }
            send(req.multipart(form)).await
        };
        runtime().spawn(sent).await.map_err(|e| e.to_string())?
    }

    pub async fn ack_bulk(&self, reads: Vec<(String, u64)>) -> Result<(), String> {
        for reads in reads.chunks(ACK_BULK_MAX) {
            let read_states: Vec<Value> = reads.iter().map(|(channel, message)| json!({ "channel_id": channel, "message_id": message.to_string(), "read_state_type": 0 })).collect();
            let req = self.request(crate::discord::Method::POST, "/read-states/ack-bulk").json(&json!({ "read_states": read_states }));
            self.run(req).await?;
        }
        Ok(())
    }
}

// A page of bookmarks. One whose message is gone keeps its place, saying so, so it can still be removed.
pub(super) fn bookmarks(body: &Value) -> (Vec<Message>, Option<String>) {
    let results = || body["results"].as_array().into_iter().flatten();
    let gone = |save: &Value| {
        let mut message = Message { id: save["message_id"].as_str()?.to_owned(), channel_id: save["channel_id"].as_str()?.to_owned(), content: "A message you bookmarked could not be found.".into(), ..Default::default() };
        message.author.name = save["author_summary"].as_str().unwrap_or_default().to_owned();
        message.timestamp = save["saved_at"].as_str().unwrap_or_default().to_owned();
        Some(message)
    };
    let list = results().filter_map(|r| parse_message(&r["message"]).or_else(|| gone(&r["save_data"]))).collect();
    let next = results().last().filter(|_| body["has_more"] == true).and_then(|r| r["save_data"]["saved_at"].as_str()).map(str::to_owned);
    (list, next)
}

// `bookmark_ids` from GET /users/@me/saved-messages. Not verified: each entry's shape; read as either a
// message id or a save with `message_id`.
pub(super) fn bookmark_ids(list: &Value) -> Vec<String> {
    list.as_array().into_iter().flatten().filter_map(|v| v.as_str().or_else(|| v["message_id"].as_str())).map(str::to_owned).collect()
}

// encodeURIComponent: everything but letters, digits and -_.!~*'() is escaped.
const URI_COMPONENT: &percent_encoding::AsciiSet = &percent_encoding::NON_ALPHANUMERIC.remove(b'-').remove(b'_').remove(b'.').remove(b'!').remove(b'~').remove(b'*').remove(b'\'').remove(b'(').remove(b')');

fn audit_reason(reason: &str) -> String {
    percent_encoding::utf8_percent_encode(reason, URI_COMPONENT).to_string()
}

#[cfg(test)]
mod audit_reason_tests {
    #[test]
    fn reasons_are_encoded_like_encode_uri_component() {
        assert_eq!(super::audit_reason("Breaking server rules"), "Breaking%20server%20rules");
        assert_eq!(super::audit_reason("spam (again)! café"), "spam%20(again)!%20caf%C3%A9");
    }
}
