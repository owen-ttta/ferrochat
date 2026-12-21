//! Voice chat: microphone capture -> 16 kHz mono PCM frames -> server,
//! and a jitter-buffered mixer that plays everyone else back.

use crate::net::NetSender;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, Sample, SizedSample};
use ferrochat::protocol::{UserId, VOICE_FRAME, VOICE_RATE};
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const PREBUFFER: usize = VOICE_FRAME * 3; // 60 ms before a speaker starts playing
const MAX_QUEUE: usize = VOICE_RATE as usize * 3 / 10; // keep latency under ~300 ms
pub const DEFAULT_VAD_THRESHOLD: f32 = 0.012;
const VAD_HANGOVER_FRAMES: u32 = 20; // keep sending 400 ms after speech stops

pub fn list_input_devices() -> Vec<String> {
    let host = cpal::default_host();
    let Ok(devs) = host.input_devices() else { return vec![] };
    let mut names: Vec<String> = devs.filter_map(|d| d.name().ok()).collect();
    names.sort();
    names.dedup();
    names
}

pub fn list_output_devices() -> Vec<String> {
    let host = cpal::default_host();
    let Ok(devs) = host.output_devices() else { return vec![] };
    let mut names: Vec<String> = devs.filter_map(|d| d.name().ok()).collect();
    names.sort();
    names.dedup();
    names
}

#[derive(Default)]
struct Track {
    q: VecDeque<f32>,
    primed: bool,
}

#[derive(Default)]
struct MixInner {
    tracks: HashMap<UserId, Track>,
    last_heard: HashMap<UserId, Instant>,
}

/// Receives remote voice frames (from the network thread) and mixes them for playback.
pub struct Mixer {
    inner: Mutex<MixInner>,
    pub deafened: AtomicBool,
    pub active: AtomicBool,
    pub output_gain: AtomicU32,
}

impl Default for Mixer {
    fn default() -> Self {
        Self {
            inner: Mutex::new(MixInner::default()),
            deafened: AtomicBool::new(false),
            active: AtomicBool::new(false),
            output_gain: AtomicU32::new(1.0_f32.to_bits()),
        }
    }
}

impl Mixer {
    pub fn set_output_gain(&self, gain: f32) {
        self.output_gain.store(gain.clamp(0.0, 2.0).to_bits(), Ordering::Relaxed);
    }

    pub fn output_gain(&self) -> f32 {
        f32::from_bits(self.output_gain.load(Ordering::Relaxed))
    }

    pub fn push(&self, uid: UserId, pcm: &[u8]) {
        if !self.active.load(Ordering::Relaxed) || self.deafened.load(Ordering::Relaxed) {
            return;
        }
        let mut inner = self.inner.lock().unwrap();
        let mut energy = 0.0f32;
        let track = inner.tracks.entry(uid).or_default();
        for c in pcm.as_chunks::<2>().0 {
            let s = i16::from_le_bytes([c[0], c[1]]) as f32 / 32768.0;
            energy += s * s;
            track.q.push_back(s);
        }
        if track.q.len() > MAX_QUEUE {
            let excess = track.q.len() - MAX_QUEUE;
            track.q.drain(..excess);
        }
        if track.q.len() >= PREBUFFER {
            track.primed = true;
        }
        let rms = (energy / (pcm.len() / 2).max(1) as f32).sqrt();
        if rms > DEFAULT_VAD_THRESHOLD {
            inner.last_heard.insert(uid, Instant::now());
        }
    }

    pub fn is_speaking(&self, uid: UserId) -> bool {
        self.inner.lock().unwrap().last_heard.get(&uid).is_some_and(|t| t.elapsed() < Duration::from_millis(350))
    }

    pub fn clear(&self) {
        let mut i = self.inner.lock().unwrap();
        i.tracks.clear();
        i.last_heard.clear();
    }

    fn next_sample(inner: &mut MixInner, gain: f32) -> f32 {
        let mut sum = 0.0;
        for t in inner.tracks.values_mut() {
            if !t.primed {
                continue;
            }
            match t.q.pop_front() {
                Some(s) => sum += s,
                None => t.primed = false,
            }
        }
        (sum * gain).clamp(-1.0, 1.0)
    }
}

