//! scrcpy ses paketleri: kare başlığı ve Opus / AAC / FLAC çözümü.
//! Platformdan bağımsızdır.

use std::io::{self, Read};

use anyhow::{anyhow, bail, ensure, Result};
use symphonia_bundle_flac::FlacDecoder;
use symphonia_codec_aac::AacDecoder;
use symphonia_core::audio::{Channels, SampleBuffer};
use symphonia_core::codecs::{
    CodecParameters, CodecType, Decoder as _, DecoderOptions, CODEC_TYPE_AAC, CODEC_TYPE_FLAC,
};
use symphonia_core::formats::Packet;

/// scrcpy 5.2 `Streamer`: yapılandırma paketi bayrağı.
const FLAG_CONFIG: u64 = 1 << 62;
const MAX_PACKET: usize = 1 << 20;
/// Opus'un en uzun paketi: 120 ms (48 kHz).
const OPUS_MAX_FRAMES: usize = 5760;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Codec {
    Opus,
    Aac,
    Flac,
    Raw,
}

impl Codec {
    /// Sunucunun `audio_codec=` değeri.
    pub fn name(self) -> &'static str {
        match self {
            Self::Opus => "opus",
            Self::Aac => "aac",
            Self::Flac => "flac",
            Self::Raw => "raw",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Opus => "Opus",
            Self::Aac => "AAC",
            Self::Flac => "FLAC",
            Self::Raw => "RAW",
        }
    }

    /// Ses başlığındaki 4 baytlık kimlik.
    pub fn id(self) -> [u8; 4] {
        match self {
            Self::Opus => *b"opus",
            Self::Aac => *b"\0aac",
            Self::Flac => *b"flac",
            Self::Raw => *b"\0raw",
        }
    }
}

/// `send_frame_meta=true` paketi: 8 bayt zaman/bayrak, 4 bayt uzunluk, veri.
/// true: yapılandırma paketi.
pub fn read_packet(input: &mut impl Read, data: &mut Vec<u8>) -> io::Result<bool> {
    let mut header = [0u8; 12];
    input.read_exact(&mut header)?;
    let mut flags = [0u8; 8];
    flags.copy_from_slice(&header[..8]);
    let length = u32::from_be_bytes([header[8], header[9], header[10], header[11]]) as usize;
    if length > MAX_PACKET {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "ses paketi çok büyük",
        ));
    }
    data.resize(length, 0);
    input.read_exact(data)?;
    Ok(u64::from_be_bytes(flags) & FLAG_CONFIG != 0)
}

struct Opus(*mut unsafe_libopus::OpusDecoder);

impl Drop for Opus {
    fn drop(&mut self) {
        // SAFETY: işaretçi opus_decoder_create'ten geldi.
        unsafe { unsafe_libopus::opus_decoder_destroy(self.0) }
    }
}

enum Inner {
    Opus(Opus, Vec<i16>),
    Symphonia(
        Box<dyn symphonia_core::codecs::Decoder>,
        Option<SampleBuffer<i16>>,
    ),
}

/// Çıkış her zaman iç içe stereo s16 (48 kHz).
pub struct Decoder(Inner);

impl Decoder {
    /// `config`: sunucunun yapılandırma paketi (AAC: ASC, FLAC: STREAMINFO).
    pub fn new(codec: Codec, config: &[u8]) -> Result<Self> {
        let params = |kind: CodecType| {
            let mut p = CodecParameters::new();
            p.for_codec(kind)
                .with_sample_rate(48_000)
                .with_channels(Channels::FRONT_LEFT | Channels::FRONT_RIGHT)
                .with_extra_data(config.into());
            p
        };
        let options = DecoderOptions::default();
        let inner = match codec {
            Codec::Opus => {
                let mut error = 0;
                // SAFETY: geçerli parametreler; hata kodu yerel değişkene yazılır.
                let state = unsafe { unsafe_libopus::opus_decoder_create(48_000, 2, &mut error) };
                ensure!(!state.is_null() && error == 0, "Opus: {error}");
                Inner::Opus(Opus(state), vec![0; OPUS_MAX_FRAMES * 2])
            }
            Codec::Aac => Inner::Symphonia(
                Box::new(AacDecoder::try_new(&params(CODEC_TYPE_AAC), &options)?),
                None,
            ),
            Codec::Flac => Inner::Symphonia(
                Box::new(FlacDecoder::try_new(&params(CODEC_TYPE_FLAC), &options)?),
                None,
            ),
            Codec::Raw => bail!("raw çözücü gerektirmez"),
        };
        Ok(Self(inner))
    }

