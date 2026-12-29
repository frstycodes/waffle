// The bytes of a media file, wherever they are: in memory, on disk or on a server that answers range
// requests, read in blocks as they're needed with a few asked for ahead. Only a window of a remote file is
// ever held, so an hour of video costs the same memory as a minute.
use std::{
    collections::{HashMap, HashSet},
    sync::{
        Arc, Condvar, Mutex, PoisonError,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    time::Duration,
};

use bytes::Bytes;
use futures::future::BoxFuture;

const BLOCK: u64 = 512 << 10;
// Blocks of a remote file kept: 32 MB.
const KEPT: usize = 64;
// Blocks asked for past the one being read once a video plays (8 MB), and requests at a time.
const AHEAD: usize = 16;
const AT_ONCE: usize = 4;
const TRIES: u32 = 4;
const WAIT: Duration = Duration::from_millis(50);
// One packet, or one header, never needs more than this; a size past it is a damaged file.
const MAX_PIECE: usize = 64 << 20;

#[derive(Clone, Debug, PartialEq)]
pub enum Fault {
    // The reader was told to stop: a seek or the player going away.
    Stopped,
    End,
    Bad(String),
}

pub type Read_<T> = Result<T, Fault>;

pub fn bad<T>(what: impl Into<String>) -> Read_<T> {
    Err(Fault::Bad(what.into()))
}

impl std::fmt::Display for Fault {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Stopped => f.write_str("stopped"),
            Self::End => f.write_str("the file ends early"),
            Self::Bad(what) => f.write_str(what),
        }
    }
}

// Asks for bytes `from..to` of a remote file.
pub type Fetch = Box<dyn Fn(u64, u64) -> BoxFuture<'static, Result<Bytes, String>> + Send + Sync>;

pub struct Source {
    len: u64,
    place: Place,
}

enum Place {
    Memory(Bytes),
    #[cfg(any(target_os = "windows", test))]
    File(Mutex<std::fs::File>),
    Remote(Arc<Remote>),
}

struct Remote {
    len: u64,
    fetch: Fetch,
    runtime: tokio::runtime::Handle,
    blocks: Mutex<Blocks>,
    landed: Condvar,
    ahead: AtomicUsize,
    // Blocks that may still be asked for, where only a little of a file is worth fetching.
    allowed: AtomicUsize,
}

#[derive(Default)]
struct Blocks {
    held: HashMap<u64, (Bytes, u64)>,
    asked: HashSet<u64>,
    failed: HashMap<u64, String>,
    // Counts reads, to tell which block was used longest ago.
    reads: u64,
}

impl Source {
    pub fn memory(bytes: Bytes) -> Arc<Self> {
        Arc::new(Self {
            len: bytes.len() as u64,
            place: Place::Memory(bytes),
        })
    }

    #[cfg(any(target_os = "windows", test))]
    pub fn file(path: &std::path::Path) -> std::io::Result<Arc<Self>> {
        let file = std::fs::File::open(path)?;
        Ok(Arc::new(Self {
            len: file.metadata()?.len(),
            place: Place::File(Mutex::new(file)),
        }))
    }

    // Blocking until the first block is in: call off the UI thread. A server that ignores ranges sends the whole file,
    // which is held when it's no more than `most_whole`.
    pub fn http(
        url: &str,
        most_whole: u64,
        runtime: tokio::runtime::Handle,
    ) -> Result<Arc<Self>, String> {
        let client = reqwest::Client::new();
        let first = {
            let (client, url) = (client.clone(), url.to_owned());
            runtime.block_on(async move { open(&client, &url, most_whole).await })?
        };
        let (len, first) = match first {
            First::Whole(bytes) => return Ok(Self::memory(bytes)),
            First::Part { len, bytes } => (len, bytes),
        };
        let url = url.to_owned();
        let fetch: Fetch = Box::new(move |from, to| {
            let (client, url) = (client.clone(), url.clone());
            Box::pin(async move { range(&client, &url, from, to).await })
        });
        let source = Self::remote(len, fetch, runtime);
        if let Place::Remote(remote) = &source.place
            && (bytes_of(len, 0) == first.len() as u64)
        {
            remote.lock().held.insert(0, (first, 0));
        }
        Ok(source)
    }