/// Shared capture flags, readable by the UI.
pub struct CaptureCtl {
    pub muted: AtomicBool,
    /// mic level (f32 bits), for the "speaking" ring around your own avatar
    pub level: AtomicU32,
    pub sending: AtomicBool,
    pub input_gain: AtomicU32,
    pub vad_threshold: AtomicU32,
    pub push_to_talk: AtomicBool,
    pub ptt_pressed: AtomicBool,
}

impl Default for CaptureCtl {
    fn default() -> Self {
        Self {
            muted: AtomicBool::new(false),
            level: AtomicU32::new(0.0_f32.to_bits()),
            sending: AtomicBool::new(false),
            input_gain: AtomicU32::new(1.0_f32.to_bits()),
            vad_threshold: AtomicU32::new(DEFAULT_VAD_THRESHOLD.to_bits()),
            push_to_talk: AtomicBool::new(false),
            ptt_pressed: AtomicBool::new(false),
        }
    }
}

impl CaptureCtl {
    pub fn level(&self) -> f32 {
        f32::from_bits(self.level.load(Ordering::Relaxed))
    }
    pub fn set_input_gain(&self, g: f32) {
        self.input_gain.store(g.clamp(0.0, 2.0).to_bits(), Ordering::Relaxed);
    }
    pub fn set_vad_threshold(&self, t: f32) {
        self.vad_threshold.store(t.clamp(0.001, 0.1).to_bits(), Ordering::Relaxed);
    }
}

pub struct VoiceEngine {
    _input: Option<cpal::Stream>,
    _output: Option<cpal::Stream>,
    pub ctl: Arc<CaptureCtl>,
    pub warning: Option<String>,
}

impl VoiceEngine {
    pub fn start(net: NetSender, mixer: Arc<Mixer>, input_device: Option<&str>, output_device: Option<&str>) -> Self {
        let host = cpal::default_host();
        let ctl = Arc::new(CaptureCtl::default());
        let mut warnings = vec![];
        mixer.clear();
        mixer.active.store(true, Ordering::Relaxed);

        let out_dev = output_device
            .filter(|s| !s.is_empty())
            .and_then(|name| host.output_devices().ok()?.find(|d| d.name().ok().as_deref() == Some(name)))
            .or_else(|| host.default_output_device());

        let output = match out_dev {
            Some(dev) => match build_output(&dev, mixer.clone()) {
                Ok(s) => Some(s),
                Err(e) => {
                    warnings.push(format!("speaker: {e}"));
                    None
                }
            },
            None => {
                warnings.push("no output device".into());
                None
            }
        };

        let in_dev = input_device
            .filter(|s| !s.is_empty())
            .and_then(|name| host.input_devices().ok()?.find(|d| d.name().ok().as_deref() == Some(name)))
            .or_else(|| host.default_input_device());

        let input = match in_dev {
            Some(dev) => match build_input(&dev, net, ctl.clone()) {
                Ok(s) => Some(s),
                Err(e) => {
                    warnings.push(format!("microphone: {e}"));
                    None
                }
            },
            None => {
                warnings.push("no microphone found".into());
                None
            }
        };
        Self {
            _input: input,
            _output: output,
            ctl,
            warning: if warnings.is_empty() { None } else { Some(warnings.join("; ")) },
        }
    }
}

fn build_output(dev: &cpal::Device, mixer: Arc<Mixer>) -> anyhow::Result<cpal::Stream> {
    let cfg = dev.default_output_config()?;
    let fmt = cfg.sample_format();
    let config: cpal::StreamConfig = cfg.into();
    let s = match fmt {
        cpal::SampleFormat::F32 => output_stream::<f32>(dev, &config, mixer)?,
        cpal::SampleFormat::I16 => output_stream::<i16>(dev, &config, mixer)?,
        cpal::SampleFormat::U16 => output_stream::<u16>(dev, &config, mixer)?,
        cpal::SampleFormat::I32 => output_stream::<i32>(dev, &config, mixer)?,
        f => anyhow::bail!("unsupported sample format {f:?}"),
    };
    s.play()?;
    Ok(s)
}

