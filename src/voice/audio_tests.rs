use super::{
    Gate,
    capture::capture,
    mixer::Mixer,
    playback::playback,
    processor::{Levels, RATE, Resample},
};
use crate::config::Voice;
use std::{io::Read, sync::Arc};

fn levels() -> Arc<Levels> {
    Levels::new(&Voice {
        input_volume: 1.,
        output_volume: 1.,
        ..Default::default()
    })
}

#[test]
fn resamples_realistic_44100_hz_input_to_one_second_of_48k_audio() {
    let mut converter = Resample::new(44_100, RATE).unwrap();
    let mut data = vec![];
    for n in 0..44_100 {
        converter.push(
            (n as f32 * 440. * std::f32::consts::TAU / 44100.).sin(),
            |x| data.push(x),
        );
    }
    let periods = data.windows(2).filter(|w| w[0] < 0. && w[1] >= 0.).count();
    assert!(
        (47_850..=48_010).contains(&data.len()),
        "{} frames",
        data.len()
    );
    assert!((437..=441).contains(&periods), "{periods} periods");
    assert!(data.iter().all(|x| x.is_finite()));
    assert!(Resample::new(0, RATE).is_err());
}

#[test]
fn captures_only_held_samples_and_discards_buffered_audio_on_release() {
    let gate = Gate::default();
    let levels = levels();
    let (mut input, tap) = capture(RATE, 2, gate.clone(), levels.clone()).unwrap();
    input.record(&[0.7f32, 0.7]);
    gate.start();
    let mut stream = tap.stream(gate.ticket().unwrap());
    input.record(&[0.25f32, 0.75, 0.9, 0.9]);
    let mut buf = [0; 4];
    stream.read_exact(&mut buf).unwrap();
    assert_eq!(f32::from_le_bytes(buf), 0.5);
    gate.stop();
    assert_eq!(stream.read(&mut buf).unwrap(), 0);
    gate.start();
    let mut next = tap.stream(gate.ticket().unwrap());
    input.record(&[-0.4f32, -0.4]);
    next.read_exact(&mut buf).unwrap();
    assert_eq!(f32::from_le_bytes(buf), -0.4);
    next.read_exact(&mut buf).unwrap();
    assert_eq!(f32::from_le_bytes(buf), 0.0);
    assert!(levels.meter() > 0);
}

#[test]
fn device_failure_closes_gate_in_callback_before_service_notification() {
    let gate = Gate::default();
    let levels = levels();
    gate.start();
    levels.fail(&gate);
    assert!(!gate.start());
    assert!(gate.ticket().is_none());
    assert!(levels.failed());
}

#[test]
fn playback_is_bounded_saturating_and_silent_when_empty_or_deaf() {
    let levels = levels();
    let (mut sink, mut speakers) = playback(RATE, 2, levels.clone()).unwrap();
    let mut data = [1f32; 4];
    speakers.fill(&mut data);
    assert_eq!(data, [0.; 4]);
    sink.write(&[2., -2.]);
    speakers.fill(&mut data);
    assert_eq!(data, [1., 1., -1., -1.]);
    sink.write(&vec![0.5; 96000]);
    assert!(sink.queued() <= RATE as usize / 5);
    levels.set_deaf(true);
    speakers.fill(&mut data);
    assert_eq!(data, [0.; 4]);
    levels.set_deaf(false);
    speakers.fill(&mut data);
    assert_eq!(data, [0.; 4]);
}

#[test]
fn two_speakers_are_summed_with_independent_gain_and_clipped_after_mixing() {
    let mut mix = Mixer::default();
    mix.add(&[16_384, 32_767, -32_768], 0.5);
    mix.add(&[8_192, 32_767, -32_768], 1.0);
    let frame = mix.finish();
    assert_eq!(&frame[..3], &[0.5, 1., -1.]);
    assert_eq!(frame.len(), 960);
    mix.clear();
    assert!(mix.finish().iter().all(|&v| v == 0.));
}

#[test]
fn capture_reader_supports_short_reads_and_a_bounded_backlog() {
    let gate = Gate::default();
    gate.start();
    let (mut input, tap) = capture(RATE, 1, gate.clone(), levels()).unwrap();
    input.record(&vec![0.25f32; 96_000]);
    assert!(tap.queued() <= RATE as usize / 5);
    let mut stream = tap.stream(gate.ticket().unwrap());
    let mut bytes = [0; 4];
    stream.read_exact(&mut bytes[..1]).unwrap();
    stream.read_exact(&mut bytes[1..]).unwrap();
    assert_eq!(f32::from_le_bytes(bytes), 0.25);
}

#[tokio::test]
async fn live_capture_passes_continuous_twenty_ms_frames_through_songbirds_decoder() {
    use songbird::input::{Input, RawAdapter};
    use symphonia::core::audio::{AudioBufferRef, Signal};
    let gate = Gate::default();
    let (mut input, tap) = capture(RATE, 1, gate.clone(), levels()).unwrap();
    gate.start();
    let raw: Input = RawAdapter::new(tap.stream(gate.ticket().unwrap()), RATE, 1).into();
    let config = songbird::Config::default();
    let mut source = raw
        .make_playable_async(config.codec_registry, config.format_registry)
        .await
        .unwrap();
    let parsed = source.parsed_mut().unwrap();
    for frame in 1..=50 {
        let signal = frame as f32 / 100.;
        input.record(&[signal; 960]);
        let packet = parsed.format.next_packet().unwrap();
        let AudioBufferRef::F32(samples) = parsed.decoder.decode(&packet).unwrap() else {
            panic!("expected floating point samples");
        };
        assert_eq!(samples.frames(), 960);
        let lost = samples.chan(0).iter().filter(|&&s| s != signal).count();
        assert_eq!(lost, 0, "frame {frame} has stale audio or padding");
    }
    gate.stop();
    if let Ok(packet) = parsed.format.next_packet() {
        assert!(packet.data.is_empty());
    }
}
