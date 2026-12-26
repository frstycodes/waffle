// Picking up what an earlier run left in the cache, and letting go of it all when the account changes.
use super::*;

/// Picks up every share an earlier run left in the cache: the sender's own files go back to being shared,
/// downloads resume. Reads the cache off the main thread, and binds endpoints only if there is something to pick up.
pub fn restore(user_id: String, waffle: WeakEntity<Waffle>, cx: &mut App) {
    // Once per account: a reconnect's second Ready finds it done.
    if std::mem::replace(&mut cx.default_global::<P2p>().restored, true) {
        return;
    }
    let records = cx.background_spawn(async {
        if let Some(dir) = disk::dir() {
            disk::sweep_once(&dir);
        }
        disk::records_cached()
    });
    cx.spawn(async move |cx| {
        let records = records.await;
        cx.update(|cx| {
            let now = disk::now();
            for (record, cached) in records.into_iter().filter(|(r, _)| belongs(r, &user_id)) {
                let key = match (record.role, record.secret) {
                    (Role::Sending, Some(secret)) => NodeKey::Sending(secret),
                    (Role::Sending, None) => NodeKey::Legacy,
                    (Role::Receiving, _) => NodeKey::Receiving,
                };
                let ended = record.stopped || record.own.over(now);
                let phase = phase(&record, cached, now);
                let was_complete = record.complete || record.role == Role::Sending;
                // A download whose copy never got started has none yet: attaching makes it.
                let idle = matches!(phase, Phase::Stopped | Phase::Offered) || (!cached && phase != Phase::Fetching);
                let transfer = cx.new(|cx| {
                    let mut t = Transfer {
                        share_only: record.share_only,
                        declined: record.declined,
                        account: user_id.clone(),
                        own: record.own.clone(),
                        ..Transfer::new(record.manifest.clone(), record.role, phase, key, waffle.clone())
                    };
                    t.post_in(&record.channel, cx);
                    t
                });
                cx.default_global::<P2p>().transfers.insert(slot(&record.manifest), transfer.clone());
                // Stopped, or saved with its copy dropped: nothing to share, so no endpoint.
                if idle {
                    transfer.update(cx, |t, cx| if ended { t.record(cx) });
                    continue;
                }
                let node = node(key, user_id.clone(), cx);
                transfer.update(cx, |t, cx| t.attach(node, was_complete && cached, cx));
            }
        });
    })
    // lint-allow(detached-task): one read of the cache folder, then it ends
    .detach();
}

/// Before another account signs in: every endpoint closes, so nobody is told the old account's id, and the next
/// account's Ready restores its own files. The cache on disk stays.
pub fn reset(cx: &mut App) {
    let P2p { nodes, transfers, .. } = std::mem::take(cx.default_global::<P2p>());
    for transfer in transfers.into_values() {
        transfer.update(cx, |t, _| {
            if let (Some(node), Some(share)) = (&t.node, &t.share) {
                node.remove(&share.root);
            }
            (t.share, t.node, t.ticker, t.saving, t.fetching, t.attaching, t.opening) = (None, None, None, None, None, None, None);
        });
    }
    crate::discord::runtime().spawn(async move {
        for node in nodes.into_values() {
            if let Ok(node) = node.await {
                node.close().await;
            }
        }
    });
}

// Records from before the account was kept belong to whoever posted the file, or to anyone for a download.
fn belongs(record: &Record, user_id: &str) -> bool {
    match record.role {
        Role::Sending => record.manifest.sender_id == user_id,
        Role::Receiving => record.account.is_empty() || record.account == user_id,
    }
}

fn phase(record: &Record, cached: bool, now: u64) -> Phase {
    match (&record.role, &record.saved_to) {
        (Role::Sending, _) if record.stopped || record.own.over(now) => Phase::Stopped,
        (Role::Sending, _) => Phase::Sharing,
        (Role::Receiving, Some(path)) => Phase::Saved(path.clone()),
        (Role::Receiving, None) if record.declined => Phase::Offered,
        (Role::Receiving, None) if record.share_only && record.complete => if cached { Phase::Sharing } else { Phase::Offered },
        (Role::Receiving, None) => Phase::Fetching,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(role: Role) -> Record {
        let manifest = Manifest { name: "clip.mp4".into(), size: 1 << 20, mime: "video/mp4".into(), root: [1; 32], key: [2; 32], sender_id: "7".into(), sender_node: [3; 32], video: None };
        Record { manifest, role, last_used: 0, saved_to: None, share_only: false, complete: false, secret: None, channel: String::new(), place: Place::Server, own: Own::default(), stopped: false, declined: false, account: "2".into() }
    }

    #[test]
    fn a_restart_resumes_downloads_and_leaves_cancelled_ones() {
        assert_eq!(phase(&record(Role::Receiving), false, 0), Phase::Fetching);
        assert_eq!(phase(&Record { declined: true, ..record(Role::Receiving) }, false, 0), Phase::Offered);
        let dropped = Record { share_only: true, complete: true, ..record(Role::Receiving) };
        assert_eq!((phase(&dropped, true, 0), phase(&dropped, false, 0)), (Phase::Sharing, Phase::Offered));
    }

    #[test]
    fn an_account_restores_only_its_own() {
        assert!(belongs(&record(Role::Receiving), "2") && !belongs(&record(Role::Receiving), "7"));
        assert!(belongs(&record(Role::Sending), "7") && !belongs(&record(Role::Sending), "2"));
        assert!(belongs(&Record { account: String::new(), ..record(Role::Receiving) }, "9"));
    }

    #[gpui_kit::test]
    fn a_reset_forgets_every_endpoint_and_restores_again(cx: &mut gpui_kit::TestAppContext) {
        cx.update(|cx| {
            cx.default_global::<P2p>().restored = true;
            transfer_for(&record(Role::Receiving).manifest, "channel", WeakEntity::new_invalid(), cx);
            reset(cx);
            let p2p = cx.global::<P2p>();
            assert!(!p2p.restored && p2p.nodes.is_empty());
        });
    }
}
