//! Remote audio costs a catalogue lookup and stream resolution per request.
//! Read a single response into the same bounded cache as file playback. A
//! seek outside the cache starts a fresh authenticated range at that offset.
use std::io::Read;
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::Duration;

use super::{
    CHUNK, Client, ClientError, Fetcher, RangeReader, Result, Shared, State, check, network,
};

pub enum ProviderStream {
    /// Finite, seekable audio and the provider's actual bitrate in kbps.
    Track(RangeReader, Option<u32>),
    /// A live station, with neither a byte count nor a seek position.
    Live(Box<dyn Read + Send>),
}

impl std::fmt::Debug for ProviderStream {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Live(_) => "Live",
            Self::Track(..) => "Track",
        })
    }
}

impl Client {
    /// Open a registered provider item, without exposing credentials to the app UI.
    ///
    /// # Errors
    /// The provider may be unavailable, unlinked or return an invalid stream.
    pub fn provider_stream(&self, id: i64) -> Result<ProviderStream> {
        self.allowed()?;
        let url = self.url(&format!("tracks/{id}/stream"));
        let mut req = self
            .agent
            .get(&url)
            .config()
            .timeout_per_read(Some(Duration::from_secs(75)))
            .build();
        if let Some(auth) = self.auth() {
            req = req.header("Authorization", auth);
        }
        let response = check(req.call().map_err(|e| network(&e))?)?;
        let headers = response.headers();
        let mime = headers.get("content-type").and_then(|v| v.to_str().ok());
        if matches!(mime, Some("audio/mpeg" | "audio/aac"))
            && headers.get("accept-ranges").is_some_and(|v| v == "none")
        {
            return Ok(ProviderStream::Live(Box::new(
                response.into_body().into_reader(),
            )));
        }
        let number = |key: &str| headers.get(key)?.to_str().ok()?.parse::<u64>().ok();
        let len = number("content-length").filter(|n| *n > 0 && i64::try_from(*n).is_ok());
        let bitrate = number("x-tonearm-bitrate").and_then(|n| u32::try_from(n).ok());
        let Some(len) = len.filter(|_| {
            response.status().as_u16() == 200
                && matches!(
                    mime,
                    Some("audio/mp4" | "audio/mpeg" | "audio/flac" | "audio/wav" | "audio/x-caf")
                )
        }) else {
            return Err(ClientError::Decode(
                "Invalid provider audio response.".into(),
            ));
        };
        let shared = Arc::new(Shared {
            state: Mutex::new(State::default()),
            changed: Condvar::new(),
        });
        let fetcher = Fetcher {
            recovery: None,
            offline: self.offline.clone(),
            version: None,
            observe: None,
            agent: self.agent.clone(),
            url,
            auth: self.auth(),
        };
        let cache = shared.clone();
        let body = response.into_body();
        std::thread::Builder::new()
            .name("tonearm-provider".into())
            .spawn(move || progressive(&cache, &fetcher, body, len))
            .map_err(|e| ClientError::Network(e.to_string()))?;
        Ok(ProviderStream::Track(
            RangeReader {
                shared,
                fetcher: None,
                bypass_fetch: None,
                len,
                pos: 0,
            },
            bitrate,
        ))
    }
}

fn progressive(shared: &Shared, fetcher: &Fetcher, body: ureq::Body, len: u64) {
    let count = len.div_ceil(CHUNK);
    let mut response = Some((0, body.into_reader()));
    loop {
        let target = {
            let mut state = shared.lock();
            loop {
                if state.closed {
                    return;
                }
                if let Some(index) = state.next_chunk(count) {
                    state.fetching = Some(index);
                    break index;
                }
                state = shared
                    .changed
                    .wait(state)
                    .unwrap_or_else(PoisonError::into_inner);
            }
        };
        let result = (|| {
            super::allowed(&fetcher.offline)?;
            let mut reader = match response.take() {
                Some((index, reader)) if index == target => reader,
                _ => fetcher.range(target * CHUNK, len - 1, len)?.0.into_reader(),
            };
            let bytes = Fetcher::read_piece(&mut reader, target, len)?;
            if target + 1 < count {
                response = Some((target + 1, reader));
            }
            Ok::<_, ClientError>(bytes)
        })();
        let mut state = shared.lock();
        state.fetching = None;
        if state.next_chunk(count) == Some(target) {
            match result {
                Ok(bytes) => state.store(target, bytes),
                Err(e) => state.error = Some((target, e.to_string())),
            }
        }
        shared.changed.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Seek, SeekFrom, Write};

    #[test]
    fn one_progressive_get_then_a_single_range_for_a_distant_seek() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let target = CHUNK * (super::super::AHEAD + 3);
        let len = target + 10;
        let (release, wait) = std::sync::mpsc::channel();
        let server = std::thread::spawn(move || {
            for seek in [false, true] {
                let mut conn = listener.accept().unwrap().0;
                let headers = BufReader::new(&conn)
                    .lines()
                    .map(Result::unwrap)
                    .take_while(|line| !line.is_empty())
                    .collect::<Vec<_>>()
                    .join("\n")
                    .to_lowercase();
                assert!(headers.contains("authorization: bearer test"));
                if seek {
                    assert!(headers.contains(&format!("range: bytes={target}-{}", len - 1)));
                    write!(conn,"HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {target}-{}/{len}\r\nContent-Length: 10\r\n\r\n0123456789",len-1).unwrap();
                } else {
                    assert!(!headers.contains("range:"));
                    write!(conn,"HTTP/1.1 200 OK\r\nContent-Type: audio/mp4\r\nContent-Length: {len}\r\n\r\n").unwrap();
                    let block = vec![42; usize::try_from(CHUNK).unwrap()];
                    conn.write_all(&block).unwrap();
                    conn.write_all(&block).unwrap();
                    wait.recv_timeout(Duration::from_secs(5)).unwrap();
                }
            }
        });
        let client = Client::new(&base).unwrap().with_token("test");
        let ProviderStream::Track(mut input, _) = client.provider_stream(1).unwrap() else {
            panic!("expected a track")
        };
        let mut data = vec![0; usize::try_from(CHUNK + 1).unwrap()];
        input.read_exact(&mut data).unwrap();
        assert!(data.iter().all(|n| *n == 42));
        input.seek(SeekFrom::End(-5)).unwrap();
        release.send(()).unwrap();
        data.clear();
        input.read_to_end(&mut data).unwrap();
        assert_eq!(data, b"56789");
        server.join().unwrap();
    }
}
