// Apart from unmade.rs, which examples/voice_join.rs also builds, without the client.
use super::{unmade::*, *};

fn client() -> (Client, mpsc::UnboundedReceiver<Value>) {
    let (commands, sent) = mpsc::unbounded();
    let (voice, _) = crate::voice::GatewayHandle::new();
    (Client { token: String::new(), commands, voice, acks: Default::default(), subscriptions: Default::default(), turns: Default::default() }, sent)
}

// Every call here would fail another way (no such host, no token) if it got past the guard.
#[test]
fn no_request_names_an_unmade_thread() {
    let id = unmade_id("7");
    assert!(is_unmade(&id) && !is_unmade("7"));
    let (client, _sent) = client();
    futures::executor::block_on(async {
        let path = client.call(Method::POST, format!("/channels/{id}/typing"), None).await;
        assert_eq!(path.unwrap_err(), REFUSED);
        let query = client.call(Method::GET, format!("/x?channel_id={}", id.replace(':', "%3A")), None).await;
        assert_eq!(query.unwrap_err(), REFUSED);
        let body = client.call(Method::POST, "/x".into(), Some(json!({ "read_states": [{ "channel_id": id }] }))).await;
        assert_eq!(body.unwrap_err(), REFUSED);
        assert!(client.interact(json!({ "type": 2, "channel_id": id })).await.is_err());
        assert!(client.put_uploads(&id, &[]).await.is_err_and(|e| e == REFUSED));
        let form = client.call_files("/x".into(), json!({ "channel_id": id }), Vec::new()).await;
        assert_eq!(form.unwrap_err(), REFUSED);
    });
}

#[test]
fn no_gateway_command_names_one() {
    let (client, mut sent) = client();
    client.gateway(json!({ "op": 37, "d": { "channels": { unmade_id("7"): [[0, 99]] } } }));
    client.gateway(json!({ "op": 37, "d": { "channels": { "7": [[0, 99]] } } }));
    drop(client);
    let sent: Vec<Value> = futures::executor::block_on(async {
        let mut all = Vec::new();
        while let Some(command) = futures::StreamExt::next(&mut sent).await {
            all.push(command);
        }
        all
    });
    assert_eq!(sent, [json!({ "op": 37, "d": { "channels": { "7": [[0, 99]] } } })]);
}
