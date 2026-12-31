use std::f64::consts::PI;

use cpal::{FromSample, SizedSample};

use super::Pcm;

// Blackman 窗 sinc 低通。只预计算实际使用的相位，非标准采样率最多保留 1024 相。
struct Filter {
    phases: usize,
    taps: usize,
    weights: Vec<f32>,
}

impl Filter {
    fn new(input: u32, output: u32) -> Self {
        let (mut a, mut b) = (input, output);
        while b != 0 {
            (a, b) = (b, a % b);
        }
        let phases = (output / a).min(1024) as usize;
        // 降采样时按比例加宽滤波核，截止点取较低奈奎斯特频率的 90%。
        let ratio = (f64::from(input) / f64::from(output)).max(1.0);
        let radius = (32.0 * ratio).ceil();
        let cutoff = 0.9 / ratio;
        let taps = 2 * radius as usize;
        let mut weights = Vec::with_capacity(phases * taps);
        for phase in 0..phases {
            let fraction = phase as f64 / phases as f64;
            let mut sum = 0.0;
            for tap in 0..taps {
                let x = tap as f64 - radius + 1.0 - fraction;
                let sinc = if x == 0.0 {
                    cutoff
                } else {
                    (PI * cutoff * x).sin() / (PI * x)
                };
                let w = PI * x / radius;
                let value = sinc * (0.42 + 0.5 * w.cos() + 0.08 * (2.0 * w).cos());
                sum += value;
                weights.push(value as f32);
            }
            for weight in &mut weights[phase * taps..] {
                *weight /= sum as f32;
            }
        }
        Self {
            phases,
            taps,
            weights,
        }
    }

    fn frame(&self, pcm: &Pcm, center: usize, fraction: u64, rate: u64) -> [f32; 2] {
        let phase = (fraction * self.phases as u64 / rate) as usize;
        // 首尾以零延拓，只读取与实际样本重合的部分。
        let left = self.taps / 2 - 1;
        let first = center.saturating_sub(left);
        let skip = left.saturating_sub(center);
        let channels = usize::from(pcm.channels);
        let count = (self.taps - skip).min(pcm.samples.len() / channels - first);
        let samples = &pcm.samples[first * channels..(first + count) * channels];
        let start = phase * self.taps + skip;
        let weights = &self.weights[start..start + count];
        if channels == 1 {
            let sample = samples.iter().zip(weights).map(|(s, w)| s * w).sum();
            [sample, sample]
        } else {
            let mut result = [0.0; 2];
            for (frame, &weight) in samples.as_chunks::<2>().0.iter().zip(weights) {
                result[0] += frame[0] * weight;
                result[1] += frame[1] * weight;
            }
            result
        }
    }
}

// 用整数累加输入位置，不累计浮点舍入误差，也不复制整段重采样后的音频。
pub(super) struct Source {
    pcm: Pcm,
    filter: Option<Filter>,
    rate: u64,
    position: u64,
    end: u64,
    gain: f32,
}

impl Source {
    pub(super) fn new(pcm: Pcm, rate: u32, volume: u32) -> Self {
        let frames = pcm.samples.len() / usize::from(pcm.channels);
        let filter = (pcm.rate != rate).then(|| Filter::new(pcm.rate, rate));
        Self {
            pcm,
            filter,
            rate: u64::from(rate),
            position: 0,
            end: frames as u64 * u64::from(rate),
            gain: volume as f32 / 100.0,
        }
    }

    pub(super) fn finished(&self) -> bool {
        self.position >= self.end
    }

    // 返回本次实际写入的帧数，缓冲区剩余部分和环绕设备的其余声道保留静音。
    pub(super) fn fill<T: SizedSample + FromSample<f32>>(
        &mut self,
        data: &mut [T],
        channels: usize,
    ) -> usize {
        let convert = |v: f32| T::from_sample((v * self.gain).clamp(-1.0, 1.0_f32.next_down()));
        let mut written = 0;
        for frame in data.chunks_exact_mut(channels) {
            if self.finished() {
                break;
            }
            let center = (self.position / self.rate) as usize;
            let [left, right] = match &self.filter {
                Some(filter) => {
                    filter.frame(&self.pcm, center, self.position % self.rate, self.rate)
                }
                None if self.pcm.channels == 1 => [self.pcm.samples[center]; 2],
                None => [
                    self.pcm.samples[2 * center],
                    self.pcm.samples[2 * center + 1],
                ],
            };
            if channels == 1 {
                frame[0] = convert((left + right) * 0.5);
            } else {
                frame[0] = convert(left);
                frame[1] = convert(right);
            }
            self.position += u64::from(self.pcm.rate);
            written += 1;
        }
        written
    }
}
