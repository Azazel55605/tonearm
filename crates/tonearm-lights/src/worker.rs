use crate::{
    Activity, Found, Frames, Light, Mode, Shared,
    effect::Lamp,
    protocol::{Lan, Reply},
};
use std::{
    collections::BTreeMap,
    net::Ipv4Addr,
    sync::{
        PoisonError,
        mpsc::{self, Receiver, Sender},
    },
    thread,
    time::{Duration, Instant},
};

type ResultTx = Sender<Result<Vec<Found>, String>>;
pub(crate) enum Message {
    Scan(ResultTx),
    Frames(Frames),
    Changed,
    Stop,
}

#[derive(Debug)]
pub(crate) struct Worker {
    tx: Sender<Message>,
    thread: Option<thread::JoinHandle<()>>,
}

impl Worker {
    pub fn start(status: Shared) -> std::io::Result<Self> {
        let (tx, rx) = mpsc::channel();
        let thread = thread::Builder::new()
            .name("tonearm-lights".into())
            .spawn(move || drive(&status, &rx))?;
        Ok(Self {
            tx,
            thread: Some(thread),
        })
    }

    pub fn send(&self, msg: Message) -> Result<(), String> {
        self.tx
            .send(msg)
            .map_err(|_| "Lighting worker stopped.".into())
    }