    pub fn remote(len: u64, fetch: Fetch, runtime: tokio::runtime::Handle) -> Arc<Self> {
        let remote = Remote {
            len,
            fetch,
            runtime,
            blocks: Mutex::default(),
            landed: Condvar::new(),
            ahead: AtomicUsize::new(0),
            allowed: AtomicUsize::new(usize::MAX),
        };
        Arc::new(Self {
            len,
            place: Place::Remote(Arc::new(remote)),
        })
    }

    pub fn len(&self) -> u64 {
        self.len
    }

    // A file that plays reads on ahead; one only looked at for its first picture doesn't.
    pub fn read_ahead(&self, on: bool) {
        if let Place::Remote(remote) = &self.place {
            remote
                .ahead
                .store(if on { AHEAD } else { 0 }, Ordering::Relaxed);
        }
    }

    // Fetches no more than about `bytes` from here on; reading past that fails.
    pub fn allow(&self, bytes: u64) {
        if let Place::Remote(remote) = &self.place {
            remote
                .allowed
                .store(bytes.div_ceil(BLOCK) as usize, Ordering::Relaxed);
        }
    }

    // Fills what it can of `into` from `at` on, at least a byte; End past the end.
    fn read(&self, at: u64, into: &mut [u8], stop: &AtomicBool) -> Read_<usize> {
        if at >= self.len {
            return Err(Fault::End);
        }
        match &self.place {
            Place::Memory(bytes) => {
                let rest = &bytes[at as usize..];
                let n = rest.len().min(into.len());
                into[..n].copy_from_slice(&rest[..n]);
                Ok(n)
            }
            #[cfg(any(target_os = "windows", test))]
            Place::File(file) => {
                use std::io::{Read, Seek, SeekFrom};
                let mut file = file.lock().unwrap_or_else(PoisonError::into_inner);
                let read = file.seek(SeekFrom::Start(at)).and_then(|_| file.read(into));
                match read {
                    Ok(0) => Err(Fault::End),
                    Ok(n) => Ok(n),
                    Err(error) => bad(error.to_string()),
                }
            }
            Place::Remote(remote) => remote.read(at, into, stop),
        }
    }
}

fn bytes_of(len: u64, block: u64) -> u64 {
    ((block + 1) * BLOCK).min(len) - block * BLOCK
}

