use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{Device, ErrorKind, FromSample, SampleFormat, SizedSample, Stream, StreamConfig};

use crate::Error;

mod decode;
mod resample;

pub(crate) use decode::decode;

const MAX_SECONDS: usize = 120;
const POLL: Duration = Duration::from_millis(10);

#[derive(Debug)]
pub(crate) struct Pcm {
    pub samples: Vec<f32>,
    pub channels: u16,
    pub rate: u32,
}

// 仅允许单、双声道交错 PCM。解码和本地合成共用同一时长上限。
fn sample_limit(rate: u32, channels: u16) -> Result<usize, Error> {
    if !(8_000..=192_000).contains(&rate) || !matches!(channels, 1 | 2) {
        return Err(Error::Format);
    }
    Ok(rate as usize * MAX_SECONDS * usize::from(channels))
}

fn cancelled(cancel: &AtomicBool) -> Result<(), Error> {
    if cancel.load(Ordering::Acquire) {
        Err(Error::Cancelled)
    } else {
        Ok(())
    }
}

pub(crate) struct Player;

impl Player {
    pub fn new() -> Self {
        Self
    }

    pub fn play(&mut self, mut pcm: Pcm, volume: u32, cancel: &AtomicBool) -> Result<(), Error> {
        cancelled(cancel)?;
        let limit = sample_limit(pcm.rate, pcm.channels)?;
        if pcm.samples.is_empty() {
            return Err(Error::Empty);
        }
        if pcm.samples.len() > limit {
            return Err(Error::Limit);
        }
        if volume > 100 || !pcm.samples.len().is_multiple_of(usize::from(pcm.channels)) {
            return Err(Error::Format);
        }
        let mut silent = true;
        for chunk in pcm.samples.chunks_mut(16384) {
            cancelled(cancel)?;
            for sample in chunk {
                if !sample.is_finite() {
                    return Err(Error::Format);
                }
                *sample = sample.clamp(-1.0, 1.0);
                silent &= *sample == 0.0;
            }
        }
        let frames = pcm.samples.len() / usize::from(pcm.channels);
        let duration = Duration::from_secs_f64(frames as f64 / f64::from(pcm.rate));
        let started = Instant::now();
        if silent || volume == 0 {
            // 静音仍按语音时长推进队列，且不探测或打开音频设备。
            drop(pcm);
            while let Some(remaining) = duration.checked_sub(started.elapsed()) {
                cancelled(cancel)?;
                std::thread::sleep(remaining.min(POLL));
            }
            return cancelled(cancel);
        }

        // 每段重新取得默认输出，播放结束或取消时直接释放流；空闲不持续写静音。
        let device = cpal::default_host()
            .default_output_device()
            .ok_or(Error::Device)?;
        let config = device.default_output_config().map_err(|_| Error::Device)?;
        let rate = config.sample_rate();
        if config.channels() == 0 || rate < 8_000 {
            return Err(Error::Device);
        }
        let source = resample::Source::new(pcm, rate, volume);
        let state = Arc::new(Playback::default());
        cancelled(cancel)?;
        let build = match config.sample_format() {
            SampleFormat::F32 => output::<f32>,
            SampleFormat::F64 => output::<f64>,
            SampleFormat::I8 => output::<i8>,
            SampleFormat::I16 => output::<i16>,
            SampleFormat::I24 => output::<cpal::I24>,
            SampleFormat::I32 => output::<i32>,
            SampleFormat::I64 => output::<i64>,
            SampleFormat::U8 => output::<u8>,
            SampleFormat::U16 => output::<u16>,
            SampleFormat::U24 => output::<cpal::U24>,
            SampleFormat::U32 => output::<u32>,
            SampleFormat::U64 => output::<u64>,
            _ => return Err(Error::Device),
        };
        let stream = build(&device, config.into(), source, &state)?;
        cancelled(cancel)?;
        stream.play().map_err(|_| Error::Device)?;
        loop {
            cancelled(cancel)?;
            if state.failed.load(Ordering::Acquire)
                || started.elapsed() > duration + Duration::from_secs(10)
            {
                return Err(Error::Device);
            }
            if state.drained.load(Ordering::Acquire) {
                drop(stream);
                cancelled(cancel)?;
                return if state.failed.load(Ordering::Acquire) {
                    Err(Error::Device)
                } else {
                    Ok(())
                };
            }
            std::thread::sleep(POLL);
        }
    }
}

#[derive(Default)]
struct Playback {
    drained: AtomicBool,
    failed: AtomicBool,
}

fn output<T: SizedSample + FromSample<f32>>(
    device: &Device,
    config: StreamConfig,
    mut source: resample::Source,
    state: &Arc<Playback>,
) -> Result<Stream, Error> {
    let channels = usize::from(config.channels);
    let rate = f64::from(config.sample_rate);
    let done = Arc::clone(state);
    let errors = Arc::clone(state);
    let mut end = None;
    device
        .build_output_stream(
            config,
            move |data: &mut [T], info| {
                // CPAL 已将输出缓冲初始化为静音。交出末帧不等于播完：等设备回调
                // 的时钟越过该帧的预计播放时刻，再通知工作线程发送完成回执。
                let timestamp = info.timestamp();
                if let Some(until) = end {
                    if timestamp.callback >= until {
                        done.drained.store(true, Ordering::Release);
                    }
                    return;
                }
                let written = source.fill(data, channels);
                if source.finished() {
                    end = Some(timestamp.playback + Duration::from_secs_f64(written as f64 / rate));
                }
            },
            move |error| {
                // 默认路由变化、实时调度降级和可恢复的缓冲欠载不会使流失效。
                if !matches!(
                    error.kind(),
                    ErrorKind::DeviceChanged | ErrorKind::RealtimeDenied | ErrorKind::Xrun
                ) {
                    errors.failed.store(true, Ordering::Release);
                }
            },
            Some(Duration::from_secs(5)),
        )
        .map_err(|_| Error::Device)
}
