use crate::{
    Error,
    audio::Pcm,
    frontend::{Frontend, Segment},
};
use arcana_bridge::TtsSpeech;
use burn::{
    prelude::*,
    tensor::{DeviceConfig, IntDType, wgpu::wgpu},
};
use burn_store::{BurnpackStore, ModuleSnapshot};
use std::{
    fs::File,
    io::{Read, Seek, SeekFrom},
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
};

// 计算图随可执行文件编译，下载的资源只作为权重和词典，不执行外部代码。
#[allow(clippy::all, unused_variables)]
mod graphs {
    pub mod melo {
        include!(concat!(env!("OUT_DIR"), "/melo.rs"));
    }
    pub mod piper {
        include!(concat!(env!("OUT_DIR"), "/piper.rs"));
    }
    pub mod kokoro {
        include!(concat!(env!("OUT_DIR"), "/kokoro.rs"));
    }
}

use graphs::{kokoro, melo, piper};

enum Graph {
    Melo(Box<melo::Model>),
    Piper(Box<piper::Model>),
    Kokoro(Box<kokoro::Model>, File),
}

pub(crate) struct Engine {
    provider: String,
    directory: String,
    gpu: bool,
    speaker: u32,
    device: Device,
    frontend: Frontend,
    graph: Graph,
}

impl Engine {
    fn load(s: &TtsSpeech) -> Result<Self, Error> {
        let root = Path::new(&s.model_dir);
        let assets = root.join("assets");
        let frontend = Frontend::load(&s.provider, &assets, s.speaker).map_err(|_| Error::Model)?;
        let mut device = if s.gpu {
            let (d, setup) = Device::wgpu_options()
                .init_with_setup()
                .map_err(|_| Error::Gpu)?;
            if setup.adapter.get_info().device_type == wgpu::DeviceType::Cpu {
                return Err(Error::Gpu);
            }
            d
        } else {
            Device::flex()
        };
        device
            .configure(DeviceConfig::default().int_dtype(IntDType::I64))
            .map_err(|_| if s.gpu { Error::Gpu } else { Error::Synthesis })?;
        let mut store = BurnpackStore::from_file(root.join(format!("{}.bpk", s.provider)));
        macro_rules! load {
            ($kind:ident) => {{
                let mut m = Box::new($kind::Model::new(&device));
                m.load_from(&mut store).map_err(|_| Error::Model)?;
                m
            }};
        }
        let graph = match s.provider.as_str() {
            "melo" => Graph::Melo(load!(melo)),
            "piper" => Graph::Piper(load!(piper)),
            "kokoro" => Graph::Kokoro(
                load!(kokoro),
                File::open(assets.join("voices.bin")).map_err(|_| Error::Model)?,
            ),
            _ => return Err(Error::Invalid),
        };
        Ok(Self {
            provider: s.provider.clone(),
            directory: s.model_dir.clone(),
            gpu: s.gpu,
            speaker: s.speaker,
            device,
            frontend,
            graph,
        })
    }

    fn infer(&mut self, segment: Segment, speed: f32) -> Result<Vec<f32>, Error> {
        let d = &self.device;
        let n = segment.ids.len();
        let seq = |ids: Vec<i64>| {
            Tensor::<1, Int>::from_data(TensorData::new(ids, [n]), d).reshape([1, n])
        };
        let x = seq(segment.ids);
        let len = || Tensor::<1, Int>::from_ints([n as i64], d);
        let scalar = |v: f32| Tensor::from_floats([v], d);
        let data = match &mut self.graph {
            // 用户可选音色从零开始，Melo 中文模型内部的说话人编号是 1。
            Graph::Melo(model) => model
                .forward(
                    x,
                    len(),
                    seq(segment.tones),
                    Tensor::from_ints([1], d),
                    scalar(0.667),
                    scalar(speed.recip()),
                    scalar(0.8),
                )
                .try_into_vec_as::<f32>(),
            Graph::Piper(model) => model
                .forward(
                    x,
                    len(),
                    Tensor::from_floats([0.667, speed.recip(), 0.8], d),
                )
                .try_into_vec_as::<f32>(),
            Graph::Kokoro(model, voices) => {
                // 每个音色有 510 组与有效音素数对应的风格向量，不计起止标记。
                let row = self.speaker as u64 * 510 + (n - 2) as u64;
                let mut bytes = [0; 1024];
                voices
                    .seek(SeekFrom::Start(row * 1024))
                    .and_then(|_| voices.read_exact(&mut bytes))
                    .map_err(|_| Error::Model)?;
                let style = bytes
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .copied()
                    .map(f32::from_le_bytes)
                    .collect::<Vec<_>>();
                model
                    .forward(
                        x,
                        Tensor::from_data(TensorData::new(style, [1, 256]), d),
                        scalar(speed),
                    )
                    .0
                    .try_into_vec_as::<f32>()
            }
        };
        let samples = data.map_err(|_| {
            if self.gpu {
                Error::Gpu
            } else {
                Error::Synthesis
            }
        })?;
        if samples.is_empty() || !samples.iter().all(|x| x.is_finite()) {
            return Err(Error::Synthesis);
        }
        Ok(samples)
    }
}

pub(crate) fn synthesize(
    engine: &mut Option<Engine>,
    s: &TtsSpeech,
    cancelled: &AtomicBool,
) -> Result<Pcm, Error> {
    let rate = match s.provider.as_str() {
        "melo" if s.speaker == 0 => 44100,
        "piper" if s.speaker == 0 => 22050,
        "kokoro" if s.speaker < 103 => 24000,
        _ => return Err(Error::Invalid),
    };
    if !(0.5..=2.).contains(&s.speed)
        || s.text.len() > 2048
        || s.text.trim().is_empty()
        || s.text.contains('\0')
        || s.text.chars().count() > 500
        || !Path::new(&s.model_dir).is_absolute()
    {
        return Err(Error::Invalid);
    }
    let engine = match engine {
        Some(e)
            if e.provider != s.provider
                || e.directory != s.model_dir
                || e.gpu != s.gpu
                || e.speaker != s.speaker =>
        {
            return Err(Error::Invalid);
        }
        Some(e) => e,
        None => engine.insert(Engine::load(s)?),
    };
    let segments = engine
        .frontend
        .encode(&s.text)
        .map_err(|_| Error::Synthesis)?;
    let mut samples = Vec::new();
    for segment in segments {
        if cancelled.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        let chunk = engine.infer(segment, s.speed)?;
        if samples.len() + chunk.len() > 120 * rate as usize {
            return Err(Error::Limit);
        }
        if samples.is_empty() {
            samples = chunk;
        } else {
            samples.extend(chunk);
        }
    }
    if samples.is_empty() {
        return Err(Error::Empty);
    }
    Ok(Pcm {
        samples,
        channels: 1,
        rate,
    })
}
