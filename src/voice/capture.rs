use super::{
    Gate,
    processor::{FRAME, Levels, RATE, Resample, clamp},
};
use cpal::{FromSample, Sample};
use ringbuf::{
    HeapCons, HeapProd, HeapRb,
    traits::{Consumer, Producer, Split},
};
use std::{
    io::{self, Read, Seek, SeekFrom},
    sync::{Arc, Mutex},
};
use symphonia::core::io::MediaSource;

struct SampleFrame {
    ticket: u64,
    sample: f32,
}

pub struct Capture {
    tx: HeapProd<SampleFrame>,
    gate: Gate,
    active: Option<u64>,
    levels: Arc<Levels>,
    channels: usize,
    converter: Resample,
}

#[derive(Clone)]
pub struct Tap {
    rx: Arc<Mutex<HeapCons<SampleFrame>>>,
    gate: Gate,
}

pub fn capture(
    rate: u32,
    channels: u16,
    gate: Gate,
    levels: Arc<Levels>,
) -> Result<(Capture, Tap), ()> {
    if channels == 0 {
        return Err(());
    }
    let (tx, rx) = HeapRb::new(FRAME * 4).split();
    let tap = Tap {
        rx: Arc::new(Mutex::new(rx)),
        gate: gate.clone(),
    };
    let input = Capture {
        tx,
        gate,
        active: None,
        channels: usize::from(channels),
        levels,
        converter: Resample::new(rate, RATE)?,
    };
    Ok((input, tap))
}

impl Capture {
    /// CPAL input callback. No locks, allocations, disk or Discord operations.
    pub fn record<S: Sample>(&mut self, data: &[S])
    where
        f32: FromSample<S>,
    {
        let gain = self.levels.input_gain();
        let ticket = self.gate.ticket();
        if self.active != ticket {
            self.active = ticket;
            self.converter.reset();
        }
        let mut peak = 0f32;
        for frame in data.chunks_exact(self.channels) {
            let mono =
                frame.iter().map(|s| s.to_sample::<f32>()).sum::<f32>() / self.channels as f32;
            let x = clamp(mono * gain);
            peak = peak.max(x.abs());
            if let Some(ticket) = ticket {
                self.converter.push(x, |sample| {
                    let _ = self.tx.try_push(SampleFrame {
                        ticket,
                        sample: clamp(sample),
                    });
                });
            }
        }
        self.levels.measure(peak);
    }
}

impl Tap {
    pub fn stream(&self, ticket: u64) -> MicStream {
        MicStream {
            tap: self.clone(),
            ticket,
            bytes: [0; 4],
            used: 4,
            position: 0,
        }
    }
    #[cfg(test)]
    pub fn queued(&self) -> usize {
        use ringbuf::traits::Observer;
        self.rx.lock().unwrap().occupied_len()
    }
}

/// One live Songbird source per uninterrupted transmission. A stale source
/// reaches EOF even if the next press has already opened a new source.
pub struct MicStream {
    tap: Tap,
    ticket: u64,
    bytes: [u8; 4],
    used: usize,
    position: usize,
}
impl Read for MicStream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.tap.gate.ticket() != Some(self.ticket) {
            return Ok(0);
        }
        // Symphonia increases its read-ahead window after probing. Stop
        // exactly at each 20 ms packet boundary so an early read doesn't
        // pad the *next* packet with silence before its samples arrive.
        let n = buf.len().min(FRAME * 4 - self.position);
        self.position = (self.position + n) % (FRAME * 4);
        let Ok(mut rx) = self.tap.rx.try_lock() else {
            buf[..n].fill(0);
            return Ok(n);
        };
        for byte in &mut buf[..n] {
            if self.used == 4 {
                let mut x = 0.;
                while let Some(frame) = rx.try_pop() {
                    if frame.ticket == self.ticket {
                        x = frame.sample;
                        break;
                    }
                    if self.tap.gate.ticket() != Some(self.ticket) {
                        return Ok(0);
                    }
                }
                self.bytes = x.to_le_bytes();
                self.used = 0;
            }
            *byte = self.bytes[self.used];
            self.used += 1;
        }
        if self.tap.gate.ticket() != Some(self.ticket) {
            buf[..n].fill(0);
            return Ok(0);
        }
        Ok(n)
    }
}
impl Seek for MicStream {
    fn seek(&mut self, _: SeekFrom) -> io::Result<u64> {
        Err(io::ErrorKind::Unsupported.into())
    }
}
impl MediaSource for MicStream {
    fn is_seekable(&self) -> bool {
        false
    }
    fn byte_len(&self) -> Option<u64> {
        None
    }
}