    pub fn wake(&self) {
        let _ = self.send(Message::Changed);
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.send(Message::Stop);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

struct Scan {
    until: u64,
    repeat: bool,
    found: BTreeMap<Ipv4Addr, Found>,
    reply: ResultTx,
}

#[derive(Default)]
struct Network {
    lamps: BTreeMap<Ipv4Addr, Lamp>,
    scan: Option<Scan>,
}

impl Network {
    fn scan(&mut self, lan: &Lan, now: u64, reply: ResultTx) {
        if self.scan.is_some() {
            let _ = reply.send(Err("A lighting scan is already running.".into()));
        } else if !lan.scan() {
            let _ = reply.send(Err("Couldn't send the LAN discovery request.".into()));
        } else {
            self.scan = Some(Scan {
                until: now + 2200,
                repeat: true,
                found: BTreeMap::new(),
                reply,
            });
        }
    }

    fn receive(&mut self, lan: &Lan, now: u64) {
        lan.replies(|ip, reply| match reply {
            Reply::Found(found) => {
                if let Some(scan) = &mut self.scan
                    && scan.found.len() < 128
                {
                    scan.found.insert(ip, found);
                }
            }
            Reply::Status(snapshot) => {
                if let Some(lamp) = self.lamps.get_mut(&ip) {
                    lamp.capture(snapshot);
                }
            }
        });
        if let Some(scan) = &mut self.scan {
            if now >= scan.until {
                if let Some(done) = self.scan.take() {
                    let _ = done.reply.send(Ok(done.found.into_values().collect()));
                }
            } else if scan.repeat && now + 1200 >= scan.until {
                scan.repeat = false;
                lan.scan();
            }
        }
    }

    fn tick(
        &mut self,
        lan: &Lan,
        now: u64,
        lights: &[Light],
        frames: &Frames,
    ) -> BTreeMap<String, Activity> {
        self.receive(lan, now);
        let mut activity = BTreeMap::new();
        for light in lights {
            if light.mode != Mode::Off && frames.contains_key(&light.target) {
                self.lamps.entry(light.address).or_default();
            }
        }
        self.lamps.retain(|ip, lamp| {
            let wanted = lights
                .iter()
                .find(|l| l.address == *ip && l.mode != Mode::Off)
                .and_then(|l| Some((l, frames.get(&l.target)?)));
            lamp.drive(now, wanted, |command| lan.send(*ip, command));
            if wanted.is_none() && lamp.finished() {
                return false;
            }
            activity.insert(
                ip.to_string(),
                Activity {
                    state: match lamp.label(wanted.is_some()) {
                        "syncing"
                            if wanted.is_some_and(|(l, f)| {
                                l.mode == Mode::Reactive && f.levels.is_none()
                            }) =>
                        {
                            "ambient"
                        }
                        state => state,
                    },
                    error: lamp.error,
                },
            );
            true
        });
        activity
    }

    fn close(&mut self, lan: &Lan) {
        // Finish a bounded restore even if the player is exiting mid-transition.
        for _ in 0..3 {
            if self.lamps.is_empty() {
                break;
            }
            thread::sleep(Duration::from_millis(125));
            self.lamps.retain(|ip, lamp| {
                if let Some(command) = lamp.restore() {
                    lan.send(*ip, command);
                    true
                } else {
                    false
                }
            });
        }
    }
}

fn drive(shared: &Shared, rx: &Receiver<Message>) {
    let start = Instant::now();
    let mut lan: Option<Lan> = None;
    let mut network = Network::default();
    let mut frames = Frames::new();
    let mut last = 0;
    let mut retry = 0;
    loop {
        let wait = if lan.is_some() {
            Duration::from_millis(25)
        } else {
            Duration::from_secs(2)
        };
        let message = rx.recv_timeout(wait);
        let now = u64::try_from(start.elapsed().as_millis()).unwrap_or_default();
        let mut scan = None;
        match message {
            Ok(Message::Frames(current)) => {
                frames = current;
                last = now;
            }
            Ok(Message::Scan(reply)) => scan = Some(reply),
            Ok(Message::Stop) | Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Ok(Message::Changed) | Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
        if now > last + 2500 {
            frames.clear();
        }
        if lan.is_none() && (scan.is_some() || (!frames.is_empty() && now >= retry)) {
            match Lan::bind() {
                Ok(sock) => {
                    lan = Some(sock);
                    shared.lock().unwrap_or_else(PoisonError::into_inner).error = None;
                }
                Err(e) => {
                    let msg = format!(
                        "Can't listen on UDP 4002. Close other Govee LAN controllers on this host. {e}"
                    );
                    shared.lock().unwrap_or_else(PoisonError::into_inner).error = Some(msg.clone());
                    if let Some(tx) = scan {
                        let _ = tx.send(Err(msg));
                    }
                    retry = now + 10000;
                    continue;
                }
            }
        }
        if let Some(sock) = &lan {
            if let Some(tx) = scan {
                network.scan(sock, now, tx);
            }
            let lights = shared
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .lights
                .clone();
            let activity = network.tick(sock, now, &lights, &frames);
            shared
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .activity = activity;
            if network.scan.is_none() && network.lamps.is_empty() {
                lan = None;
            }
        }
    }
    if let Some(sock) = lan {
        network.close(&sock);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};
    use std::net::UdpSocket;

    #[test]
    fn simulated_lamp_tracks_music_and_restores_white_and_power() {
        let peer = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        peer.set_read_timeout(Some(Duration::from_secs(1))).unwrap();
        let lan = Lan::simulated(peer.local_addr().unwrap().port());
        let mut network = Network::default();
        let light = crate::tests::light(Ipv4Addr::LOCALHOST);
        let frames = Frames::from([(light.target.clone(), crate::tests::frame(0, 0.9))]);
        let receive = || {
            let mut buf = [0; 512];
            let (len, src) = peer.recv_from(&mut buf).unwrap();
            let packet: Value = serde_json::from_slice(&buf[..len]).unwrap();
            (packet["msg"].clone(), src)
        };
        network.tick(&lan, 0, std::slice::from_ref(&light), &frames);
        let (msg, local) = receive();
        assert_eq!(msg["cmd"], "devStatus");
        let reply = json!({"msg":{"cmd":"devStatus","data":{"onOff":0,"brightness":73,
            "color":{"r":0,"g":0,"b":0},"colorTemInKelvin":3200}}});
        peer.send_to(reply.to_string().as_bytes(), local).unwrap();
        let mut tick = |now, frames: &Frames| {
            network.tick(&lan, now, std::slice::from_ref(&light), frames);
            receive().0
        };
        assert_eq!(tick(600, &frames)["cmd"], "turn");
        assert_eq!(tick(725, &frames)["cmd"], "brightness");
        assert_eq!(tick(850, &frames)["cmd"], "colorwc");
        let ended = Frames::new();
        assert_eq!(tick(975, &ended)["data"]["colorTemInKelvin"], 3200);
        assert_eq!(tick(1100, &ended)["data"]["value"], 73);
        assert_eq!(tick(1225, &ended)["data"]["value"], 0);
        assert!(network.tick(&lan, 1350, &[], &ended).is_empty());
    }
}