impl Remote {
    fn lock(&self) -> std::sync::MutexGuard<'_, Blocks> {
        self.blocks.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn read(self: &Arc<Self>, at: u64, into: &mut [u8], stop: &AtomicBool) -> Read_<usize> {
        let block = at / BLOCK;
        let mut blocks = self.lock();
        loop {
            if stop.load(Ordering::Relaxed) {
                return Err(Fault::Stopped);
            }
            blocks.reads += 1;
            let reads = blocks.reads;
            if let Some((bytes, used)) = blocks.held.get_mut(&block) {
                *used = reads;
                let rest = &bytes[(at - block * BLOCK) as usize..];
                let n = rest.len().min(into.len());
                into[..n].copy_from_slice(&rest[..n]);
                self.ask(&mut blocks, block);
                return Ok(n);
            }
            if let Some(why) = blocks.failed.remove(&block) {
                return bad(why);
            }
            self.ask(&mut blocks, block);
            blocks = self
                .landed
                .wait_timeout(blocks, WAIT)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }

    // Requests `block` and those after it that aren't here or on their way.
    fn ask(self: &Arc<Self>, blocks: &mut Blocks, block: u64) {
        let last = (self.len - 1) / BLOCK;
        let ahead = self.ahead.load(Ordering::Relaxed) as u64;
        for next in block..=(block + ahead).min(last) {
            let known = blocks.held.contains_key(&next)
                || blocks.asked.contains(&next)
                || blocks.failed.contains_key(&next);
            if known {
                continue;
            }
            // The block being waited for goes out whatever else is under way.
            if next != block && blocks.asked.len() >= AT_ONCE {
                return;
            }
            if self
                .allowed
                .try_update(Ordering::Relaxed, Ordering::Relaxed, |left| {
                    left.checked_sub(1)
                })
                .is_err()
            {
                blocks
                    .failed
                    .insert(next, "more of the file than is worth fetching".into());
                return;
            }
            blocks.asked.insert(next);
            let (this, from) = (self.clone(), next * BLOCK);
            let wanted = bytes_of(self.len, next);
            let fetch = (self.fetch)(from, from + wanted);
            self.runtime.spawn(async move {
                let got = fetch.await.and_then(|bytes| {
                    if bytes.len() as u64 == wanted {
                        Ok(bytes)
                    } else {
                        Err("the server sent the wrong part of the file".into())
                    }
                });
                let mut blocks = this.lock();
                blocks.asked.remove(&next);
                match got {
                    Ok(bytes) => {
                        let reads = blocks.reads;
                        blocks.held.insert(next, (bytes, reads));
                        blocks.make_room();
                    }
                    Err(why) => _ = blocks.failed.insert(next, why),
                }
                this.landed.notify_all();
            });
        }
    }
}

impl Blocks {
    fn make_room(&mut self) {
        while self.held.len() > KEPT {
            let Some(oldest) = self
                .held
                .iter()
                .min_by_key(|(_, (_, used))| *used)
                .map(|(block, _)| *block)
            else {
                return;
            };
            self.held.remove(&oldest);
        }
    }
}

enum First {
    Part { len: u64, bytes: Bytes },
    Whole(Bytes),
}

async fn open(client: &reqwest::Client, url: &str, most_whole: u64) -> Result<First, String> {
    let response = client
        .get(url)
        .header(reqwest::header::RANGE, format!("bytes=0-{}", BLOCK - 1))
        .send()
        .await
        .map_err(|e| e.without_url().to_string())?;
    let status = response.status();
    if !status.is_success() {
        return Err(refusal(status.as_u16()));
    }
    let len = response
        .headers()
        .get(reqwest::header::CONTENT_RANGE)
        .and_then(|v| v.to_str().ok())
        .and_then(total_of);
    if status.as_u16() == 206
        && let Some(len) = len
    {
        let bytes = response
            .bytes()
            .await
            .map_err(|e| e.without_url().to_string())?;
        return Ok(First::Part { len, bytes });
    }
    let too_big = || {
        format!(
            "this server only sends whole files, and this one is over {} MB",
            most_whole >> 20
        )
    };
    if response
        .content_length()
        .is_some_and(|len| len > most_whole)
    {
        return Err(too_big());
    }
    let mut response = response;
    let mut whole = Vec::new();
    while let Some(piece) = response
        .chunk()
        .await
        .map_err(|e| e.without_url().to_string())?
    {
        if (whole.len() + piece.len()) as u64 > most_whole {
            return Err(too_big());
        }
        whole.extend_from_slice(&piece);
    }
    Ok(First::Whole(whole.into()))
}

async fn range(client: &reqwest::Client, url: &str, from: u64, to: u64) -> Result<Bytes, String> {
    let mut why = String::new();
    for attempt in 0..TRIES {
        if attempt > 0 {
            tokio::time::sleep(Duration::from_millis(250 << attempt)).await;
        }
        let sent = client
            .get(url)
            .header(reqwest::header::RANGE, format!("bytes={from}-{}", to - 1))
            .timeout(Duration::from_secs(30))
            .send()
            .await;
        match sent {
            Ok(response) if response.status().as_u16() == 206 => match response.bytes().await {
                Ok(bytes) => return Ok(bytes),
                Err(error) => why = error.without_url().to_string(),
            },
            Ok(response) => {
                let status = response.status();
                why = refusal(status.as_u16());
                if !status.is_server_error() && status.as_u16() != 429 {
                    break;
                }
            }
            Err(error) => why = error.without_url().to_string(),
        }
    }
    Err(why)
}

fn refusal(status: u16) -> String {
    match status {
        403 | 404 | 410 => "the file is gone, or its link has expired".into(),
        status => format!("the server answered {status}"),
    }
}

// The whole length out of `bytes 0-1023/4096`.
fn total_of(content_range: &str) -> Option<u64> {
    content_range
        .rsplit_once('/')?
        .1
        .trim()
        .parse()
        .ok()
        .filter(|len| *len > 0)
}

// A place in a source, read through a small buffer.
pub struct Reader {
    source: Arc<Source>,
    stop: Arc<AtomicBool>,
    pos: u64,
    buffer: Vec<u8>,
    buffer_at: u64,
}

impl Reader {
    pub fn new(source: Arc<Source>, stop: Arc<AtomicBool>) -> Self {
        Self {
            source,
            stop,
            pos: 0,
            buffer: Vec::new(),
            buffer_at: 0,
        }
    }

