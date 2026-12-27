//! Playing a file straight from its public link: the player asks for a piece at a time, and pieces in a row come down one
//! connection. A request for each would make thousands of an evening's video, and a storage counts requests against its file.
use std::sync::{Arc, Mutex, PoisonError};

use bytes::{Bytes, BytesMut};
use futures::{FutureExt, future::BoxFuture};
use reqwest::{Client, Response, StatusCode};
use tokio::{runtime::Handle, sync::oneshot};

use super::{
    fetch::{Stop, ask, client, locate, ranged},
    shared::SharedFile,
};
use crate::playback::Source;

// Connections kept: where it plays, and where a file keeps its index or its sound apart from the picture.
const LANES: usize = 3;
// Reading past this much is quicker than asking anew.
const SKIP: u64 = 2 << 20;
const TRIES: u32 = 4;

struct Stream {
    client: Client,
    file: SharedFile,
    // Where the file itself is: OneDrive's and pCloud's addresses end after a while, so it's looked up again.
    at: tokio::sync::Mutex<Option<String>>,
    // The one used longest ago first.
    lanes: Mutex<Vec<Lane>>,
}

// A connection being read in turns: each piece hands it to the one after.
struct Lane {
    next: u64,
    turn: oneshot::Receiver<Option<Tap>>,
}

struct Tap {
    response: Response,
    at: u64,
    left: Bytes,
}

impl Tap {
    async fn read(&mut self, from: u64, to: u64) -> Result<Bytes, Stop> {
        let mut piece = BytesMut::with_capacity((to - from) as usize);
        while self.at < to {
            if self.left.is_empty() {
                self.left = self.response.chunk().await?.ok_or_else(Stop::broken)?;
            }
            let until = if self.at < from { from } else { to };
            let part = self.left.split_to((until - self.at).min(self.left.len() as u64) as usize);
            if self.at >= from {
                piece.extend_from_slice(&part);
            }
            self.at += part.len() as u64;
        }
        Ok(piece.freeze())
    }
}

impl Stream {
    async fn connect(&self, from: u64) -> Result<Response, Stop> {
        let mut at = self.at.lock().await;
        if let Some(known) = at.clone() {
            match ask(&self.client, &self.file.place, &known, Some(from)).await {
                Err(stop) if !stop.again => {}
                other => return other,
            }
        }
        let found = locate(&self.client, &self.file).await?;
        *at = Some(found.clone());
        ask(&self.client, &self.file.place, &found, Some(from)).await
    }

    async fn tap(&self, from: u64) -> Result<Tap, Stop> {
        let response = self.connect(from).await?;
        match response.status() {
            StatusCode::PARTIAL_CONTENT => Ok(Tap { response, at: from, left: Bytes::new() }),
            _ => Err(Stop::end("The storage only sends whole files. Download it instead.")),
        }
    }

    // Takes its place in line now, in the order the pieces are asked for; the reading waits for its turn.
    fn piece(self: &Arc<Self>, from: u64, to: u64) -> BoxFuture<'static, Result<Bytes, String>> {
        let (pass, turn) = oneshot::channel();
        let before = {
            let mut lanes = self.lanes.lock().unwrap_or_else(PoisonError::into_inner);
            let near = |lane: &Lane| lane.next <= from && from - lane.next <= SKIP;
            let lane = lanes.iter().enumerate().filter(|(_, lane)| near(lane)).max_by_key(|(_, lane)| lane.next).map(|(i, _)| i);
            let before = lane.map(|i| lanes.remove(i).turn);
            if lanes.len() >= LANES {
                lanes.remove(0);
            }
            lanes.push(Lane { next: to, turn });
            before
        };
        let this = self.clone();
        async move {
            let mut tap = match before {
                Some(turn) => turn.await.ok().flatten(),
                None => None,
            };
            let mut tries = 0;
            loop {
                let read = async {
                    let mut open = match tap.take() {
                        Some(tap) => tap,
                        None => this.tap(from).await?,
                    };
                    let bytes = open.read(from, to).await?;
                    Ok::<_, Stop>((open, bytes))
                };
                match read.await {
                    Ok((open, bytes)) => {
                        pass.send(Some(open)).ok();
                        return Ok(bytes);
                    }
                    Err(stop) => {
                        tries += 1;
                        if !stop.again || tries >= TRIES {
                            return Err(clause(&stop.why));
                        }
                        // A connection left waiting while paused has often been closed: the first new try goes at once.
                        if tries > 1 {
                            tokio::time::sleep(std::time::Duration::from_millis(250 << tries)).await;
                        }
                    }
                }
            }
        }
        .boxed()
    }
}

// The player says it after "It didn't load: ", and ends it itself.
fn clause(why: &str) -> String {
    let why = why.trim_end_matches('.');
    match ["It ", "It'", "The ", "Too "].iter().any(|start| why.starts_with(start)) {
        true => why[..1].to_lowercase() + &why[1..],
        false => why.to_owned(),
    }
}

