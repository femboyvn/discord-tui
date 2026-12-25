use super::DeviceList;
use cpal::{
    Device,
    traits::{DeviceTrait, HostTrait},
};

fn names(devices: impl Iterator<Item = Device>) -> Vec<String> {
    let mut names: Vec<_> = devices.filter_map(|device| device.name().ok()).collect();
    names.sort_unstable();
    names.dedup();
    names
}

pub fn list() -> DeviceList {
    let host = cpal::default_host();
    DeviceList {
        inputs: names(host.input_devices().into_iter().flatten()),
        outputs: names(host.output_devices().into_iter().flatten()),
    }
}

use super::{
    Gate,
    capture::{Tap, capture},
    playback::{Output, playback},
    processor::Levels,
};
use crate::config::Voice;
use cpal::{SampleFormat, Stream, traits::StreamTrait};
use std::sync::{Arc, mpsc};
use tokio::sync::oneshot;

struct RetryInput {
    name: String,
    result: oneshot::Sender<Option<Tap>>,
}

/// The sender owns the hardware lifetime. CPAL streams stay on their
/// creation thread, including during device shutdown and when a join is cancelled.
pub struct Audio {
    device: mpsc::Sender<RetryInput>,
    pub levels: Arc<Levels>,
    pub tap: Option<Tap>,
    pub output: Option<Output>,
}

impl Audio {
    pub async fn open(settings: Voice, gate: Gate, test_only: bool) -> Result<Self, ()> {
        let (ready, wait) = oneshot::channel();
        let (device, requests) = mpsc::channel();
        std::thread::Builder::new()
            .name("audio-devices".into())
            .spawn(move || {
                let host = cpal::default_host();
                let levels = Levels::new(&settings);
                let speakers = if test_only {
                    None
                } else {
                    let Some(pair) =
                        speakers(&host, &settings.output_device, &levels, gate.clone())
                    else {
                        return;
                    };
                    Some(pair)
                };
                let input = microphone(&host, &settings.input_device, &levels, gate.clone());
                if test_only && input.is_none() {
                    return;
                }
                let (_output_stream, output) = speakers.unzip();
                let (mut input_stream, tap) = input.unzip();
                let audio = Audio {
                    device,
                    levels: levels.clone(),
                    tap,
                    output,
                };
                if ready.send(audio).is_err() {
                    return;
                }
                // A microphone can return without a name change. Keep the
                // working output stream alive during an explicit input retry.
                for request in requests {
                    let mut tap = None;
                    if input_stream.is_none() {
                        (input_stream, tap) =
                            microphone(&host, &request.name, &levels, gate.clone()).unzip();
                    }
                    let _ = request.result.send(tap);
                }
            })
            .map_err(|_| ())?;
        wait.await.map_err(|_| ())
    }

    pub async fn retry_input(&mut self, name: String) -> Result<(), ()> {
        if self.tap.is_none() {
            let (result, wait) = oneshot::channel();
            self.device
                .send(RetryInput { name, result })
                .map_err(|_| ())?;
            self.tap = wait.await.map_err(|_| ())?;
        }
        Ok(())
    }
}

// Resolve the sample format during device setup, outside the audio callbacks.
macro_rules! stream {
    ($format:expr, $sample:ident, $build:expr) => {{
        macro_rules! typed {
            ($ty:ty) => {{
                type $sample = $ty;
                $build
            }};
        }
        match $format {
            SampleFormat::F32 => typed!(f32),
            SampleFormat::F64 => typed!(f64),
            SampleFormat::I8 => typed!(i8),
            SampleFormat::I16 => typed!(i16),
            SampleFormat::I24 => typed!(cpal::I24),
            SampleFormat::I32 => typed!(i32),
            SampleFormat::I64 => typed!(i64),
            SampleFormat::U8 => typed!(u8),
            SampleFormat::U16 => typed!(u16),
            SampleFormat::U32 => typed!(u32),
            SampleFormat::U64 => typed!(u64),
            _ => return None,
        }
        .ok()?
    }};
}

fn microphone(
    host: &cpal::Host,
    name: &str,
    levels: &Arc<Levels>,
    gate: Gate,
) -> Option<(Stream, Tap)> {
    let device = if name == "default" {
        host.default_input_device()?
    } else {
        host.input_devices()
            .ok()?
            .find(|d| d.name().is_ok_and(|s| s == name))?
    };
    let cfg = device.default_input_config().ok()?;
    let (mut input, tap) = capture(
        cfg.sample_rate().0,
        cfg.channels(),
        gate.clone(),
        levels.clone(),
    )
    .ok()?;
    let error = levels.clone();
    let stream = stream!(
        cfg.sample_format(),
        S,
        device.build_input_stream(
            &cfg.config(),
            move |data: &[S], _| input.record(data),
            move |_| error.fail(&gate),
            None,
        )
    );
    stream.play().ok()?;
    Some((stream, tap))
}

fn speakers(
    host: &cpal::Host,
    name: &str,
    levels: &Arc<Levels>,
    gate: Gate,
) -> Option<(Stream, Output)> {
    let device = if name == "default" {
        host.default_output_device()?
    } else {
        host.output_devices()
            .ok()?
            .find(|d| d.name().is_ok_and(|s| s == name))?
    };
    let cfg = device.default_output_config().ok()?;
    let (output, mut player) =
        playback(cfg.sample_rate().0, cfg.channels(), levels.clone()).ok()?;
    let error = levels.clone();
    let stream = stream!(
        cfg.sample_format(),
        S,
        device.build_output_stream(
            &cfg.config(),
            move |data: &mut [S], _| player.fill(data),
            move |_| error.fail(&gate),
            None,
        )
    );
    stream.play().ok()?;
    Some((stream, output))
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;
    #[tokio::test]
    #[ignore = "run with ALSA_CONFIG_PATH set to tests/alsa-null.conf"]
    async fn synthetic_alsa_streams_start_stop_and_wrong_names_never_fall_back() {
        let path = std::env::var_os("ALSA_CONFIG_PATH").unwrap();
        assert_eq!(
            std::fs::read_to_string(path).unwrap(),
            include_str!("../../tests/alsa-null.conf")
        );
        let mut settings = Voice::default();
        let duplex = Audio::open(settings.clone(), Gate::default(), false)
            .await
            .unwrap();
        assert!(duplex.tap.is_some() && duplex.output.is_some());
        assert!(!duplex.levels.failed());
        drop(duplex);
        settings.input_device = "does-not-exist".into();
        assert!(
            Audio::open(settings.clone(), Gate::default(), true)
                .await
                .is_err()
        );
        let listen = Audio::open(settings.clone(), Gate::default(), false)
            .await
            .unwrap();
        assert!(listen.tap.is_none() && listen.output.is_some());
        settings.output_device = "does-not-exist".into();
        assert!(Audio::open(settings, Gate::default(), false).await.is_err());
    }
}
