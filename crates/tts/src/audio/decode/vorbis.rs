use symphonia::core::io::{BitReaderRtl, ReadBitsRtl};

use super::{Error, MAX_HEADER, MAX_SECONDS, sample_limit};

// 只接受单一连续的 Vorbis 逻辑流。先核对页序号、包长与时间戳；页校验和、
// 各音频包的熵解码与声道映射交给 Symphonia。
pub(super) fn validate(mut bytes: &[u8]) -> Result<(), Error> {
    let mut serial = [0; 4];
    let mut sequence = 0;
    let mut packets = 0;
    let mut pending = 0;
    let mut continued = Vec::new();
    let mut limit = 0;
    let mut ended = false;
    while !bytes.is_empty() {
        let page = bytes.first_chunk::<27>().ok_or(Error::Format)?;
        let flags = page[5];
        if ended
            || &page[..5] != b"OggS\0"
            || (flags & 2 != 0) != (sequence == 0)
            || (flags & 1 != 0) != (pending != 0)
            || flags & !7 != 0
        {
            return Err(Error::Format);
        }
        if sequence == 0 {
            serial.copy_from_slice(&page[14..18]);
        }
        if page[14..18] != serial
            || u32::from_le_bytes(page[18..22].try_into().unwrap()) != sequence
        {
            return Err(Error::Format);
        }
        sequence += 1;
        let mut offset = 27 + usize::from(page[26]);
        let lengths = bytes.get(27..offset).ok_or(Error::Format)?;
        let mut start = offset;
        for &length in lengths {
            let length = usize::from(length);
            offset += length;
            pending += length;
            if pending > MAX_HEADER {
                return Err(Error::Limit);
            }
            if offset > bytes.len() {
                return Err(Error::Format);
            }
            if length == 255 {
                continue;
            }
            if packets < 3 {
                let part = &bytes[start..offset];
                let packet = if continued.is_empty() {
                    part
                } else {
                    continued.extend_from_slice(part);
                    &continued
                };
                match packets {
                    0 if packet.len() == 30 && packet.starts_with(b"\x01vorbis") => {
                        let rate = u32::from_le_bytes(packet[12..16].try_into().unwrap());
                        sample_limit(rate, u16::from(packet[11]))?;
                        limit = u64::from(rate) * MAX_SECONDS as u64;
                    }
                    1 if packet.starts_with(b"\x03vorbis")
                        && packet.last().is_some_and(|v| v & 1 == 1) => {}
                    2 if packet.starts_with(b"\x05vorbis")
                        && codebooks(&packet[7..]).map_err(|_| Error::Format)? => {}
                    _ => return Err(Error::Format),
                }
                continued.clear();
            }
            packets += 1;
            start = offset;
            pending = 0;
        }
        if packets < 3 && pending != 0 {
            continued.extend_from_slice(&bytes[start..offset]);
        }
        let granule = u64::from_le_bytes(page[6..14].try_into().unwrap());
        if granule != u64::MAX && granule > limit {
            return Err(Error::Limit);
        }
        ended = flags & 4 != 0;
        bytes = &bytes[offset..];
    }
    if !ended || pending != 0 || packets < 4 {
        return Err(Error::Format);
    }
    Ok(())
}

// 单个码本的压缩数据很短，展开后却可能有数百万个浮点值。解码前按
// 所有码本合计 32 MiB 限制码字、索引和向量表，避免按不可信维度分配。
fn codebooks(data: &[u8]) -> std::io::Result<bool> {
    let mut bits = BitReaderRtl::new(data);
    let mut budget = 32 << 20;
    for _ in 0..=bits.read_bits_leq32(8)? {
        if bits.read_bits_leq32(24)? != 0x564342 {
            return Ok(false);
        }
        let dimension = bits.read_bits_leq32(16)?;
        let entries = bits.read_bits_leq32(24)?;
        if !(1..=32).contains(&dimension)
            || !(1..=131_072).contains(&entries)
            || entries * 9 > budget
        {
            return Ok(false);
        }
        budget -= entries * 9;
        if bits.read_bool()? {
            let mut length = bits.read_bits_leq32(5)? + 1;
            let mut remaining = entries;
            while remaining > 0 {
                let count = bits.read_bits_leq32(remaining.ilog2() + 1)?;
                if length > 32 || count > remaining {
                    return Ok(false);
                }
                remaining -= count;
                length += 1;
            }
        } else if bits.read_bool()? {
            for _ in 0..entries {
                if bits.read_bool()? {
                    bits.ignore_bits(5)?;
                }
            }
        } else {
            bits.ignore_bits(entries * 5)?;
        }
        let values = dimension * entries;
        let multiplicands = match bits.read_bits_leq32(4)? {
            0 => continue,
            1 => {
                let n = (entries as f32).powf(1.0 / dimension as f32) as u32;
                if n.checked_pow(dimension).is_none_or(|p| p > entries)
                    || (n + 1).checked_pow(dimension).is_none_or(|p| p <= entries)
                {
                    return Ok(false);
                }
                n
            }
            2 => values,
            _ => return Ok(false),
        };
        let cost = 4 * (values + multiplicands);
        if cost > budget {
            return Ok(false);
        }
        budget -= cost;
        bits.ignore_bits(64)?;
        let width = bits.read_bits_leq32(4)? + 1;
        bits.ignore_bits(1 + width * multiplicands)?;
    }
    Ok(true)
}