    pub fn len(&self) -> u64 {
        self.source.len()
    }

    pub fn pos(&self) -> u64 {
        self.pos
    }

    pub fn seek(&mut self, to: u64) {
        self.pos = to;
    }

    pub fn left(&self) -> u64 {
        self.len().saturating_sub(self.pos)
    }

    pub fn fill(&mut self, mut into: &mut [u8]) -> Read_<()> {
        while !into.is_empty() {
            let offset = self.pos.wrapping_sub(self.buffer_at);
            let held = if offset < self.buffer.len() as u64 {
                &self.buffer[offset as usize..]
            } else {
                &[]
            };
            if held.is_empty() {
                // Large pieces go straight where they're wanted.
                if into.len() >= 32 << 10 {
                    let n = self.source.read(self.pos, into, &self.stop)?;
                    self.pos += n as u64;
                    into = &mut into[n..];
                    continue;
                }
                self.buffer.resize(64 << 10, 0);
                let read = self.source.read(self.pos, &mut self.buffer, &self.stop);
                self.buffer.truncate(*read.as_ref().unwrap_or(&0));
                self.buffer_at = self.pos;
                read?;
                continue;
            }
            let n = held.len().min(into.len());
            into[..n].copy_from_slice(&held[..n]);
            self.pos += n as u64;
            into = &mut into[n..];
        }
        Ok(())
    }

    pub fn bytes(&mut self, n: u64) -> Read_<Vec<u8>> {
        if n > self.left() {
            return Err(Fault::End);
        }
        if n > MAX_PIECE as u64 {
            return bad("a piece of the file is too large to be real");
        }
        let mut out = vec![0; n as usize];
        self.fill(&mut out)?;
        Ok(out)
    }

    pub fn array<const N: usize>(&mut self) -> Read_<[u8; N]> {
        let mut out = [0; N];
        self.fill(&mut out)?;
        Ok(out)
    }

