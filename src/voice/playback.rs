use super::processor::{Levels, RATE, Resample, clamp};
use cpal::{FromSample, Sample};
use ringbuf::{
    HeapCons, HeapProd, HeapRb,
    traits::{Consumer, Producer, Split},
};
use std::sync::Arc;

pub struct Output {
    tx: HeapProd<f32>,
    converter: Resample,
    levels: Arc<Levels>,
}
pub struct Speakers {
    rx: HeapCons<f32>,
    channels: usize,
    levels: Arc<Levels>,
}

pub fn playback(rate: u32, channels: u16, levels: Arc<Levels>) -> Result<(Output, Speakers), ()> {
    if channels == 0 {
        return Err(());
    }
    let converter = Resample::new(RATE, rate)?;
    let (tx, rx) = HeapRb::new((rate as usize * 120) / 1000).split();
    Ok((
        Output {
            tx,
            converter,
            levels: levels.clone(),
        },
        Speakers {
            rx,
            channels: usize::from(channels),
            levels,
        },
    ))
}
impl Output {
    pub fn write(&mut self, data: &[f32]) {
        if self.levels.deaf() {
            self.converter.reset();
            return;
        }
        for &x in data {
            self.converter.push(x, |s| {
                let _ = self.tx.try_push(s);
            });
        }
    }
    #[cfg(test)]
    pub fn queued(&self) -> usize {
        use ringbuf::traits::Observer;
        self.tx.occupied_len()
    }
}

impl Speakers {
    /// CPAL output callback. Fill underruns with silence and duplicate mono
    /// to all output channels without allocating or waiting for the mixer.
    pub fn fill<S: Sample + FromSample<f32>>(&mut self, data: &mut [S]) {
        if self.levels.deaf() || self.levels.failed() {
            self.rx.clear();
            data.fill(S::EQUILIBRIUM);
            return;
        }
        let gain = self.levels.output_gain();
        for frame in data.chunks_mut(self.channels) {
            let x = self.rx.try_pop().unwrap_or(0.);
            frame.fill(S::from_sample(clamp(x * gain)));
        }
    }
}
