//! Resolve first, then apply under the scene lock. Remote commands keep the
//! observed session and revision, including when restoring receiver volume.
use super::{
    AppState, Scene,
    patch::{self, Change, Effects},
    route::{self, Plan, Port},
    store::{self, Endpoint},
};
use crate::{
    casting_system::{self, Focus},
    connect::sessions,
};
use serde::Serialize;
use serde_json::{Value, json};
use tauri::{AppHandle, Emitter, Manager};
use tonearm_cast::{Command, Snapshot, State, connect::Queue};
use tonearm_core::{
    ambient::Preset,
    scenes::{Ambient, Transport},
};

#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Preview {
    pub ready: bool,
    pub destination: Option<String>,
    pub issues: Vec<Value>,
    pub warnings: Vec<String>,
    pub playing: bool,
    pub remote: bool,
}

impl Preview {
    pub(super) fn issue(&mut self, component: &str, message: &str) {
        self.issues
            .push(json!({"component":component,"message":message}));
    }
    pub(super) fn error(&self) -> String {
        self.issues
            .iter()
            .filter_map(|v| v["message"].as_str())
            .collect::<Vec<_>>()
            .join(" ")
    }
}

fn present(snapshot: &Snapshot, scene: &Scene, p: &mut Preview) {
    p.playing = snapshot.state == State::Playing;
    if scene.transport == Some(Transport::Play)
        && snapshot.queue.is_empty()
        && !matches!(scene.ambient, Some(Ambient::Source { .. }))
    {
        p.issue("transport", "Choose some music first.");
    }
    if matches!(scene.ambient, Some(Ambient::Source { .. })) && !snapshot.queue.is_empty() {
        let message = if p.remote {
            "This replaces the receiver queue. Restore pauses the soundscape but cannot recover the shared queue."
        } else {
            "This replaces the queue. Restore brings the previous queue back paused if it has not been edited."
        };
        p.warnings.push(message.into());
    }
}

fn check_local(s: &AppState, scene: &Scene, p: &mut Preview, plan: &Plan) {
    let snap = s.connect.snapshot();
    present(&snap, scene, p);
    let output = plan
        .output
        .as_ref()
        .map_or_else(|| route::selected(s), |o| o.id.clone());
    if output == crate::playback::SILENT {
        p.issue("target", "Select an audible output first.");
    }
    if let Some(id) = &scene.eq
        && id != "off"
        && s.playback().sound().preset(id).is_none()
    {
        p.issue(
            "eq",
            "This EQ preset is missing on this device. Choose or import a preset.",
        );
    }
    if scene.lighting.is_some() && !patch::has_lights(s, &output) {
        p.issue("lighting", "Assign a local light to this output first.");
    }
    if matches!(scene.ambient, Some(Ambient::Overlay { .. })) {
        p.warnings.push("The overlay mixes with local PCM music and waits while paused. It changes bit-perfect playback.".into());
    }
    if scene.volume.is_some() || scene.ceiling.is_some() {
        p.warnings.push(
            "This sets Tonearm's PCM gain. Hardware and system volume stay unchanged.".into(),
        );
    }
    if s.connect.passthrough()
        && !matches!(scene.ambient, Some(Ambient::Source { .. }))
        && (scene.volume.is_some_and(|v| v < 100)
            || scene.ceiling.is_some_and(|v| v < 100)
            || scene.eq.is_some()
            || scene.crossfeed.is_some()
            || matches!(scene.ambient, Some(Ambient::Overlay { .. })))
    {
        p.issue(
            "format",
            "Switch from DSD or DoP to PCM before applying gain or effects.",
        );
    }
}

