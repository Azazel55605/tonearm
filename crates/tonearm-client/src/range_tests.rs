use super::*;
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::time::Instant;

const LENGTH: u64 = 20 * CHUNK;

fn request(listener: &TcpListener, first: u64, count: u64, served: u64) -> TcpStream {
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut socket = loop {
        match listener.accept() {
            Ok((socket, _)) => break socket,
            Err(e) if e.kind() == io::ErrorKind::WouldBlock && Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(5));
            }
            Err(e) => panic!("missing range request for chunk {first}: {e}"),
        }
    };
    socket
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let start = first * CHUNK;
    let end = start + count * CHUNK - 1;
    let headers: Vec<_> = BufReader::new(&socket)
        .lines()
        .map(std::result::Result::unwrap)
        .take_while(|line| !line.is_empty())
        .collect();
    assert!(
        headers
            .iter()
            .any(|h| h.eq_ignore_ascii_case(&format!("range: bytes={start}-{end}")))
    );
    let size = served * CHUNK;
    let through = start + size - 1;
    write!(socket, "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {start}-{through}/{LENGTH}\r\nContent-Length: {size}\r\nConnection: close\r\n\r\n").unwrap();
    socket
}

#[test]
fn a_partial_batch_is_playable_and_a_distant_seek_bypasses_its_stalled_socket() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let url = format!("http://{}/track", listener.local_addr().unwrap());
    let server = std::thread::spawn(move || {
        let size = usize::try_from(CHUNK).unwrap();
        request(&listener, 0, 1, 1)
            .write_all(&vec![0; size])
            .unwrap();
        // Keep the remaining seven pieces pending while the reader seeks.
        let mut stalled = request(&listener, 1, REQUEST_CHUNKS, REQUEST_CHUNKS);
        stalled.write_all(&vec![1; size]).unwrap();
        for i in [12, 13] {
            request(&listener, i, 1, 1)
                .write_all(&vec![u8::try_from(i).unwrap(); size])
                .unwrap();
        }
    });
    let mut reader = RangeReader::open(agent(true), url, None).unwrap();
    let (state, _) = reader
        .shared
        .changed
        .wait_timeout_while(reader.shared.lock(), Duration::from_secs(4), |s| {
            s.fetching != Some(2)
        })
        .unwrap();
    assert_eq!(
        state.fetching,
        Some(2),
        "the worker should be reading the second piece"
    );
    drop(state);
    assert_eq!(reader.buffered_ahead(), CHUNK * 2);
    let mut byte = [0];
    for (index, expected) in [(1, 1), (12, 12)] {
        reader.seek(SeekFrom::Start(index * CHUNK + 27)).unwrap();
        reader.read_exact(&mut byte).unwrap();
        assert_eq!(byte, [expected]);
    }
    // The following sequential read crosses a chunk boundary while the old socket is still stalled.
    let mut rest = vec![0; usize::try_from(CHUNK).unwrap() - 28];
    reader.read_exact(&mut rest).unwrap();
    assert!(rest.iter().all(|b| *b == 12));
    reader.read_exact(&mut byte).unwrap();
    assert_eq!(byte, [13]);
    drop(reader);
    server.join().unwrap();
}

#[test]
fn capped_responses_resume_at_the_next_byte() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let url = format!("http://{}/track", listener.local_addr().unwrap());
    let size = usize::try_from(CHUNK).unwrap();
    let server = std::thread::spawn(move || {
        for i in 0..3 {
            let count = if i == 0 { 1 } else { REQUEST_CHUNKS };
            request(&listener, i, count, 1)
                .write_all(&vec![u8::try_from(i).unwrap(); size])
                .unwrap();
        }
    });
    let mut reader = RangeReader::open(agent(true), url, None).unwrap();
    let mut bytes = vec![0; size];
    for i in 0..3 {
        reader.read_exact(&mut bytes).unwrap();
        assert!(bytes.iter().all(|b| *b == i));
    }
    drop(reader);
    server.join().unwrap();
}

#[test]
fn a_full_window_refills_in_batches_and_old_chunks_are_evicted() {
    let mut state = State::default();
    let count = AHEAD * 2;
    for index in 0..AHEAD {
        state.store(index, vec![1]);
    }
    state.want = 1;
    assert_eq!(state.next_request(count), None);
    state.want = REQUEST_CHUNKS;
    assert_eq!(state.next_request(count), Some(AHEAD));
    state.store(AHEAD, vec![2]);
    assert_eq!(
        state.chunks.first_key_value().unwrap().0,
        &(REQUEST_CHUNKS - 2)
    );
}
