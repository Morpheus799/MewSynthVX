use serde_json::{Value, json};

#[derive(Default, Clone, Copy)]
pub(super) struct Levels {
    power: [f64; 2],
    peak: f64,
    pre_clip_peak: f64,
    clips: u64,
    frames: u64,
}

fn db(amplitude: f64) -> Option<f64> {
    (amplitude > 0.).then(|| 20. * amplitude.log10())
}

impl Levels {
    pub fn push(&mut self, channel: usize, sample: f32, pcm: [u8; 2]) {
        let value = f64::from(i16::from_le_bytes(pcm)) / 32768.;
        self.power[channel] += value * value;
        self.peak = self.peak.max(value.abs());
        self.pre_clip_peak = self.pre_clip_peak.max(f64::from(sample.abs()));
        self.clips += u64::from(sample.abs() > 1.);
        self.frames += u64::from(channel == 1);
    }
    pub fn json(self) -> Value {
        let n = self.frames.max(1) as f64;
        json!({"frames":self.frames,"peakDbfs":db(self.peak),"preClipPeakDbfs":db(self.pre_clip_peak),
            "clipSamples":self.clips,"rmsDbfs":db(((self.power[0]+self.power[1])/(2.*n)).sqrt()),
            "channelRmsDbfs":self.power.map(|p|db((p/n).sqrt()))})
    }
}