    pub fn decode(&mut self, packet: &[u8]) -> Result<&[i16]> {
        match &mut self.0 {
            Inner::Opus(state, pcm) => {
                // SAFETY: `pcm`, istenen en uzun paketi alacak boyuttadır.
                let frames = unsafe {
                    unsafe_libopus::opus_decode(
                        state.0,
                        packet.as_ptr(),
                        i32::try_from(packet.len())?,
                        pcm.as_mut_ptr(),
                        OPUS_MAX_FRAMES as i32,
                        0,
                    )
                };
                let frames = usize::try_from(frames).map_err(|_| anyhow!("Opus: {frames}"))?;
                Ok(&pcm[..frames * 2])
            }
            Inner::Symphonia(decoder, buffer) => {
                let decoded = decoder.decode(&Packet::new_from_slice(0, 0, 0, packet))?;
                let spec = *decoded.spec();
                let capacity = decoded.capacity() as u64;
                if buffer
                    .as_ref()
                    .is_none_or(|b| b.capacity() < decoded.capacity() * spec.channels.count())
                {
                    *buffer = Some(SampleBuffer::new(capacity, spec));
                }
                let buffer = buffer.as_mut().ok_or_else(|| anyhow!("tampon yok"))?;
                buffer.copy_interleaved_ref(decoded);
                ensure!(spec.channels.count() == 2, "stereo olmayan ses");
                Ok(buffer.samples())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// ffmpeg ile üretilen 0,2 sn'lik 1 kHz sinüs: [u32 uzunluk][paket]...,
    /// ilk paket yapılandırma.
    fn check(codec: Codec, bytes: &[u8]) {
        let mut rest = bytes;
        let mut packets = Vec::new();
        while let Some((length, tail)) = rest.split_first_chunk::<4>() {
            let (packet, tail) = tail.split_at(u32::from_le_bytes(*length) as usize);
            packets.push(packet);
            rest = tail;
        }
        let mut decoder = Decoder::new(codec, packets[0]).unwrap();
        let mut pcm = Vec::new();
        for packet in &packets[1..] {
            pcm.extend_from_slice(decoder.decode(packet).unwrap());
        }
        // En az 0,19 sn stereo ve yarım genliğe yakın tepe.
        assert!(pcm.len() >= 18_000, "{codec:?}: {}", pcm.len());
        let peak = pcm.iter().map(|s| s.unsigned_abs()).max().unwrap();
        assert!((12_000..22_000).contains(&peak), "{codec:?}: {peak}");
    }

    #[test]
    fn decodes_opus() {
        check(Codec::Opus, include_bytes!("testdata/opus.bin"));
    }

    #[test]
    fn decodes_aac() {
        check(Codec::Aac, include_bytes!("testdata/aac.bin"));
    }

    #[test]
    fn decodes_flac() {
        check(Codec::Flac, include_bytes!("testdata/flac.bin"));
    }

    #[test]
    fn packet_header() {
        let mut stream: &[u8] = &[0x40, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 2, 7, 8, 9];
        let mut data = Vec::new();
        assert!(read_packet(&mut stream, &mut data).unwrap());
        assert_eq!(data, [7, 8]);
        assert!(read_packet(&mut stream, &mut data).is_err());
    }
}
