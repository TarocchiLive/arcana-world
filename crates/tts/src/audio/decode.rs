use std::io::Cursor;

use symphonia::core::codecs::audio::well_known::{CODEC_ID_FLAC, CODEC_ID_MP3, CODEC_ID_VORBIS};
use symphonia::core::codecs::audio::{AudioCodecId, AudioDecoderOptions};
use symphonia::core::formats::FormatReader;
use symphonia::core::io::{MediaSourceStream, ReadOnlySource};
use symphonia::default::formats::{FlacReader, MpaReader, OggReader};

use super::{Error, MAX_SECONDS, Pcm, sample_limit};

mod vorbis;
mod wav;

const MAX_HEADER: usize = 1 << 20;

pub(crate) fn decode(bytes: Vec<u8>) -> Result<Pcm, Error> {
    if bytes.is_empty() {
        return Err(Error::Empty);
    }
    if bytes.len() > crate::MAX_AUDIO {
        return Err(Error::Limit);
    }
    // 严格从文件头选择读取器，不在未知数据里搜索碰巧匹配的同步字。
    if bytes.starts_with(b"RIFF") {
        return wav::decode(&bytes);
    }
    if bytes.starts_with(b"OggS") {
        vorbis::validate(&bytes)?;
        let mut reader =
            OggReader::try_new(source(&bytes), Default::default()).map_err(|_| Error::Format)?;
        return compressed(&mut reader, CODEC_ID_VORBIS);
    }
    if bytes.starts_with(b"fLaC") {
        let mut reader =
            FlacReader::try_new(source(&bytes), Default::default()).map_err(|_| Error::Format)?;
        return compressed(&mut reader, CODEC_ID_FLAC);
    }
    let payload = mp3_payload(&bytes)?;
    let mut reader =
        MpaReader::try_new(source(payload), Default::default()).map_err(|_| Error::Format)?;
    compressed(&mut reader, CODEC_ID_MP3)
}

fn source(bytes: &[u8]) -> MediaSourceStream<'_> {
    // 顺序读取，避免按短时平均码率预估 VBR 时长并错误裁切尾帧。
    MediaSourceStream::new(
        Box::new(ReadOnlySource::new(Cursor::new(bytes))),
        Default::default(),
    )
}

fn compressed(reader: &mut dyn FormatReader, codec: AudioCodecId) -> Result<Pcm, Error> {
    let [track] = reader.tracks() else {
        return Err(Error::Format);
    };
    let params = track
        .codec_params
        .as_ref()
        .and_then(|p| p.audio())
        .ok_or(Error::Format)?;
    if params.codec != codec
        || (codec == CODEC_ID_FLAC && !matches!(params.bits_per_sample, Some(8..=24)))
    {
        return Err(Error::Format);
    }
    let rate = params.sample_rate.ok_or(Error::Format)?;
    let channels = params.channels.as_ref().ok_or(Error::Format)?.count() as u16;
    let limit = sample_limit(rate, channels)?;
    let id = track.id;
    let frames = track.num_frames;
    if frames.is_some_and(|n| n > u64::from(rate) * MAX_SECONDS as u64) {
        return Err(Error::Limit);
    }
    let opts = AudioDecoderOptions::default().verify(true);
    let mut decoder = symphonia::default::get_codecs()
        .make_audio_decoder(params, &opts)
        .map_err(|_| Error::Format)?;
    let mut samples = Vec::new();
    while let Some(packet) = reader.next_packet().map_err(|_| Error::Format)? {
        if packet.track_id != id {
            return Err(Error::Format);
        }
        let buffer = decoder.decode(&packet).map_err(|_| Error::Format)?;
        if buffer.spec().rate() != rate || buffer.num_planes() != usize::from(channels) {
            return Err(Error::Format);
        }
        let start = samples.len();
        let end = start + buffer.samples_interleaved();
        if end > limit {
            return Err(Error::Limit);
        }
        // 不按不可信的头部长度预分配；扩容也不超过当前音频布局的上限。
        if end > samples.capacity() {
            let capacity = end.max(samples.capacity() * 2).min(limit);
            samples.reserve_exact(capacity - start);
        }
        samples.resize(end, 0.0_f32);
        buffer.copy_to_slice_interleaved(&mut samples[start..]);
        if samples[start..].iter().any(|s| !s.is_finite()) {
            return Err(Error::Format);
        }
    }
    if decoder.finalize().verify_ok == Some(false)
        || (codec == CODEC_ID_FLAC
            && frames.is_some_and(|n| samples.len() != n as usize * usize::from(channels)))
    {
        return Err(Error::Format);
    }
    if samples.is_empty() {
        return Err(Error::Empty);
    }
    Ok(Pcm {
        samples,
        channels,
        rate,
    })
}

// 只接受 MPEG-1/2 Layer III。先剥离有界的 ID3 标签并核对每帧布局，避免
// 解码器重新同步时跳过首帧、跨格式拼接，或把尾部的 APE 标签当作音频。
fn mp3_payload(mut bytes: &[u8]) -> Result<&[u8], Error> {
    if bytes.starts_with(b"ID3") {
        let header = bytes.first_chunk::<10>().ok_or(Error::Format)?;
        if !(2..=4).contains(&header[3]) {
            return Err(Error::Format);
        }
        let mut size = 0;
        for &byte in &header[6..] {
            if byte >= 128 {
                return Err(Error::Format);
            }
            size = (size << 7) | usize::from(byte);
        }
        size += if header[3] == 4 && header[5] & 0x10 != 0 {
            20
        } else {
            10
        };
        if size > MAX_HEADER {
            return Err(Error::Limit);
        }
        bytes = bytes.get(size..).ok_or(Error::Format)?;
    }
    if bytes
        .last_chunk::<128>()
        .is_some_and(|tag| tag.starts_with(b"TAG"))
    {
        bytes = &bytes[..bytes.len() - 128];
    }
    let mut layout = None;
    let mut samples = 0;
    let mut offset = 0;
    while let Some(&[sync, flags, bitrate, mode]) = bytes[offset..].first_chunk::<4>() {
        let index = usize::from(bitrate >> 4);
        let frequency = usize::from((bitrate >> 2) & 3);
        if sync != 0xff
            || !matches!(flags & 0xfe, 0xfa | 0xf2)
            || !matches!(index, 1..=14)
            || frequency == 3
        {
            break;
        }
        let mut rate = [44_100, 48_000, 32_000][frequency];
        let (kbps, count) = if flags & 8 != 0 {
            (
                [
                    0, 32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320,
                ][index],
                1152,
            )
        } else {
            rate /= 2;
            (
                [0, 8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160][index],
                576,
            )
        };
        let size = count * 125 * kbps / rate + usize::from((bitrate >> 1) & 1);
        if size > bytes.len() - offset {
            break;
        }
        let current = (rate, mode >> 6 == 3);
        if layout.replace(current).is_some_and(|old| old != current) {
            return Err(Error::Format);
        }
        samples += count;
        if samples > rate * MAX_SECONDS {
            return Err(Error::Limit);
        }
        offset += size;
    }
    if offset == 0 {
        return Err(Error::Format);
    }
    Ok(&bytes[..offset])
}