pub async fn check(
    app: &AppHandle,
    scene: &Scene,
    mapping: Option<Endpoint>,
) -> (Preview, Option<Plan>) {
    let mut p = Preview::default();
    if let Err(e) = scene.validate() {
        p.issue("settings", &e);
        return (p, None);
    }
    let s = app.state::<AppState>();
    let plan = match route::plan(app, scene, mapping).await {
        Ok(plan) => plan,
        Err(e) => {
            p.issue("target", &e);
            return (p, None);
        }
    };
    p.destination = Some(plan.name.clone());
    p.warnings.clone_from(&plan.warnings);
    if s.connect.mirroring() || s.sendspin.enabled() {
        p.issue(
            "target",
            "Leave follower or Sendspin receiver mode before running a scene.",
        );
    }
    if (plan.remote.is_some() || plan.room.is_some())
        && (scene.eq.is_some()
            || scene.crossfeed.is_some()
            || scene.normalization.is_some()
            || scene.crossfade.is_some()
            || scene.lighting.is_some())
    {
        p.issue(
            "settings",
            "Leave sound and lighting unchanged. The owner manages them on this destination.",
        );
    }
    if plan.room.is_some() {
        p.remote = true;
        p.warnings.push(
            "Controls follow the room leader. Its volume does not set each follower's volume."
                .into(),
        );
        if scene.ambient.is_some() {
            p.issue(
                "ambient",
                "Rooms synchronize server library music. Choose a single output for ambient sound.",
            );
        }
    }
    if let Some((_, snap)) = &plan.remote {
        p.remote = true;
        present(snap, scene, &mut p);
        if scene.volume.is_some() || scene.ceiling.is_some() {
            if snap.volume.is_none() {
                p.issue(
                    "volume",
                    "This receiver does not report an adjustable volume.",
                );
            }
            if scene.ceiling.is_some() {
                p.warnings.push("The ceiling limits controls from this app. Other controllers and hardware keep their own controls.".into());
            }
        }
        match &scene.ambient {
            _ if plan.room.is_some() => {}
            Some(Ambient::Source { .. }) if !matches!(plan.focus, Some(Focus::Direct { .. })) => {
                if !matches!(route::ambient_available(app).await, Ok(true)) {
                    p.issue(
                        "ambient",
                        "Enable Ambient sounds on the server to start a soundscape here.",
                    );
                }
            }
            Some(Ambient::Source { .. }) | None => {}
            _ => p.issue(
                "ambient",
                "Mixing ambient sound underneath music requires local playback.",
            ),
        }
    } else {
        check_local(&s, scene, &mut p, &plan);
    }
    p.ready = p.issues.is_empty();
    (p, Some(plan))
}

#[derive(Default)]
pub struct Active {
    pub id: String,
    pub owner: String,
    pub ceiling: Option<u8>,
    pub(super) effects: Effects,
    gain: Option<crate::volume::Volume>,
    output: Option<Change<Port>>,
    focus: Option<Change<Option<Focus>>>,
    remote_gain: Option<Change<u8>>,
    session: Option<String>,
    source: Option<Snapshot>,
    previous: Option<Queue>,
}

pub async fn busy(s: &AppState) -> Result<bool, String> {
    if s.connect.snapshot().state == State::Playing || s.connect.mirroring() || s.sendspin.enabled()
    {
        return Ok(true);
    }
    if let Some(f) = s.cast_system.focus() {
        let (r, _) = casting_system::remote_for(s, &f).await?;
        return Ok(r.request(None).await?.state == State::Playing);
    }
    Ok(false)
}

fn busy_error() -> String {
    "Skipped the scene because playback is active.".into()
}

fn local_ambient(s: &AppState, scene: &Scene) -> Result<i64, String> {
    let Some(Ambient::Source { mix }) = &scene.ambient else {
        return Err("Choose an ambient sound.".into());
    };
    let preset = Preset {
        name: scene.name.clone(),
        mix: (**mix).clone(),
    }
    .checked()?;
    s.device
        .remember_ambient(&preset)
        .map_err(|e| e.to_string())
}

async fn focus(app: &AppHandle, to: Option<Focus>, snap: Option<Snapshot>) -> Result<(), String> {
    casting_system::cast_focus(app.clone(), to.clone(), snap).await?;
    let _ = app.emit("scene-focus", to);
    Ok(())
}

pub(super) struct RouteBack {
    focus: Change<Option<Focus>>,
    output: Option<Change<Port>>,
}

impl Active {
    // Metadata and the receiver's address can change on rediscovery.
    pub fn receiver_ceiling(&self, focus: &Focus) -> Option<u8> {
        let applied = self.focus.as_ref()?.applied.as_ref()?;
        let same = match (applied, focus) {
            (Focus::Connect { id: a, .. }, Focus::Connect { id: b, .. }) => a == b,
            (Focus::Shared { id: a, device: x }, Focus::Shared { id: b, device: y }) => {
                a == b && x.id == y.id
            }
            (Focus::Direct { device: x }, Focus::Direct { device: y }) => x.id == y.id,
            _ => false,
        };
        self.ceiling.filter(|_| same)
    }

