//! Block decoders. Bound both the compressed working set and the packet
//! presented to the mixer, even for a multi-second Monkey's Audio frame.
use super::{
    AudioInfo, File, Read, ReplayGainInfo, Result, Seek, SeekFrom, SeekLanding, VoxError, parse_rg,
};
use ape_decoder::ApeDecoder;
use symphonia::core::codecs::audio::well_known::{CODEC_ID_MONKEYS_AUDIO, CODEC_ID_WAVPACK};
use wavicle::BlockHeader;

const PACKET: usize = 1024;
const MAX_BLOCKS: usize = 1_000_000;

fn invalid() -> VoxError {
    VoxError::Decoder("Invalid or unsupported lossless audio".into())
}
fn decode<T>(f: impl FnOnce() -> Result<T>) -> Result<T> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).map_err(|_| invalid())?
}

struct WavPack {
    file: File,
    offsets: Vec<(u64, u64)>,
    end: u64,
}

impl WavPack {
    fn header(&mut self, offset: u64) -> Result<BlockHeader> {
        let mut header = [0; 32];
        self.file
            .seek(SeekFrom::Start(offset))
            .and_then(|_| self.file.read_exact(&mut header))
            .map_err(|_| invalid())?;
        let h = BlockHeader::parse(&header).map_err(|_| invalid())?;
        if offset + h.block_len() as u64 > self.end
            || h.block_samples == 0
            || !h.flags.initial_block()
            || !h.flags.final_block()
        {
            return Err(invalid());
        }
        Ok(h)
    }
    fn block(&mut self, frame: u64) -> Result<(u64, wavicle::DecodedStream)> {
        let mut index = self
            .offsets
            .partition_point(|&(start, _)| start <= frame)
            .saturating_sub(1);
        loop {
            let (start, offset) = self.offsets[index];
            let h = self.header(offset)?;
            if h.block_index != start {
                return Err(invalid());
            }
            let next = start + u64::from(h.block_samples);
            if index + 1 == self.offsets.len() {
                if self.offsets.len() >= MAX_BLOCKS {
                    return Err(invalid());
                }
                self.offsets.push((next, offset + h.block_len() as u64));
            }
            if frame < next {
                let mut block = vec![0; h.block_len()];
                self.file
                    .seek(SeekFrom::Start(offset))
                    .and_then(|_| self.file.read_exact(&mut block))
                    .map_err(|_| invalid())?;
                let data =
                    wavicle::decode_stream(&block).map_err(|e| VoxError::Decoder(e.to_string()))?;
                if data.samples.len() != h.block_samples as usize * data.channels as usize {
                    return Err(invalid());
                }
                return Ok((start, data));
            }
            index += 1;
        }
    }
}

enum Codec {
    Wv(WavPack),
    Ape(Box<ApeDecoder<File>>),
}
pub(super) struct Stream {
    pub path: String,
    pub position: u64,
    total: u64,
    codec: Codec,
    rate: u32,
    channels: usize,
    start: u64,
    pcm: Vec<f32>,
}

// Only read APEv2 fields after checking the tag budget. The artwork itself
// belongs to the separate thumbnail pipeline.
fn tags(file: &mut File, size: u64) -> ReplayGainInfo {
    let mut footer = [0; 32];
    let tag = (|| {
        let mut end = size;
        if size >= 128 {
            file.seek(SeekFrom::End(-128)).ok()?;
            file.read_exact(&mut footer[..3]).ok()?;
            if &footer[..3] == b"TAG" {
                end -= 128
            }
        }
        file.seek(SeekFrom::Start(end.checked_sub(32)?)).ok()?;
        file.read_exact(&mut footer).ok()?;
        if &footer[..8] != b"APETAGEX"
            || u32::from_le_bytes(footer[12..16].try_into().ok()?) > 8 * 1024 * 1024
        {
            return None;
        }
        ape_decoder::read_tag(file).ok().flatten()
    })();
    let value = |key: &str| tag.as_ref()?.get(key).and_then(parse_rg);
    ReplayGainInfo {
        track_gain_db: value("REPLAYGAIN_TRACK_GAIN").filter(|v| v.abs() <= 60.),
        track_peak: value("REPLAYGAIN_TRACK_PEAK"),
        album_gain_db: value("REPLAYGAIN_ALBUM_GAIN").filter(|v| v.abs() <= 60.),
        album_peak: value("REPLAYGAIN_ALBUM_PEAK"),
    }
}