/// The file as the player reads it. Blocking until the storage has answered: call off the UI thread.
pub fn source(file: &SharedFile, runtime: Handle) -> Result<Arc<Source>, String> {
    let stream = Arc::new(Stream { client: client()?, file: file.clone(), at: Default::default(), lanes: Mutex::default() });
    let first = runtime.block_on(stream.tap(0)).map_err(|stop| clause(&stop.why))?;
    let len = ranged(&first.response).filter(|len| *len > 0).ok_or("the storage didn't say how big it is")?;
    let (pass, turn) = oneshot::channel();
    pass.send(Some(first)).ok();
    stream.lanes.lock().unwrap_or_else(PoisonError::into_inner).push(Lane { next: 0, turn });
    Ok(Source::remote(len, Box::new(move |from, to| stream.piece(from, to)), runtime))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        cloud::shared::split,
        discord::runtime,
        playback::{Playback, still},
    };
    use std::io::{BufRead, BufReader, Write};

    fn file(url: &str) -> SharedFile {
        split(&format!("**a.mkv** (3.00 GB) [Download]({url})")).1.remove(0)
    }

    // Serves `body` in ranges, each answer on a connection of its own that closes after `most` bytes; says where each began.
    fn serve(body: Vec<u8>, most: usize) -> (String, Arc<Mutex<Vec<usize>>>) {
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let (url, asked) = (format!("http://{}/a.mkv", server.local_addr().unwrap()), Arc::<Mutex<Vec<usize>>>::default());
        let seen = asked.clone();
        std::thread::spawn(move || {
            for stream in server.incoming() {
                let (mut stream, body, seen) = (stream.unwrap(), body.clone(), seen.clone());
                std::thread::spawn(move || {
                    let head = BufReader::new(stream.try_clone().unwrap()).lines().map_while(Result::ok).take_while(|line| !line.is_empty());
                    let from = head.filter_map(|line| line.to_lowercase().strip_prefix("range: bytes=").and_then(|r| r.split('-').next()?.parse::<usize>().ok())).last().unwrap();
                    seen.lock().unwrap().push(from);
                    write!(stream, "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {from}-{}/{}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len() - 1, body.len(), body.len() - from).ok();
                    stream.write_all(&body[from..body.len().min(from.saturating_add(most))]).ok();
                });
            }
        });
        (url, asked)
    }

    fn body(len: usize) -> Vec<u8> {
        (0..len).map(|i| (i % 251) as u8).collect()
    }

    #[test]
    fn pieces_in_a_row_share_a_connection_and_a_jump_gets_its_own() {
        let whole = body(12 << 20);
        let (url, asked) = serve(whole.clone(), usize::MAX);
        let stream = Arc::new(Stream { client: client().unwrap(), file: file(&url), at: Default::default(), lanes: Mutex::default() });
        let mb = 1u64 << 20;
        let wanted = [(0, mb), (mb, 2 * mb), (3 * mb, 4 * mb), (10 * mb, 11 * mb), (4 * mb, 5 * mb), (11 * mb, 12 * mb)];
        let pieces: Vec<_> = wanted.iter().map(|(from, to)| runtime().spawn(stream.piece(*from, *to))).collect();
        for ((from, to), piece) in wanted.into_iter().zip(pieces) {
            assert!(runtime().block_on(piece).unwrap().unwrap() == whole[from as usize..to as usize], "{from}");
        }
        let mut asked = asked.lock().unwrap().clone();
        asked.sort();
        assert_eq!(asked, [0, 10 << 20]);
    }

    #[test]
    fn a_connection_that_closes_is_picked_up_where_it_was() {
        let whole = body(3 << 20);
        let (url, _) = serve(whole.clone(), 1_300_000);
        let stream = Arc::new(Stream { client: client().unwrap(), file: file(&url), at: Default::default(), lanes: Mutex::default() });
        let half = 512u64 << 10;
        for block in 0..6 {
            let (from, to) = (block * half, (block + 1) * half);
            assert!(runtime().block_on(stream.piece(from, to)).unwrap() == whole[from as usize..to as usize], "{block}");
        }
    }

    #[test]
    fn a_video_plays_from_a_link() {
        let clip = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/testdata/tracks.mkv")).unwrap();
        let (url, _) = serve(clip, usize::MAX);
        let source = source(&file(&url), runtime().handle().clone()).unwrap();
        assert!(still(source.clone()).is_some());
        assert!(Playback::open(source).is_ok());
    }

    #[test]
    fn what_went_wrong_fits_the_players_sentence() {
        assert_eq!(clause("It isn't there any more, or it isn't shared."), "it isn't there any more, or it isn't shared");
        assert_eq!(clause("OneDrive had a problem."), "OneDrive had a problem");
    }

    // Run by hand, with public links to videos: WAFFLE_LINKS="https://… https://…" cargo test --bin waffle public_videos -- --ignored --nocapture
    #[test]
    #[ignore = "streams from the internet"]
    fn public_videos_play() {
        let secs = |since: std::time::Instant| since.elapsed().as_secs_f32();
        for link in std::env::var("WAFFLE_LINKS").unwrap().split_whitespace() {
            let (file, began) = (file(link), std::time::Instant::now());
            let source = match source(&file, runtime().handle().clone()) {
                Ok(source) => source,
                Err(why) => {
                    println!("{}: {why}", file.from());
                    continue;
                }
            };
            let opened = secs(began);
            let picture = still(source.clone()).map(|picture| picture.dimensions());
            let drawn = secs(began);
            source.read_ahead(true);
            let playback = Playback::open(source.clone()).map(|_| "plays").map_err(|failure| failure.sentence());
            println!("{}: {} MB, answered {opened:.1}s, first picture {picture:?} {drawn:.1}s, {playback:?}", file.from(), source.len() >> 20);
            let stream = Arc::new(Stream { client: client().unwrap(), file, at: Default::default(), lanes: Mutex::default() });
            let (most, piece) = (source.len().min(20 << 20) >> 19, 512u64 << 10);
            let began = std::time::Instant::now();
            for block in 0..most {
                runtime().block_on(stream.piece(block * piece, (block + 1) * piece)).unwrap();
            }
            let (read, middle) = (secs(began), source.len() / 2);
            runtime().block_on(stream.piece(middle, source.len().min(middle + (64 << 10)))).unwrap();
            println!("  {} MB in {read:.1}s, a jump to the middle {:.1}s", most / 2, secs(began) - read);
        }
    }
}
