//! The microphone through cpal, as mono blocks at the device's own
//! rate.

use std::sync::mpsc::SyncSender;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

use crate::error::Error;

fn device_name(device: &cpal::Device) -> Option<String> {
    device
        .description()
        .ok()
        .map(|d| d.name().to_string())
        .filter(|n| !n.trim().is_empty())
}

/// The microphone called `name`, else the system's default.
fn find_input(name: Option<&str>) -> Option<cpal::Device> {
    let host = cpal::default_host();
    let chosen = name.and_then(|name| {
        host.input_devices()
            .ok()?
            .find(|d| device_name(d).as_deref() == Some(name))
    });
    chosen.or_else(|| host.default_input_device())
}

/// An open microphone: dropping it closes the stream. The stream may
/// not be `Send`, so keep this on the thread that opened it.
pub struct Mic {
    _stream: cpal::Stream,
    /// The device's name.
    pub name: String,
    /// The rate of the blocks, Hz.
    pub rate: u32,
}

impl Mic {
    /// Opens the microphone called `device` (the system's default
    /// when `None`, or when it is not connected). Each callback's
    /// samples, mixed to mono at [`Mic::rate`], are sent through
    /// `blocks`; a block that does not fit in the channel is dropped.
    pub fn open(
        device: Option<&str>,
        blocks: SyncSender<Vec<f32>>,
    ) -> Result<Mic, Error> {
        let device =
            find_input(device).ok_or(Error::NoInputDevice)?;
        let default = device
            .default_input_config()
            .map_err(|e| Error::Device(e.to_string()))?;
        let rate = default.sample_rate();
        let config = cpal::StreamConfig {
            channels: default.channels(),
            sample_rate: rate,
            buffer_size: cpal::BufferSize::Default,
        };
        let stream = match default.sample_format() {
            cpal::SampleFormat::F32 => {
                input_stream::<f32>(&device, config, blocks)
            }
            cpal::SampleFormat::I16 => {
                input_stream::<i16>(&device, config, blocks)
            }
            cpal::SampleFormat::I32 => {
                input_stream::<i32>(&device, config, blocks)
            }
            cpal::SampleFormat::U16 => {
                input_stream::<u16>(&device, config, blocks)
            }
            other => {
                return Err(Error::SampleFormat(other.to_string()));
            }
        }
        .map_err(|e| Error::Device(e.to_string()))?;
        stream.play().map_err(|e| Error::Device(e.to_string()))?;
        Ok(Mic {
            _stream: stream,
            name: device_name(&device).unwrap_or_default(),
            rate,
        })
    }
}

fn input_stream<T>(
    device: &cpal::Device,
    config: cpal::StreamConfig,
    blocks: SyncSender<Vec<f32>>,
) -> Result<cpal::Stream, cpal::Error>
where
    T: cpal::SizedSample,
    f32: cpal::FromSample<T>,
{
    use cpal::Sample;
    let channels = (config.channels as usize).max(1);
    device.build_input_stream(
        config,
        move |data: &[T], _: &cpal::InputCallbackInfo| {
            let _ = blocks.try_send(mix_to_mono(
                &data
                    .iter()
                    .map(|s| f32::from_sample(*s))
                    .collect::<Vec<_>>(),
                channels,
            ));
        },
        // The stream ends when the receiver does; a failed device
        // shows as blocks that stop.
        |_| {},
        None,
    )
}

/// The mean of each frame of `channels` interleaved samples.
pub fn mix_to_mono(data: &[f32], channels: usize) -> Vec<f32> {
    let channels = channels.max(1);
    data.chunks(channels)
        .map(|frame| frame.iter().sum::<f32>() / channels as f32)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn channels_are_averaged() {
        assert_eq!(mix_to_mono(&[1.0, 0.0, 0.5, 0.5], 2), [0.5, 0.5]);
        assert_eq!(mix_to_mono(&[0.25, 0.5], 1), [0.25, 0.5]);
        assert!(mix_to_mono(&[], 2).is_empty());
    }
}
