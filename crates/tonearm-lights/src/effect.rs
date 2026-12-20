use crate::{
    Frame, Light, Mode,
    protocol::{Command, Rgb, Snapshot},
};
use std::collections::VecDeque;

/// One command per lamp per step: about ten changes a second.
pub(crate) const STEP_MS: u64 = 100;
const PROBE_MS: u64 = 600;
const RETRY_MS: u64 = 15_000;

fn rgb(value: &str) -> Option<Rgb> {
    let code = value.strip_prefix('#')?;
    if code.len() != 6 || !code.is_ascii() {
        return None;
    }
    let v = u32::from_str_radix(code, 16).ok()?;
    let [_, r, g, b] = v.to_be_bytes();
    let max = r.max(g).max(b);
    if max < 16 {
        return None;
    }
    // Brightness is an independent ceiling, including for dark artwork.
    let scale = |x: u8| u8::try_from(u16::from(x) * 255 / u16::from(max)).unwrap_or(255);
    Some(Rgb {
        r: scale(r),
        g: scale(g),
        b: scale(b),
    })
}

#[derive(Default)]
struct Response {
    history: VecDeque<(u64, Frame)>,
    previous: Option<(u64, i64, u64)>,
    mean: Option<f32>,
    /// The track's recent quietest and loudest bass, for an adaptive range.
    range: Option<(f32, f32)>,
    /// The beat flash, decaying between light updates.
    flash: Option<f32>,
    level: Option<f32>,
}

impl Response {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    fn render(&mut self, now: u64, light: &Light, input: &Frame) -> Option<(Rgb, u8)> {
        if let Some((at, id, pos)) = self.previous
            && (id != input.track || pos.saturating_add(now - at).abs_diff(input.position_ms) > 900)
        {
            *self = Self::default();
        }
        self.previous = Some((now, input.track, input.position_ms));
        self.history.push_back((now, input.clone()));
        let mut current = None;
        while self
            .history
            .front()
            .is_some_and(|(t, _)| t + u64::from(light.delay_ms) <= now)
        {
            current = self.history.pop_front();
        }
        let (_, input) = current?;
        let color = input.color.as_deref().and_then(rgb).unwrap_or(Rgb {
            r: 255,
            g: 153,
            b: 80,
        });
        let mut fraction = 1.0;
        if light.mode == Mode::Reactive
            && let Some(levels) = input.levels
            && let Some(pulse) = levels.pulse
        {
            // Music: flash on each tracked beat and on strong kicks between
            // them, then fall away before the next.
            let loud = levels.loudness.clamp(0.0, 1.0);
            let hit = pulse.beat.max(0.3 * pulse.hit).clamp(0.0, 1.0);
            let flash = self.flash.get_or_insert(0.0);
            *flash = hit.max(*flash * 0.45);
            fraction = (0.08 + 0.12 * loud + 0.8 * *flash).clamp(0.0, 1.0);
        } else if light.mode == Mode::Reactive
            && let Some(levels) = input.levels
        {
            let bass = levels.bass.clamp(0.0, 1.0);
            let loud = levels.loudness.clamp(0.0, 1.0);
            // Levels map −60…0 dB, so most music sits in the top quarter.
            // Stretch the track's own recent range instead: extremes are taken
            // at once and relax over roughly ten seconds.
            let (low, high) = self.range.get_or_insert((bass, bass));
            *low = if bass < *low {
                bass
            } else {
                *low + (bass - *low) * 0.01
            };
            *high = if bass > *high {
                bass
            } else {
                *high + (bass - *high) * 0.01
            };
            let punch = ((bass - *low) / (*high - *low).max(0.05)).clamp(0.0, 1.0);
            let mean = self.mean.get_or_insert(punch);
            // Follow actual bass attacks. BPM alone doesn't give the beat phase.
            let beat = ((punch - *mean) * 3.0).clamp(0.0, 1.0);
            *mean += (punch - *mean) * 0.1;
            fraction = (0.06 + 0.14 * loud + 0.45 * punch + 0.45 * beat).clamp(0.0, 1.0);
        }
        let value = self.level.get_or_insert(fraction);
        let smooth = f32::from(light.smoothing) / 100.0;
        *value += (fraction - *value) * (1.0 - 0.93 * smooth);
        Some((
            color,
            (*value * f32::from(light.brightness)).round().max(1.0) as u8,
        ))
    }
}