    pub fn keep_route(&mut self, s: &AppState, plan: &Plan) -> Option<RouteBack> {
        let c = self.focus.as_mut()?;
        if c.applied != plan.focus || c.applied != s.cast_system.focus() {
            return None;
        }
        let focus = c.clone();
        c.before.clone_from(&c.applied);
        let output = if self.output.as_ref().is_some_and(|p| {
            p.applied.id == route::selected(s)
                && plan.output.as_ref().is_none_or(|o| o.id == p.applied.id)
        }) {
            self.output.take()
        } else {
            None
        };
        Some(RouteBack { focus, output })
    }
    pub fn inherit(&mut self, prior: RouteBack) {
        if let Some(now) = &mut self.focus
            && now.before == prior.focus.applied
            && now.before == now.applied
        {
            now.before = prior.focus.before;
            if self.output.is_none() {
                self.output = prior.output;
            }
        }
    }

    pub async fn run(
        app: &AppHandle,
        owner: &str,
        scene: &Scene,
        plan: Plan,
        automatic: bool,
        version: u64,
    ) -> Result<Self, String> {
        let s = app.state::<AppState>();
        let from = s.cast_system.focus();
        let initial = s.connect.snapshot();
        if automatic
            && (busy(&s).await?
                || plan
                    .remote
                    .as_ref()
                    .is_some_and(|(_, snap)| snap.state == State::Playing))
        {
            return Err(busy_error());
        }
        let source = if matches!(scene.ambient, Some(Ambient::Source { .. })) {
            if matches!(plan.focus, None | Some(Focus::Direct { .. })) {
                let sc = scene.clone();
                Some(crate::blocking(app.clone(), move |s| local_ambient(s, &sc)).await?)
            } else {
                Some(route::ambient_id(app, scene).await?)
            }
        } else {
            None
        };
        super::verify(app, owner, version).await?;
        let now = s.connect.snapshot();
        if store::account(&s) != owner
            || from != s.cast_system.focus()
            || !route::same_queue(&initial, &now)
            || initial.state != now.state
        {
            return Err("Playback changed. Try the scene again.".into());
        }
        let mut active = Self {
            id: scene.id.clone(),
            owner: owner.into(),
            ceiling: scene.ceiling,
            ..Self::default()
        };
        if let Err(error) = active.apply(app, scene, plan, source, automatic).await {
            let warnings = active.undo(app).await;
            return Err(format!("{error} {}", warnings.join(" ")).trim().to_owned());
        }
        Ok(active)
    }

    async fn apply_remote(
        &mut self,
        s: &AppState,
        scene: &Scene,
        f: &Focus,
        receiver: (&casting_system::Remote, Snapshot),
        room: Option<&str>,
        source: Option<i64>,
    ) -> Result<(), String> {
        let (remote, mut snap) = receiver;
        self.session = Some(snap.session_id.clone());
        s.cast_system.ceiling(f, scene.ceiling)?;
        if let Some(level) = snap.volume
            && (scene.volume.is_some() || scene.ceiling.is_some())
        {
            let set = scene
                .volume
                .unwrap_or(level)
                .min(scene.ceiling.unwrap_or(100));
            if level != set {
                snap = remote
                    .request(Some(casting_system::guarded(
                        Command::Volume { level: set },
                        &snap,
                    )))
                    .await?;
                self.remote_gain = Some(Change {
                    before: level,
                    applied: snap.volume.unwrap_or(set),
                });
                if scene
                    .ceiling
                    .is_some_and(|c| snap.volume.is_none_or(|v| v > c))
                {
                    return Err("The receiver did not confirm the requested ceiling.".into());
                }
            }
        }
        let command = source
            .map(|id| Command::Load {
                ids: vec![id],
                index: 0,
            })
            .or_else(|| {
                scene.transport.map(|action| match action {
                    Transport::Play => Command::Play,
                    Transport::Pause => Command::Pause,
                })
            });
        if let Some(command) = command {
            if s.cast_system.focus().as_ref() != Some(f) {
                return Err("The receiver changed.".into());
            }
            if let Some(id) = room {
                route::room_transport(s, id, &snap, matches!(command, Command::Play)).await?;
            } else {
                let mut control = casting_system::guarded(command, &snap);
                control.pause_history = s.history.paused();
                let next = remote.request(Some(control)).await?;
                if source.is_some() {
                    self.session = Some(next.session_id.clone());
                    self.source = Some(next);
                }
            }
        }
        if s.connect.snapshot().state == State::Playing {
            s.playback().send(tonearm_engine::Command::Pause);
        }
        Ok(())
    }

