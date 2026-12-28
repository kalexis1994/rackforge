//! Reproduces the desktop engine's exact stream-opening path against the
//! selected ASIO driver. Run with the app closed. Optional arguments are
//! a device name substring (default Focusrite) and a fixed buffer size.

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{BufferSize, SampleFormat};

fn main() {
    let mut args = std::env::args().skip(1);
    let target = args.next().unwrap_or_else(|| "Focusrite".to_owned());
    let buffer = args.next().map_or(BufferSize::Default, |value| {
        BufferSize::Fixed(value.parse().expect("expected a frame count"))
    });
    let target_rates = [44_100u32, 48_000u32];
    let host_id = cpal::available_hosts()
        .into_iter()
        .find(|host| host.name() == "ASIO")
        .expect("ASIO backend missing from this build");
    let host = cpal::host_from_id(host_id).expect("opening ASIO backend");
    let device = host
        .output_devices()
        .expect("enumerating ASIO outputs")
        .find(|device| {
            device
                .name()
                .map(|name| name.contains(&target))
                .unwrap_or(false)
        })
        .unwrap_or_else(|| panic!("no matching ASIO device for {target}"));
    println!("device: {}", device.name().unwrap());
    for rate in target_rates {
        let supported = device
            .supported_output_configs()
            .expect("supported configs")
            .filter(|config| {
                config.min_sample_rate().0 <= rate && rate <= config.max_sample_rate().0
            })
            .max_by_key(|config| {
                (
                    config.channels() >= 2,
                    config.sample_format() == SampleFormat::F32,
                    std::cmp::Reverse(config.channels()),
                )
            });
        let Some(supported) = supported else {
            println!("{rate} Hz: no matching config");
            continue;
        };
        let sample_format = supported.sample_format();
        let mut config: cpal::StreamConfig =
            supported.with_sample_rate(cpal::SampleRate(rate)).into();
        config.buffer_size = buffer;
        println!(
            "{rate} Hz: trying {} ch, {:?}, buffer {buffer:?}",
            config.channels, sample_format
        );
        match device.build_output_stream_raw(
            &config,
            sample_format,
            move |data, _| {
                if let Some(out) = data.as_slice_mut::<i32>() {
                    out.fill(0);
                } else if let Some(out) = data.as_slice_mut::<f32>() {
                    out.fill(0.0);
                }
            },
            |error| eprintln!("   stream error: {error}"),
            None,
        ) {
            Ok(stream) => match stream.play() {
                Ok(()) => {
                    std::thread::sleep(std::time::Duration::from_millis(400));
                    println!("   RAW STREAM OK");
                    drop(stream);
                }
                Err(error) => println!("   play() FAILED: {error}"),
            },
            Err(error) => println!("   build_output_stream_raw FAILED: {error}"),
        }
    }
}