/// A lamp is never touched until it has reported a usable original state.
/// One packet per tick, including acquisition, track changes and restoration.
#[derive(Default)]
pub(crate) struct Lamp {
    next: u64,
    attempts: u8,
    restore_failures: u8,
    original: Option<Snapshot>,
    last: Option<Snapshot>,
    source: String,
    effect: Response,
    pub error: Option<&'static str>,
}

impl Lamp {
    pub fn capture(&mut self, snapshot: Snapshot) {
        if self.attempts > 0 && self.original.is_none() {
            self.last = Some(snapshot);
            self.original = Some(snapshot);
            // A fast reply can release the probe interval. Still allow only
            // one command per step, including the status query.
            self.next = self.next.saturating_sub(PROBE_MS - STEP_MS);
            self.error = None;
            self.attempts = 0;
        }
    }

    pub fn label(&self, active: bool) -> &'static str {
        if self.error.is_some() {
            "unavailable"
        } else if !active {
            "restoring"
        } else if self.original.is_none() {
            "checking"
        } else {
            "syncing"
        }
    }

    pub fn finished(&self) -> bool {
        self.original.is_none()
    }

    pub fn drive(
        &mut self,
        now: u64,
        wanted: Option<(&Light, &Frame)>,
        send: impl FnOnce(Command) -> bool,
    ) {
        let before = self.last;
        if wanted.is_some() {
            self.restore_failures = 0;
        }
        if let Some(command) = self.tick(now, wanted) {
            if send(command) {
                self.error = None;
                self.restore_failures = 0;
            } else {
                // A failed send must not look like a delivered colour or
                // power change on subsequent ticks. Allow bounded retries on stop.
                self.error = Some("Couldn't send a LAN command.");
                if wanted.is_none() {
                    self.restore_failures += 1;
                }
                if self.restore_failures < 3 {
                    self.last = before;
                } else {
                    self.restore_failures = 0;
                }
            }
        }
    }

    pub fn tick(&mut self, now: u64, wanted: Option<(&Light, &Frame)>) -> Option<Command> {
        if now < self.next {
            return None;
        }
        self.next = now + STEP_MS;
        let Some((light, input)) = wanted else {
            self.effect = Response::default();
            return self.restore();
        };
        if self.source != light.target {
            self.source.clone_from(&light.target);
            self.effect = Response::default();
        }
        let desired = self.effect.render(now, light, input);
        let Some(last) = &mut self.last else {
            if self.attempts >= 3 {
                self.error =
                    Some("No status reply. Check LAN Control, the IP address and UDP 4002.");
                self.attempts = 0;
                self.next = now + RETRY_MS;
                return None;
            }
            self.attempts += 1;
            self.next = now + PROBE_MS;
            return Some(Command::Status);
        };
        let (color, brightness) = desired?;
        if last.on_off == 0 {
            last.on_off = 1;
            return Some(Command::Power(1));
        }
        if last.brightness > light.brightness {
            last.brightness = brightness;
            return Some(Command::Brightness(brightness));
        }
        if last.color != color || last.color_tem_in_kelvin != 0 {
            last.color = color;
            last.color_tem_in_kelvin = 0;
            return Some(Command::Color(color, 0));
        }
        if last.brightness.abs_diff(brightness) >= 2
            || (light.mode == Mode::Ambient && last.brightness != brightness)
        {
            last.brightness = brightness;
            return Some(Command::Brightness(brightness));
        }
        None
    }

    pub fn restore(&mut self) -> Option<Command> {
        let saved = self.original?;
        let last = self.last.as_mut()?;
        if last.color != saved.color || last.color_tem_in_kelvin != saved.color_tem_in_kelvin {
            last.color = saved.color;
            last.color_tem_in_kelvin = saved.color_tem_in_kelvin;
            return Some(Command::Color(saved.color, saved.color_tem_in_kelvin));
        }
        if saved.brightness > 0 && last.brightness != saved.brightness {
            last.brightness = saved.brightness;
            return Some(Command::Brightness(saved.brightness));
        }
        if last.on_off != saved.on_off {
            last.on_off = saved.on_off;
            return Some(Command::Power(saved.on_off));
        }
        self.original = None;
        self.last = None;
        None
    }
}