    pub fn u8(&mut self) -> Read_<u8> {
        Ok(self.array::<1>()?[0])
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn reader(bytes: &[u8]) -> Reader {
        Reader::new(
            Source::memory(Bytes::copy_from_slice(bytes)),
            Arc::default(),
        )
    }

    fn runtime() -> tokio::runtime::Runtime {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .unwrap()
    }

    // A made-up remote file whose byte at `i` is `i / BLOCK + i`, counting what's asked of it.
    fn served(len: u64, runtime: &tokio::runtime::Runtime) -> (Arc<Source>, Arc<Mutex<Vec<u64>>>) {
        let asked = Arc::new(Mutex::new(Vec::new()));
        let log = asked.clone();
        let fetch: Fetch = Box::new(move |from, to| {
            log.lock().unwrap().push(from / BLOCK);
            Box::pin(async move {
                Ok((from..to)
                    .map(|i| (i / BLOCK + i) as u8)
                    .collect::<Vec<_>>()
                    .into())
            })
        });
        (Source::remote(len, fetch, runtime.handle().clone()), asked)
    }

    #[test]
    fn reads_across_blocks_and_stops_at_the_end() {
        let runtime = runtime();
        let len = BLOCK * 3 + 10;
        let (source, asked) = served(len, &runtime);
        let mut reader = Reader::new(source, Arc::default());
        reader.seek(BLOCK - 3);
        let got = reader.bytes(6).unwrap();
        let want: Vec<u8> = (BLOCK - 3..BLOCK + 3)
            .map(|i| (i / BLOCK + i) as u8)
            .collect();
        assert_eq!(got, want);
        assert_eq!(*asked.lock().unwrap(), [0, 1], "nothing past what was read");
        reader.seek(len - 2);
        assert_eq!(reader.bytes(2).unwrap().len(), 2);
        assert_eq!(reader.bytes(1), Err(Fault::End));
        assert_eq!(reader.u8(), Err(Fault::End));
    }

    #[test]
    fn a_long_file_never_holds_more_than_its_window() {
        let runtime = runtime();
        let (source, _) = served(BLOCK * 100, &runtime);
        source.read_ahead(true);
        let mut reader = Reader::new(source.clone(), Arc::default());
        for block in 0..100 {
            reader.seek(block * BLOCK);
            assert_eq!(reader.u8().unwrap(), (block + block * BLOCK) as u8);
        }
        let Place::Remote(remote) = &source.place else {
            panic!("remote")
        };
        assert!(remote.lock().held.len() <= KEPT);
    }

    #[test]
    fn an_allowance_runs_out() {
        let runtime = runtime();
        let (source, asked) = served(BLOCK * 10, &runtime);
        source.allow(2 * BLOCK);
        let mut reader = Reader::new(source, Arc::default());
        assert!(reader.bytes(2 * BLOCK).is_ok());
        assert!(matches!(reader.u8(), Err(Fault::Bad(_))));
        assert_eq!(asked.lock().unwrap().len(), 2);
    }

    #[test]
    fn a_stopped_reader_lets_go_of_a_stalled_server() {
        let runtime = runtime();
        let fetch: Fetch = Box::new(|_, _| Box::pin(std::future::pending()));
        let stop = Arc::new(AtomicBool::new(false));
        let mut reader = Reader::new(
            Source::remote(100, fetch, runtime.handle().clone()),
            stop.clone(),
        );
        let waiting = std::thread::spawn(move || reader.u8());
        stop.store(true, Ordering::Relaxed);
        assert_eq!(waiting.join().unwrap(), Err(Fault::Stopped));
    }

    #[test]
    fn a_failed_block_says_why_and_can_be_tried_again() {
        let runtime = runtime();
        let calls = Arc::new(AtomicUsize::new(0));
        let counted = calls.clone();
        let fetch: Fetch = Box::new(move |from, to| {
            let first = counted.fetch_add(1, Ordering::Relaxed) == 0;
            Box::pin(async move {
                if first {
                    Err("no".into())
                } else {
                    Ok(vec![7; (to - from) as usize].into())
                }
            })
        });
        let mut reader = Reader::new(
            Source::remote(9, fetch, runtime.handle().clone()),
            Arc::default(),
        );
        assert_eq!(reader.u8(), Err(Fault::Bad("no".into())));
        assert_eq!(reader.u8(), Ok(7));
    }

    #[test]
    fn an_absurd_size_is_refused_before_any_memory_is_set_aside() {
        let mut reader = reader(&[0; 4]);
        assert_eq!(reader.bytes(u64::MAX), Err(Fault::End));
    }

    #[test]
    fn content_range_gives_the_length() {
        assert_eq!(total_of("bytes 0-1023/4096"), Some(4096));
        assert_eq!(total_of("bytes 0-1023/*"), None);
    }
}