    async fn apply(
        &mut self,
        app: &AppHandle,
        scene: &Scene,
        plan: Plan,
        source: Option<i64>,
        automatic: bool,
    ) -> Result<(), String> {
        let s = app.state::<AppState>();
        let before = s.cast_system.focus();
        if before != plan.focus {
            focus(
                app,
                plan.focus.clone(),
                plan.remote.as_ref().map(|(_, snap)| snap.clone()),
            )
            .await?;
        }
        self.focus = Some(Change {
            before,
            applied: plan.focus.clone(),
        });
        if let (Some(f), Some((remote, observed))) = (plan.focus, plan.remote) {
            let snap = remote.request(None).await?;
            if !route::same_queue(&observed, &snap)
                || snap.state != observed.state
                || observed.volume != snap.volume
            {
                return Err("The receiver changed. Review the scene again.".into());
            }
            if automatic
                && (snap.state == State::Playing || s.connect.snapshot().state == State::Playing)
            {
                return Err(busy_error());
            }
            self.apply_remote(&s, scene, &f, (&remote, snap), plan.room.as_deref(), source)
                .await?;
        } else {
            if scene.volume.is_some() || scene.ceiling.is_some() {
                self.gain = Some(s.volume.scene(app, &s, scene.volume, scene.ceiling));
            }
            if let Some(port) = plan.output
                && route::selected(&s) != port.id
            {
                let old = route::selected(&s);
                let before = route::ports(&s)
                    .into_iter()
                    .find(|p| p.id == old)
                    .unwrap_or(Port {
                        id: old.clone(),
                        name: old.clone(),
                        key: None,
                        trigger: false,
                        direct: false,
                    });
                route::switch(app, &s, &old, &port)?;
                self.output = Some(Change {
                    before,
                    applied: port,
                });
            }
            self.effects.local(&s, scene);
            let _ = app.emit("sound-changed", ());
            let current = s.connect.snapshot();
            if automatic && current.state == State::Playing {
                return Err(busy_error());
            }
            if let Some(id) = source {
                let next = Queue::from_snapshot(&Snapshot {
                    queue: vec![id],
                    ..Snapshot::default()
                });
                sessions::scene_queue(app.clone(), &current, next, true).await?;
                self.previous = Some(Queue::from_snapshot(&current));
                self.source = Some(s.connect.snapshot());
            } else if let (Some(room), Some(action)) = (&plan.room, scene.transport) {
                route::room_transport(&s, room, &current, action == Transport::Play).await?;
            } else if let Some(action) = scene.transport {
                crate::player_command(
                    s.clone(),
                    match action {
                        Transport::Play => "play",
                        Transport::Pause => "pause",
                    }
                    .into(),
                )?;
            }
        }
        if let Some(timer) = scene.timer {
            self.effects.timer(app, &s, timer);
        }
        Ok(())
    }

    async fn restore_receiver(&self, s: &AppState, f: &Focus) -> Result<(), String> {
        s.cast_system.ceiling(f, None)?;
        if self.remote_gain.is_none() && self.source.is_none() {
            return Ok(());
        }
        let (remote, _) = casting_system::remote_for(s, f).await?;
        let mut snap = remote.request(None).await?;
        if self.session.as_ref() != Some(&snap.session_id) {
            return Err("The receiver session changed. Its settings were left alone.".into());
        }
        if self
            .source
            .as_ref()
            .is_some_and(|src| route::same_queue(src, &snap))
            && snap.state == State::Playing
        {
            snap = remote
                .request(Some(casting_system::guarded(Command::Pause, &snap)))
                .await?;
        }
        if let Some(c) = &self.remote_gain
            && snap.volume == Some(c.applied)
        {
            remote
                .request(Some(casting_system::guarded(
                    Command::Volume { level: c.before },
                    &snap,
                )))
                .await?;
        }
        Ok(())
    }

