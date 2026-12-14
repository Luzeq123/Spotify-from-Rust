use librespot::playback::{
    audio_backend::{Sink, SinkResult},
    convert::Converter,
    decoder::AudioPacket,
};
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
// One producer and a GUI reader. Only peaks cross the thread boundary.
static PEAKS: [AtomicU32; 2] = [AtomicU32::new(0), AtomicU32::new(0)];
pub struct Meter(pub Box<dyn Sink>);
fn peaks(samples: &[f64]) -> [u32; 2] {
    let mut out = [0; 2];
    for frame in samples.chunks_exact(2) {
        for i in 0..2 {
            out[i] = out[i].max((frame[i].abs().min(1.0) * 1000.0) as u32)
        }
    }
    out
}
pub fn take() -> [f32; 2] {
    std::array::from_fn(|i| PEAKS[i].swap(0, Relaxed) as f32 / 1000.)
}
impl Sink for Meter {
    fn start(&mut self) -> SinkResult<()> {
        self.0.start()
    }
    fn stop(&mut self) -> SinkResult<()> {
        take();
        self.0.stop()
    }
    fn write(&mut self, p: AudioPacket, c: &mut Converter) -> SinkResult<()> {
        if let AudioPacket::Samples(ref samples) = p {
            for (dst, v) in PEAKS.iter().zip(peaks(samples)) {
                dst.fetch_max(v, Relaxed);
            }
        }
        self.0.write(p, c)
    }
}
#[test]
fn stereo() {
    assert_eq!(peaks(&[-0.4, 0.2, 0.1, 1.3]), [400, 1000]);
    assert_eq!(peaks(&[]), [0, 0])
}
