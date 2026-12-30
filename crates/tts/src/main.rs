use arcana_bridge::{
    TtsError as Error, TtsEvent, TtsMeasurement, TtsRequest, hello, output, read_frame_opt,
    tts_event::Result as Event, tts_request::Command, write_frame,
};
use std::{
    io::{self, Write},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
};

mod audio;
mod engine;
mod frontend;

const MAX_AUDIO: usize = 16 << 20;
const MAX_FRAME: usize = MAX_AUDIO + 4096;
const EVENT_LIMIT: usize = 4096;

struct Job {
    request: TtsRequest,
    cancelled: Arc<AtomicBool>,
}

// 读取线程不等待设备或模型，取消只作用于同一请求号。关闭输入也要停止正在播放的声音。
fn read_jobs(sender: mpsc::SyncSender<Job>) -> io::Result<()> {
    let mut input = io::stdin().lock();
    let mut buffer = Vec::new();
    let mut current = 0;
    let mut cancelled = Arc::new(AtomicBool::new(false));
    let result = (|| {
        while let Some(request) = read_frame_opt::<TtsRequest>(&mut input, &mut buffer, MAX_FRAME)?
        {
            if request.id == 0 {
                return Err(io::ErrorKind::InvalidData.into());
            }
            if let Some(Command::Cancel(true)) = request.command {
                if request.id == current {
                    cancelled.store(true, Ordering::Release);
                }
                continue;
            }
            if request.id <= current {
                return Err(io::ErrorKind::InvalidData.into());
            }
            current = request.id;
            cancelled = Arc::new(AtomicBool::new(false));
            sender
                .try_send(Job {
                    request,
                    cancelled: cancelled.clone(),
                })
                .map_err(|_| io::ErrorKind::InvalidData)?;
            if buffer.capacity() > 256 << 10 {
                buffer = Vec::new();
            }
        }
        Ok(())
    })();
    cancelled.store(true, Ordering::Release);
    result
}

fn serve(mut out: impl Write, jobs: mpsc::Receiver<Job>) -> io::Result<()> {
    let mut engine = None;
    let mut player = audio::Player::new();
    for Job { request, cancelled } in jobs {
        let send = |out: &mut _, result| {
            write_frame(
                out,
                &TtsEvent {
                    id: request.id,
                    result: Some(result),
                },
                EVENT_LIMIT,
            )
        };
        let measure = matches!(&request.command,Some(Command::Speak(s)) if s.measure_only);
        let pcm = if request.volume > 100 {
            Err(Error::Invalid)
        } else if cancelled.load(Ordering::Acquire) {
            Err(Error::Cancelled)
        } else {
            match request.command {
                Some(Command::Speak(s)) => engine::synthesize(&mut engine, &s, &cancelled),
                Some(Command::Audio(bytes)) => audio::decode(bytes),
                _ => Err(Error::Invalid),
            }
        };
        let result = match pcm {
            Err(e) => Event::Failed(e as i32),
            Ok(_) if cancelled.load(Ordering::Acquire) => Event::Failed(Error::Cancelled as i32),
            Ok(pcm) if measure => Event::Measured(TtsMeasurement {
                sample_rate: pcm.rate,
                samples: pcm.samples.len() as u32,
                peak: pcm.samples.iter().map(|v| v.abs()).fold(0., f32::max),
            }),
            Ok(pcm) => {
                send(&mut out, Event::Playing(true))?;
                match player.play(pcm, request.volume, &cancelled) {
                    Ok(()) => Event::Completed(true),
                    Err(e) => Event::Failed(e as i32),
                }
            }
        };
        send(&mut out, result)?;
    }
    Ok(())
}

fn managed() -> io::Result<()> {
    let mut out = output()?;
    write_frame(&mut out, &hello("tts", &["speech-v1"]), EVENT_LIMIT)?;
    let (tx, rx) = mpsc::sync_channel(1);
    let reader = thread::Builder::new()
        .name("speech-commands".into())
        .spawn(move || read_jobs(tx))?;
    // 生成的神经网络在初始化时有较大的栈帧，尤其是 Windows 默认线程栈较小。
    let worker = thread::Builder::new()
        .name("speech-engine".into())
        .stack_size(32 << 20)
        .spawn(move || serve(out, rx))?;
    worker
        .join()
        .map_err(|_| io::Error::other("speech engine failed"))??;
    reader
        .join()
        .map_err(|_| io::Error::other("speech reader failed"))?
}

fn main() -> std::process::ExitCode {
    use std::process::ExitCode;
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if args.len() == 1 {
        if args[0] == "--managed" {
            return if managed().is_ok() {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            };
        }
        if args[0] == "--licenses" {
            println!(
                "{}\n{}",
                include_str!("frontend/NOTICE"),
                include_str!("frontend/LICENSE-CMUDICT")
            );
            return ExitCode::SUCCESS;
        }
    }
    eprintln!("Usage: arcana-world-tts --managed | --licenses");
    if args.len() == 1 && args[0] == "--help" {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(2)
    }
}
