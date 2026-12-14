// Waffle patch: Spirc's state reports go out from here, in order and coalesced to the latest, so its command loop
// never waits on Spotify's answer (upstream awaits each report inline, and every command queues behind it). Each
// answer, the cluster as it now stands, goes to the player. Drop this patch if upstream stops awaiting reports.
use std::sync::Arc;

use librespot_core::Session;
use protobuf::Message;
use tokio::sync::watch;

use crate::{
    Playback,
    protocol::connect::{Cluster, PutStateRequest},
};

pub(crate) struct Reporter(watch::Sender<Option<PutStateRequest>>);

impl Reporter {
    pub(crate) fn new(session: Session, player: Arc<dyn Playback>) -> Self {
        let (send, mut latest) = watch::channel(None::<PutStateRequest>);
        // Ends once the Reporter drops, with its SpircTask.
        tokio::spawn(async move {
            while latest.changed().await.is_ok() {
                let Some(request) = latest.borrow_and_update().clone() else { continue };
                match session.spclient().put_connect_state_request(&request).await {
                    Ok(answer) => {
                        if let Ok(cluster) = Cluster::parse_from_bytes(&answer) {
                            player.connect_state_changed(&cluster);
                        }
                    }
                    Err(why) => log::error!("state report: {why}"),
                }
            }
        });
        Self(send)
    }

    pub(crate) fn report(&self, request: PutStateRequest) {
        self.0.send_replace(Some(request));
    }
}
