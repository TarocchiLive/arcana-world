//! 窗口线程只提交非阻塞请求，后台线程收取回执和主动状态通知。

use async_channel::{Receiver, Sender, TrySendError, bounded};
use prost::Message;

mod wire {
    include!("native/native.rs");
}
pub use wire::*;

// 请求包含可合并的导航通知；大图和弹幕回执只需短队列，窗口忙时由发送方等待。
const COMMAND_CAPACITY: usize = 16;
const EVENT_CAPACITY: usize = 4;
pub const MAX_FRAME: usize = 8 * 1024 * 1024;

pub struct Host {
    commands: Receiver<Vec<u8>>,
    events: Sender<Box<Reply>>,
}

pub struct Client {
    commands: Sender<Vec<u8>>,
    events: Receiver<Box<Reply>>,
    sequence: u64,
}

pub fn queues() -> (Host, Client) {
    let (send, commands) = bounded(COMMAND_CAPACITY);
    let (events, receive) = bounded(EVENT_CAPACITY);
    (
        Host { commands, events },
        Client {
            commands: send,
            events: receive,
            sequence: 0,
        },
    )
}

impl Host {
    pub fn next_command(&self) -> Option<Vec<u8>> {
        let command = self.commands.recv_blocking().ok()?;
        (!self.commands.is_closed()).then_some(command)
    }

    pub fn reply(&self, data: &[u8]) -> bool {
        match Reply::decode(data) {
            Ok(reply) => self.events.send_blocking(Box::new(reply)).is_ok(),
            Err(_) => false,
        }
    }

    pub fn close(&self) {
        self.commands.close();
        self.events.close();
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

    pub fn events(&self) -> Receiver<Box<Reply>> {
        self.events.clone()
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        self.close();
    }
}