    pub async fn undo(self, app: &AppHandle) -> Vec<String> {
        let s = app.state::<AppState>();
        let mut warnings = Vec::new();
        let same = self
            .focus
            .as_ref()
            .is_some_and(|f| s.cast_system.focus() == f.applied);
        if same
            && let Some(f) = s.cast_system.focus()
            && let Err(e) = self.restore_receiver(&s, &f).await
        {
            warnings.push(e);
        }
        if let (Some(q), Some(src)) = (self.previous, self.source) {
            let current = s.connect.snapshot();
            if same && route::same_queue(&src, &current) && current.queue == src.queue {
                if let Err(e) = sessions::scene_queue(app.clone(), &current, q, false).await {
                    if route::same_queue(&src, &s.connect.snapshot()) {
                        s.playback().send(tonearm_engine::Command::Pause);
                    }
                    warnings.push(e);
                }
            } else {
                warnings.push("The queue changed and was left alone.".into());
            }
        }
        if same
            && let Some(c) = self.output
            && route::selected(&s) == c.applied.id
        {
            let list = route::ports(&s);
            if let Some(key) = c.before.key
                && let Ok(previous) = route::resolve(&list, &key)
            {
                if let Err(e) = route::switch(app, &s, &c.applied.id, previous) {
                    warnings.push(e);
                }
            } else {
                warnings.push(
                    "The previous output is unavailable. The current output was kept.".into(),
                );
            }
        }
        if let Some(change) = self.focus
            && change.applied != change.before
            && s.cast_system.focus() == change.applied
            && let Err(e) = focus(app, change.before, None).await
        {
            warnings.push(e);
        }
        self.effects.restore(app, &s, same);
        let _ = app.emit("sound-changed", ());
        if let Some(old) = self.gain {
            s.volume.restore(app, &s, old);
        }
        warnings
    }
}

#[cfg(test)]
mod tests {
    use super::super::store::{Binding, Setup};
    use super::*;
    use crate::playback::PlayerEvent;
    #[test]
    fn reattaching_a_renamed_player_keeps_only_its_own_ceiling() {
        let player = |id: &str, name: &str| Focus::Connect {
            id: id.into(),
            device: tonearm_cast::connect::Choice {
                id: id.into(),
                name: name.into(),
            },
        };
        let scene = Active {
            ceiling: Some(30),
            focus: Some(Change {
                before: None,
                applied: Some(player("one", "Room")),
            }),
            ..Active::default()
        };
        assert_eq!(scene.receiver_ceiling(&player("one", "Kitchen")), Some(30));
        assert_eq!(scene.receiver_ceiling(&player("two", "Room")), None);
    }

    #[tokio::test]
    async fn standalone_scene_persists_privately_and_opens_a_real_device_soundscape() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("output.txt"), crate::playback::SILENT).unwrap();
        let s = crate::build_state(dir.path().into(), dir.path(), || None).unwrap();
        let recipe: Scene =
            serde_json::from_value(json!({"id":"evening","name":"Rainfall","target":"local",
            "ambient":{"mode":"source","mix":{"rain":42,"minutes":45}},"volume":20}))
            .unwrap();
        let owner = store::account(&s);
        assert_eq!(owner, "device");
        store::update(&s, &owner, |lib| {
            lib.edit(0, vec![recipe.clone()], false)?;
            lib.configure(
                "evening",
                1,
                Setup {
                    shortcut: true,
                    ..Setup::default()
                },
            )
        })
        .unwrap();
        let disk = store::read(&s, &owner).unwrap();
        assert!(!disk.pending);
        assert!(store::read(&s, "different-account").is_err());
        assert_eq!(disk.find("evening").unwrap(), &recipe);
        let Binding { token, .. } = &disk.bindings["evening"];
        assert_eq!(token.as_ref().unwrap().len(), 32);
        let id = local_ambient(&s, &recipe).unwrap();
        assert!(tonearm_core::ambient::is_local(id));
        let meta = s.track_metadata(id).unwrap();
        assert_eq!(meta["title"], "Rainfall");
        let track: crate::playback::QueueTrack = serde_json::from_value(meta).unwrap();
        assert_eq!(crate::openers(&s, vec![track]).unwrap().len(), 1);
        assert_eq!(s.device.ambient_preset(id).unwrap().mix.minutes, 45);
        assert!(!busy(&s).await.unwrap());
        crate::connect::engine_event(None, &s, &PlayerEvent::State { state: "playing" });
        assert!(busy(&s).await.unwrap());
        crate::connect::engine_event(None, &s, &PlayerEvent::State { state: "paused" });
        assert!(!busy(&s).await.unwrap());
    }
}
