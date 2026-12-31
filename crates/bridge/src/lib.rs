//! 辅助进程只读写宿主继承的匿名管道。帧为四字节大端长度和一条 protobuf。

use async_channel::{Receiver, Sender, TrySendError, bounded};
use prost::Message;
use std::{
    io::{self, Read, Write},
    sync::mpsc,
    thread,
    time::Duration,
};

mod wire {
    include!("native/native.rs");
}
pub use wire::*;

const COMMAND_CAPACITY: usize = 16;
const EVENT_CAPACITY: usize = 4;
const MAX_FRAME: usize = 8 * 1024 * 1024;
pub const OVERLAY_LIMIT: usize = 8 * 1024 * 1024;

pub fn hello(component: &str, capabilities: &[&str]) -> Hello {
    Hello {
        version: Protocol::Current as u32,
        component: component.into(),
        capabilities: capabilities.iter().map(|s| (*s).into()).collect(),
    }
}

fn length(n: usize, max: usize) -> io::Result<u32> {
    if n == 0 || n > max || n > u32::MAX as usize {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "invalid frame length",
        ));
    }
    Ok(n as u32)
}

pub fn read_frame<M: Message + Default>(
    input: &mut impl Read,
    buffer: &mut Vec<u8>,
    max: usize,
) -> io::Result<M> {
    read_frame_opt(input, buffer, max)?.ok_or_else(|| io::ErrorKind::UnexpectedEof.into())
}

// 仅在帧之间关闭管道时返回 None；半个头部或缺少正文均为协议错误。
pub fn read_frame_opt<M: Message + Default>(
    input: &mut impl Read,
    buffer: &mut Vec<u8>,
    max: usize,
) -> io::Result<Option<M>> {
    let mut header = [0; 4];
    let n = loop {
        match input.read(&mut header) {
            Ok(0) => return Ok(None),
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            result => break result?,
        }
    };
    input.read_exact(&mut header[n..])?;
    let n = u32::from_be_bytes(header) as usize;
    length(n, max)?;
    buffer.resize(n, 0);
    input.read_exact(buffer)?;
    Ok(Some(M::decode(buffer.as_slice())?))
}

fn write(output: &mut impl Write, data: &[u8], max: usize) -> io::Result<()> {
    output.write_all(&length(data.len(), max)?.to_be_bytes())?;
    output.write_all(data)?;
    output.flush()
}

pub fn write_frame(output: &mut impl Write, message: &impl Message, max: usize) -> io::Result<()> {
    length(message.encoded_len(), max)?;
    write(output, &message.encode_to_vec(), max)
}

pub struct Client {
    commands: Sender<Vec<u8>>,
    events: Receiver<HostFrame>,
    sequence: u64,
}

pub struct Writer {
    finish: mpsc::Sender<bool>,
    done: mpsc::Receiver<io::Result<()>>,
}

// 独立句柄不持有标准输出的全局锁，管道阻塞时进程仍能完成退出清理。
pub fn output() -> io::Result<std::fs::File> {
    #[cfg(unix)]
    {
        use std::os::fd::AsFd;
        Ok(io::stdout().as_fd().try_clone_to_owned()?.into())
    }
    #[cfg(windows)]
    {
        use std::os::windows::io::AsHandle;
        Ok(io::stdout().as_handle().try_clone_to_owned()?.into())
    }
}

pub fn connect() -> io::Result<(Client, Launch, Writer)> {
    let mut output = output()?;
    write_frame(&mut output, &hello("gui", &["window-v2"]), MAX_FRAME)?;
    let mut buffer = Vec::new();
    let frame: HostFrame = read_frame(&mut io::stdin().lock(), &mut buffer, MAX_FRAME)?;
    let launch = match frame.body {
        Some(host_frame::Body::Launch(launch)) if launch.window.is_some() => *launch,
        _ => {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "missing launch frame",
            ));
        }
    };
    let (commands, outgoing) = bounded::<Vec<u8>>(COMMAND_CAPACITY);
    let (incoming, events) = bounded(EVENT_CAPACITY);
    let reader = incoming.clone();
    thread::Builder::new()
        .name("window-events".into())
        .spawn(move || {
            let mut input = io::stdin().lock();
            while let Ok(frame) = read_frame(&mut input, &mut buffer, MAX_FRAME) {
                if reader.send_blocking(frame).is_err() {
                    return;
                }
            }
            reader.close();
        })?;
    let (finish, quit) = mpsc::channel();
    let (finished, done) = mpsc::channel();
    thread::Builder::new()
        .name("window-commands".into())
        .spawn(move || {
            let result = (|| {
                while let Ok(data) = outgoing.recv_blocking() {
                    write(&mut output, &data, MAX_FRAME)?;
                }
                if quit.recv() == Ok(true) {
                    write_frame(
                        &mut output,
                        &Request {
                            command: Some(request::Command::Quit(Unit {})),
                            ..Default::default()
                        },
                        MAX_FRAME,
                    )?;
                }
                Ok(())
            })();
            incoming.close();
            let _ = finished.send(result);
        })?;
    let client = Client {
        commands,
        events,
        sequence: launch.sequence,
    };
    Ok((client, launch, Writer { finish, done }))
}

impl Writer {
    // 先排空已接受的命令（包括窗口交接），只有用户确认退出才发送退出帧。
    pub fn finish(self, quit: bool) -> io::Result<()> {
        let _ = self.finish.send(quit);
        self.done
            .recv_timeout(Duration::from_secs(3))
            .map_err(|err| match err {
                mpsc::RecvTimeoutError::Timeout => io::ErrorKind::TimedOut.into(),
                mpsc::RecvTimeoutError::Disconnected => io::Error::other("window writer panicked"),
            })?
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum SubmitError {
    Full,
    Closed,
    TooLarge,
}

impl Client {
    pub fn close(&self) {
        self.commands.close();
        self.events.close();
    }

    pub fn submit(&mut self, mut request: Request) -> Result<u64, SubmitError> {
        self.sequence = self.sequence.wrapping_add(1).max(1);
        request.id = self.sequence;
        if request.encoded_len() > MAX_FRAME {
            return Err(SubmitError::TooLarge);
        }
        self.commands
            .try_send(request.encode_to_vec())
            .map_err(|err| match err {
                TrySendError::Full(_) => SubmitError::Full,
                TrySendError::Closed(_) => SubmitError::Closed,
            })?;
        Ok(request.id)
    }

    pub fn events(&self) -> Receiver<HostFrame> {
        self.events.clone()
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        self.close();
    }
}
