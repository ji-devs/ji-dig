//! Sounds, made from filtered noise: no files to load. They start with the
//! first click, because browsers don't allow them earlier.

use std::cell::{Cell, OnceCell};

use wasm_bindgen::prelude::*;
use web_sys::{AudioBuffer, AudioContext, AudioNode, AudioParam, BiquadFilterType, GainNode};

use crate::protocol::Sound;

const NOISE_SECONDS: f32 = 3.0;

/// One layer of a sound: noise through a filter whose pitch slides.
struct Layer {
    kind: BiquadFilterType,
    from: f32,
    to: f32,
    sharpness: f32,
    loud: f32,
    attack: f32,
    length: f32,
}

const fn layer(kind: BiquadFilterType, from: f32, to: f32, sharpness: f32, loud: f32, attack: f32, length: f32) -> Layer {
    Layer { kind, from, to, sharpness, loud, attack, length }
}

const LOW: BiquadFilterType = BiquadFilterType::Lowpass;
const BAND: BiquadFilterType = BiquadFilterType::Bandpass;
const HIGH: BiquadFilterType = BiquadFilterType::Highpass;

fn layers(sound: Sound) -> &'static [Layer] {
    match sound {
        Sound::Stab => const { &[
            layer(LOW, 190.0, 60.0, 1.0, 1.0, 0.004, 0.16),
            layer(BAND, 2600.0, 900.0, 0.8, 0.55, 0.006, 0.2),
        ] },
        Sound::Scrape => const { &[
            layer(BAND, 900.0, 2300.0, 0.7, 0.34, 0.07, 0.34),
            layer(HIGH, 3800.0, 5200.0, 0.5, 0.09, 0.05, 0.3),
        ] },
        Sound::Toss => const { &[
            layer(BAND, 1500.0, 4200.0, 0.6, 0.3, 0.06, 0.36),
            layer(BAND, 380.0, 700.0, 0.8, 0.2, 0.05, 0.24),
        ] },
        Sound::Land => const { &[
            layer(BAND, 2900.0, 1300.0, 0.5, 0.2, 0.02, 0.24),
            layer(LOW, 240.0, 90.0, 0.8, 0.26, 0.01, 0.12),
        ] },
        Sound::Brush => const { &[layer(BAND, 3200.0, 5600.0, 0.7, 0.16, 0.08, 0.26)] },
        Sound::Step => const { &[
            layer(LOW, 260.0, 90.0, 0.8, 0.34, 0.012, 0.14),
            layer(BAND, 1700.0, 900.0, 0.6, 0.15, 0.03, 0.22),
        ] },
    }
}

struct Studio {
    context: AudioContext,
    master: GainNode,
    noise: AudioBuffer,
}

#[derive(Default)]
pub struct Audio {
    studio: OnceCell<Studio>,
    on: Cell<bool>,
    failed: Cell<bool>,
}

impl Audio {
    pub fn new(on: bool) -> Self {
        Self { on: Cell::new(on), ..Default::default() }
    }

    pub fn resume(&self) {
        if let Some(studio) = self.studio.get() {
            let _ = studio.context.resume();
        }
    }

    /// Call from a click or key press.
    pub fn start(&self) {
        self.resume();
        if self.studio.get().is_some() || self.failed.get() {
            return;
        }
        match self.build() {
            Ok(studio) => {
                let _ = self.studio.set(studio);
                self.set_on(self.on.get());
            }
            Err(err) => {
                tracing::warn!("no sound: {err:?}");
                self.failed.set(true);
            }
        }
    }

    pub fn set_on(&self, on: bool) {
        self.on.set(on);
        if let Some(studio) = self.studio.get() {
            let now = studio.context.current_time();
            let _ = studio.master.gain().set_target_at_time(if on { 0.7 } else { 0.0 }, now, 0.05);
        }
    }

    pub fn pause(&self) {
        if let Some(studio) = self.studio.get() {
            let _ = studio.context.suspend();
        }
    }

    pub fn play(&self, sound: Sound, power: f32) {
        let Some(studio) = self.studio.get().filter(|_| self.on.get()) else {
            return;
        };
        // Small tools sound higher, and nothing sounds the same twice
        let pitch = (1.0 + 0.5 * (1.0 - power)) * (0.86 + 0.28 * js_sys::Math::random() as f32);
        for layer in layers(sound) {
            if let Err(err) = studio.noise_burst(layer, pitch, power) {
                tracing::warn!("sound: {err:?}");
            }
        }
    }

    /// Something came to light: a small rising chord.
    pub fn chime(&self) {
        let Some(studio) = self.studio.get().filter(|_| self.on.get()) else {
            return;
        };
        for (i, pitch) in [440.0, 554.4, 659.3, 880.0].into_iter().enumerate() {
            let _ = studio.bell(pitch, i as f64 * 0.11);
        }
    }

