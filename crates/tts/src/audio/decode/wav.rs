use super::{Error, Pcm, sample_limit};

fn word(bytes: &[u8]) -> u16 {
    u16::from_le_bytes([bytes[0], bytes[1]])
}

fn dword(bytes: &[u8]) -> u32 {
    u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])
}

// 有些服务端无法预知流长，RIFF 和 data 的长度会使用占位值；只容许
// data 块超出实长，末尾不完整的采样帧不参与解码。
pub(super) fn decode(bytes: &[u8]) -> Result<Pcm, Error> {
    if bytes.get(8..12) != Some(b"WAVE") {
        return Err(Error::Format);
    }
    let size = dword(&bytes[4..]) as usize;
    let end = if size >= 4 {
        size.saturating_add(8).min(bytes.len())
    } else {
        bytes.len()
    };
    let mut rest = &bytes[12..end];
    let mut format = None;
    let mut data = None;
    let mut truncated = false;
    while let Some(header) = rest.first_chunk::<8>() {
        let size = dword(&header[4..]) as usize;
        rest = &rest[8..];
        if size > rest.len() {
            if &header[..4] != b"data" {
                return Err(Error::Format);
            }
            truncated = true;
        }
        let payload = &rest[..size.min(rest.len())];
        match &header[..4] {
            b"fmt " if format.is_none() => format = Some(payload),
            b"data" if data.is_none() => data = Some(payload),
            b"fmt " | b"data" => return Err(Error::Format),
            _ => (),
        }
        rest = rest
            .get(payload.len() + (payload.len() & 1)..)
            .unwrap_or_default();
    }
    let fmt = format.filter(|f| f.len() >= 16).ok_or(Error::Format)?;
    let mut data = data.ok_or(Error::Format)?;
    let channels = word(&fmt[2..]);
    let rate = dword(&fmt[4..]);
    let limit = sample_limit(rate, channels)?;
    let block = usize::from(word(&fmt[12..]));
    let bits = word(&fmt[14..]);
    let mut encoding = word(fmt);
    if encoding == 0xfffe {
        const GUID_TAIL: [u8; 14] = [0, 0, 0, 0, 0x10, 0, 0x80, 0, 0, 0xaa, 0, 0x38, 0x9b, 0x71];
        if fmt.len() < 40
            || word(&fmt[16..]) < 22
            || word(&fmt[18..]) != bits
            || fmt[26..40] != GUID_TAIL
        {
            return Err(Error::Format);
        }
        let mask = dword(&fmt[20..]);
        if mask != 0 && !matches!((channels, mask), (1, 4) | (2, 3)) {
            return Err(Error::Format);
        }
        encoding = word(&fmt[24..]);
    }
    let width = usize::from(bits / 8);
    if !matches!((encoding, bits), (1, 8 | 16 | 24 | 32) | (3, 32 | 64))
        || block != width * usize::from(channels)
        || dword(&fmt[8..]) != rate * block as u32
    {
        return Err(Error::Format);
    }
    if truncated {
        data = &data[..data.len() / block * block];
    }
    if !data.len().is_multiple_of(block) {
        return Err(Error::Format);
    }
    if data.is_empty() {
        return Err(Error::Empty);
    }
    if data.len() / width > limit {
        return Err(Error::Limit);
    }
    let samples = match (encoding, bits) {
        (1, 8) => data
            .iter()
            .map(|&x| (f32::from(x) - 128.0) / 128.0)
            .collect(),
        (1, 16) => data
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&x| f32::from(i16::from_le_bytes(x)) / 32768.0)
            .collect(),
        (1, 24) => data
            .as_chunks::<3>()
            .0
            .iter()
            .map(|&[a, b, c]| i32::from_le_bytes([0, a, b, c]) as f32 / 2147483648.0)
            .collect(),
        (1, 32) => data
            .as_chunks::<4>()
            .0
            .iter()
            .map(|&x| i32::from_le_bytes(x) as f32 / 2147483648.0)
            .collect(),
        (3, 32) => floats(
            data.as_chunks::<4>()
                .0
                .iter()
                .map(|&x| f64::from(f32::from_le_bytes(x))),
        )?,
        (3, 64) => floats(
            data.as_chunks::<8>()
                .0
                .iter()
                .map(|&x| f64::from_le_bytes(x)),
        )?,
        _ => unreachable!(),
    };
    Ok(Pcm {
        samples,
        channels,
        rate,
    })
}

fn floats(input: impl ExactSizeIterator<Item = f64>) -> Result<Vec<f32>, Error> {
    let mut samples = Vec::with_capacity(input.len());
    for value in input {
        if !value.is_finite() {
            return Err(Error::Format);
        }
        samples.push(value.clamp(-1.0, 1.0) as f32);
    }
    Ok(samples)
}
