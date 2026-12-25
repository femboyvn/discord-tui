#![cfg(feature = "voice")]
use songbird::input::{Input, RawAdapter};
use std::io::Cursor;

#[tokio::test]
async fn songbird_decodes_the_microphone_pcm_format() {
    let data = vec![0u8; 960 * 4 * 4];
    let source: Input = RawAdapter::new(Cursor::new(data), 48_000, 1).into();
    let config = songbird::Config::default();
    let prepared = source
        .make_playable_async(config.codec_registry, config.format_registry)
        .await
        .expect("48kHz f32 microphone stream");
    assert!(prepared.is_playable());
}