    fn build(&self) -> Result<Studio, JsValue> {
        let context = AudioContext::new()?;
        let rate = context.sample_rate();
        let mut samples: Vec<f32> =
            (0..(rate * NOISE_SECONDS) as usize).map(|_| js_sys::Math::random() as f32 * 2.0 - 1.0).collect();
        let noise = context.create_buffer(1, samples.len() as u32, rate)?;
        noise.copy_to_channel(&mut samples, 0)?;
        let master = context.create_gain()?;
        master.gain().set_value(0.0);
        // Keeps many sounds at once from distorting
        let limiter = context.create_dynamics_compressor()?;
        master.connect_with_audio_node(&limiter)?;
        limiter.connect_with_audio_node(&context.destination())?;
        let studio = Studio { context, master, noise };
        studio.wind()?;
        Ok(studio)
    }
}

impl Studio {
    fn noise_burst(&self, layer: &Layer, pitch: f32, power: f32) -> Result<(), JsValue> {
        let now = self.context.current_time();
        let end = now + layer.length as f64 * (0.7 + 0.5 * power as f64);
        let source = self.context.create_buffer_source()?;
        source.set_buffer(Some(&self.noise));
        source.set_loop(true);
        let filter = self.context.create_biquad_filter()?;
        filter.set_type(layer.kind);
        filter.q().set_value(layer.sharpness);
        slide(&filter.frequency(), layer.from * pitch, layer.to * pitch, now, end)?;
        let gain = self.context.create_gain()?;
        let loud = layer.loud * (0.25 + 0.75 * power);
        gain.gain().set_value_at_time(0.0001, now)?;
        gain.gain().linear_ramp_to_value_at_time(loud, now + layer.attack as f64)?;
        gain.gain().exponential_ramp_to_value_at_time(0.0001, end)?;
        chain(&[&source, &filter, &gain, &self.master])?;
        source.start_with_when_and_grain_offset(now, js_sys::Math::random() * NOISE_SECONDS as f64)?;
        AsRef::<web_sys::AudioScheduledSourceNode>::as_ref(&source).stop_with_when(end + 0.02)
    }

    fn bell(&self, pitch: f32, delay: f64) -> Result<(), JsValue> {
        let now = self.context.current_time() + delay;
        for (times, loud, length) in [(1.0, 0.13, 1.9), (2.76, 0.035, 0.8)] {
            let tone = self.context.create_oscillator()?;
            tone.frequency().set_value(pitch * times);
            let gain = self.context.create_gain()?;
            gain.gain().set_value_at_time(0.0001, now)?;
            gain.gain().linear_ramp_to_value_at_time(loud, now + 0.012)?;
            gain.gain().exponential_ramp_to_value_at_time(0.0001, now + length)?;
            chain(&[&tone, &gain, &self.master])?;
            tone.start_with_when(now)?;
            tone.stop_with_when(now + length + 0.02)?;
        }
        Ok(())
    }

    /// The breeze: noise that slowly swells and sinks, for as long as we play.
    fn wind(&self) -> Result<(), JsValue> {
        let now = self.context.current_time();
        for (pitch, loud, sway, speed) in [(260.0, 0.075, 110.0, 0.071), (720.0, 0.022, 330.0, 0.113)] {
            let source = self.context.create_buffer_source()?;
            source.set_buffer(Some(&self.noise));
            source.set_loop(true);
            let filter = self.context.create_biquad_filter()?;
            filter.set_type(BAND);
            filter.q().set_value(0.9);
            filter.frequency().set_value(pitch);
            let gain = self.context.create_gain()?;
            gain.gain().set_value(loud);
            chain(&[&source, &filter, &gain, &self.master])?;
            for (target, depth) in [(filter.frequency(), sway), (gain.gain(), loud * 0.65)] {
                let slow = self.context.create_oscillator()?;
                slow.frequency().set_value(speed);
                let amount = self.context.create_gain()?;
                amount.gain().set_value(depth);
                slow.connect_with_audio_node(&amount)?;
                amount.connect_with_audio_param(&target)?;
                slow.start_with_when(now)?;
            }
            source.start_with_when(now)?;
        }
        Ok(())
    }
}

fn slide(param: &AudioParam, from: f32, to: f32, start: f64, end: f64) -> Result<(), JsValue> {
    param.set_value_at_time(from, start)?;
    param.exponential_ramp_to_value_at_time(to, end)?;
    Ok(())
}

fn chain(nodes: &[&AudioNode]) -> Result<(), JsValue> {
    for pair in nodes.windows(2) {
        pair[0].connect_with_audio_node(pair[1])?;
    }
    Ok(())
}