impl Stream {
    pub fn open(path: &str, wv: bool) -> Result<(Self, AudioInfo)> {
        decode(|| {
            let mut file = File::open(path).map_err(|_| VoxError::FileOpen(path.into()))?;
            let metadata = file.metadata().map_err(|_| invalid())?;
            if !metadata.is_file() {
                return Err(invalid());
            }
            let end = metadata.len();
            let replaygain = tags(&mut file, end);
            file.rewind().map_err(|_| invalid())?;
            let (codec, rate, channels, total, pcm) = if wv {
                let mut w = WavPack {
                    file,
                    offsets: vec![(0, 0)],
                    end,
                };
                let total = w.header(0)?.total_samples.ok_or_else(invalid)?;
                let (_, first) = w.block(0)?;
                let rate = first.sample_rate;
                let channels = first.channels as usize;
                (Codec::Wv(w), rate, channels, total, wv_samples(first)?)
            } else {
                let ape = ApeDecoder::new(file).map_err(|e| VoxError::Decoder(e.to_string()))?;
                let info = ape.info();
                if info.total_frames == 0
                    || info.total_frames as usize > MAX_BLOCKS
                    || ape.file_info().seek_table.len() < info.total_frames as usize
                    || !(1..=1_179_648).contains(&info.blocks_per_frame)
                    || !(1..=info.blocks_per_frame).contains(&info.final_frame_blocks)
                    || !matches!(info.bits_per_sample, 8 | 16 | 24 | 32)
                    || info.is_floating_point
                    || info.total_samples
                        != u64::from(info.total_frames - 1) * u64::from(info.blocks_per_frame)
                            + u64::from(info.final_frame_blocks)
                {
                    return Err(invalid());
                }
                let (rate, ch, total) =
                    (info.sample_rate, info.channels as usize, info.total_samples);
                (Codec::Ape(Box::new(ape)), rate, ch, total, Vec::new())
            };
            if !(1..=8).contains(&channels)
                || !(1000..=384000).contains(&rate)
                || total == 0
                || total > u64::from(rate) * 86400
                || pcm.len() as u64 > total * channels as u64
            {
                return Err(invalid());
            }
            let info = AudioInfo {
                sample_rate: rate,
                channels,
                n_frames: Some(total),
                codec: if wv {
                    CODEC_ID_WAVPACK
                } else {
                    CODEC_ID_MONKEYS_AUDIO
                },
                replaygain,
            };
            Ok((
                Self {
                    path: path.into(),
                    position: 0,
                    total,
                    codec,
                    rate,
                    channels,
                    start: 0,
                    pcm,
                },
                info,
            ))
        })
    }
    fn refill(&mut self) -> Result<()> {
        let (start, pcm) = match &mut self.codec {
            Codec::Wv(w) => {
                let (start, data) = w.block(self.position)?;
                if data.sample_rate != self.rate || data.channels as usize != self.channels {
                    return Err(invalid());
                }
                (start, wv_samples(data)?)
            }
            Codec::Ape(ape) => {
                let frames = u64::from(ape.info().blocks_per_frame);
                let index = (self.position / frames) as u32;
                let file = ape.file_info();
                let offset = file.seek_byte(index);
                if offset < file.seek_byte(0)
                    || offset >= file.file_bytes
                    || (index + 1 < ape.total_frames() && file.seek_byte(index + 1) <= offset)
                    || !(1..=16 * 1024 * 1024).contains(&file.frame_byte_count(index))
                {
                    return Err(invalid());
                }
                let data = ape
                    .decode_frame(index)
                    .map_err(|e| VoxError::Decoder(e.to_string()))?;
                let width = ape.info().bytes_per_sample as usize;
                if data.len() != ape.info().frame_samples(index) as usize * self.channels * width
                    || !(1..=4).contains(&width)
                {
                    return Err(invalid());
                }
                let mut pcm = Vec::with_capacity(data.len() / width);
                for bytes in data.chunks_exact(width) {
                    let sample = match bytes {
                        [a] => (*a as i32 - 128) << 24,
                        [a, b] => i32::from_le_bytes([0, 0, *a, *b]),
                        [a, b, c] => i32::from_le_bytes([0, *a, *b, *c]),
                        [a, b, c, d] => i32::from_le_bytes([*a, *b, *c, *d]),
                        _ => return Err(invalid()),
                    };
                    pcm.push(sample as f32 / 2147483648.);
                }
                (u64::from(index) * frames, pcm)
            }
        };
        self.start = start;
        self.pcm = pcm;
        Ok(())
    }
    pub fn next_packet(&mut self) -> Result<Option<&[f32]>> {
        if self.position >= self.total {
            return Ok(None);
        }
        if self.position < self.start
            || self.position - self.start >= (self.pcm.len() / self.channels) as u64
        {
            decode(|| self.refill())?;
        }
        let index =
            (self.position.checked_sub(self.start).ok_or_else(invalid)?) as usize * self.channels;
        let count = (self.pcm.len().saturating_sub(index) / self.channels)
            .min(PACKET)
            .min((self.total - self.position) as usize);
        if count == 0 {
            return Err(invalid());
        }
        self.position += count as u64;
        Ok(Some(&self.pcm[index..index + count * self.channels]))
    }
    pub fn skip(&mut self, frames: u64) -> Result<u64> {
        let n = (self.total - self.position).min(frames);
        self.position += n;
        Ok(n)
    }
    pub fn seek(&mut self, seconds: f64) -> Result<SeekLanding> {
        if !seconds.is_finite() || seconds < 0. {
            return Err(VoxError::Seek("Invalid position".into()));
        }
        self.position = ((seconds * self.rate as f64).round() as u64).min(self.total);
        Ok(SeekLanding::linear(self.position as f64 / self.rate as f64))
    }
}

fn wv_samples(data: wavicle::DecodedStream) -> Result<Vec<f32>> {
    if !matches!(data.bits_per_sample, 16 | 24 | 32) {
        return Err(invalid());
    }
    let scale = 2f32.powi(1 - data.bits_per_sample as i32);
    data.samples
        .into_iter()
        .map(|s| {
            let v = if data.is_float {
                f32::from_bits(s as u32)
            } else {
                s as f32 * scale
            };
            if v.is_finite() {
                Ok(v.clamp(-1., 1.))
            } else {
                Err(invalid())
            }
        })
        .collect()
}