fn output_stream<T>(dev: &cpal::Device, config: &cpal::StreamConfig, mixer: Arc<Mixer>) -> anyhow::Result<cpal::Stream>
where
    T: SizedSample + FromSample<f32>,
{
    let channels = config.channels as usize;
    let step = VOICE_RATE as f32 / config.sample_rate.0 as f32;
    let (mut phase, mut prev, mut next) = (0.0f32, 0.0f32, 0.0f32);
    let stream = dev.build_output_stream(
        config,
        move |data: &mut [T], _| {
            let gain = mixer.output_gain();
            let mut inner = mixer.inner.lock().unwrap();
            for frame in data.chunks_mut(channels) {
                phase += step;
                while phase >= 1.0 {
                    phase -= 1.0;
                    prev = next;
                    next = Mixer::next_sample(&mut inner, gain);
                }
                let v = prev + (next - prev) * phase;
                for s in frame.iter_mut() {
                    *s = T::from_sample(v);
                }
            }
        },
        |_| {},
        None,
    )?;
    Ok(stream)
}

fn build_input(dev: &cpal::Device, net: NetSender, ctl: Arc<CaptureCtl>) -> anyhow::Result<cpal::Stream> {
    let cfg = dev.default_input_config()?;
    let fmt = cfg.sample_format();
    let config: cpal::StreamConfig = cfg.into();
    let s = match fmt {
        cpal::SampleFormat::F32 => input_stream::<f32>(dev, &config, net, ctl)?,
        cpal::SampleFormat::I16 => input_stream::<i16>(dev, &config, net, ctl)?,
        cpal::SampleFormat::U16 => input_stream::<u16>(dev, &config, net, ctl)?,
        cpal::SampleFormat::I32 => input_stream::<i32>(dev, &config, net, ctl)?,
        f => anyhow::bail!("unsupported sample format {f:?}"),
    };
    s.play()?;
    Ok(s)
}

fn input_stream<T>(
    dev: &cpal::Device,
    config: &cpal::StreamConfig,
    net: NetSender,
    ctl: Arc<CaptureCtl>,
) -> anyhow::Result<cpal::Stream>
where
    T: SizedSample,
    f32: FromSample<T>,
{
    let channels = config.channels as usize;
    let step = VOICE_RATE as f32 / config.sample_rate.0 as f32;
    let mut acc = 0.0f32;
    let (mut sum, mut count) = (0.0f32, 0u32);
    let mut frame: Vec<f32> = Vec::with_capacity(VOICE_FRAME);
    let mut hangover = 0u32;
    let stream = dev.build_input_stream(
        config,
        move |data: &[T], _| {
            for f in data.chunks(channels) {
                let mono = f.iter().map(|s| f32::from_sample(*s)).sum::<f32>() / channels as f32;
                // box-filter downsample to 16 kHz
                sum += mono;
                count += 1;
                acc += step;
                if acc < 1.0 {
                    continue;
                }
                acc -= 1.0;
                let gain = f32::from_bits(ctl.input_gain.load(Ordering::Relaxed));
                frame.push((sum / count as f32) * gain);
                sum = 0.0;
                count = 0;
                if frame.len() < VOICE_FRAME {
                    continue;
                }
                let rms = (frame.iter().map(|x| x * x).sum::<f32>() / frame.len() as f32).sqrt();
                ctl.level.store(rms.to_bits(), Ordering::Relaxed);
                let vad = f32::from_bits(ctl.vad_threshold.load(Ordering::Relaxed));
                let ptt = ctl.push_to_talk.load(Ordering::Relaxed);
                let muted = ctl.muted.load(Ordering::Relaxed);
                let send = if muted {
                    false
                } else if ptt {
                    ctl.ptt_pressed.load(Ordering::Relaxed)
                } else {
                    if rms > vad {
                        hangover = VAD_HANGOVER_FRAMES;
                    } else {
                        hangover = hangover.saturating_sub(1);
                    }
                    hangover > 0
                };
                ctl.sending.store(send && (ptt || rms > vad), Ordering::Relaxed);
                if send {
                    let mut bytes = Vec::with_capacity(frame.len() * 2);
                    for s in &frame {
                        bytes.extend_from_slice(&((s.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes());
                    }
                    net.voice(bytes);
                }
                frame.clear();
            }
        },
        |_| {},
        None,
    )?;
    Ok(stream)
}

impl Drop for VoiceEngine {
    fn drop(&mut self) {
        self.ctl.sending.store(false, Ordering::Relaxed);
    }
}

pub fn stop(mixer: &Mixer) {
    mixer.active.store(false, Ordering::Relaxed);
    mixer.clear();
}
