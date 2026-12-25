use super::processor::{FRAME, clamp};

/// Songbird's jitter buffer supplies inter-user alignment in 20 ms ticks.
/// Keep headroom during summation and clip just once at the output.
pub struct Mixer {
    frame: [f32; FRAME],
}
impl Default for Mixer {
    fn default() -> Self {
        Self { frame: [0.; FRAME] }
    }
}

impl Mixer {
    pub fn clear(&mut self) {
        self.frame.fill(0.);
    }
    pub fn add(&mut self, samples: &[i16], gain: f32) {
        for (out, &sample) in self.frame.iter_mut().zip(samples) {
            *out += gain * f32::from(sample) / 32768.;
        }
    }
    pub fn finish(&mut self) -> &[f32] {
        for x in &mut self.frame {
            *x = clamp(*x);
        }
        &self.frame
    }
}
