use super::Gate;
use crate::config::Voice;
use rubato::{
    Resampler, SincFixedIn, SincInterpolationParameters, SincInterpolationType, WindowFunction,
};
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicU8, AtomicU32, Ordering},
};

pub const RATE: u32 = 48_000;
pub const FRAME: usize = RATE as usize / 50;

pub struct Levels {
    input: AtomicU32,
    output: AtomicU32,
    peak: AtomicU8,
    deaf: AtomicBool,
    error: AtomicBool,
}
impl Levels {
    pub fn new(settings: &Voice) -> Arc<Self> {
        Arc::new(Self {
            input: AtomicU32::new(settings.input_volume.to_bits()),
            output: AtomicU32::new(settings.output_volume.to_bits()),
            peak: AtomicU8::new(0),
            deaf: AtomicBool::new(false),
            error: AtomicBool::new(false),
        })
    }
    pub fn update(&self, settings: &Voice) {
        self.input
            .store(settings.input_volume.to_bits(), Ordering::Relaxed);
        self.output
            .store(settings.output_volume.to_bits(), Ordering::Relaxed);
    }
    pub fn input_gain(&self) -> f32 {
        f32::from_bits(self.input.load(Ordering::Relaxed))
    }
    pub fn output_gain(&self) -> f32 {
        f32::from_bits(self.output.load(Ordering::Relaxed))
    }
    pub fn set_deaf(&self, enabled: bool) {
        self.deaf.store(enabled, Ordering::Release);
    }
    pub fn deaf(&self) -> bool {
        self.deaf.load(Ordering::Acquire)
    }
    pub fn fail(&self, gate: &Gate) {
        gate.fault();
        self.error.store(true, Ordering::Release);
    }
    pub fn failed(&self) -> bool {
        self.error.load(Ordering::Acquire)
    }
    pub fn measure(&self, sample: f32) {
        self.peak
            .fetch_max((sample.abs().min(1.) * 100.) as u8, Ordering::Relaxed);
    }
    pub fn meter(&self) -> u8 {
        self.peak.swap(0, Ordering::Relaxed)
    }
}

/// Preallocate mono blocks at stream creation. Identical rates take a direct
/// path. Resets also discard filter history at push-to-talk boundaries.
pub struct Resample {
    filter: Option<SincFixedIn<f32>>,
    input: Vec<Vec<f32>>,
    output: Vec<Vec<f32>>,
    filled: usize,
}

impl Resample {
    pub fn new(from: u32, to: u32) -> Result<Self, ()> {
        if !(8000..=384_000).contains(&from) || !(8000..=384_000).contains(&to) {
            return Err(());
        }
        if from == to {
            return Ok(Self {
                filter: None,
                input: vec![],
                output: vec![],
                filled: 0,
            });
        }
        let params = SincInterpolationParameters {
            sinc_len: 96,
            f_cutoff: 0.92,
            interpolation: SincInterpolationType::Linear,
            oversampling_factor: 128,
            window: WindowFunction::BlackmanHarris2,
        };
        let filter = SincFixedIn::<f32>::new(
            f64::from(to) / f64::from(from),
            1.0,
            params,
            (from / 100) as usize,
            1,
        )
        .map_err(|_| ())?;
        let input = filter.input_buffer_allocate(true);
        let output = filter.output_buffer_allocate(true);
        Ok(Self {
            filter: Some(filter),
            input,
            output,
            filled: 0,
        })
    }
    pub fn reset(&mut self) {
        if let Some(f) = &mut self.filter {
            f.reset();
        }
        self.filled = 0;
    }
    pub fn push(&mut self, x: f32, mut emit: impl FnMut(f32)) {
        let Some(filter) = &mut self.filter else {
            emit(x);
            return;
        };
        self.input[0][self.filled] = x;
        self.filled += 1;
        if self.filled == filter.input_frames_next() {
            if let Ok((_, n)) = filter.process_into_buffer(&self.input, &mut self.output, None) {
                for &sample in &self.output[0][..n] {
                    emit(sample);
                }
            }
            self.filled = 0;
        }
    }
}

pub fn clamp(x: f32) -> f32 {
    if x.is_finite() { x.clamp(-1., 1.) } else { 0. }
}
