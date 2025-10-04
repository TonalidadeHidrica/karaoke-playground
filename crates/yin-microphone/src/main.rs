use std::{collections::VecDeque, sync::mpsc};

use anyhow::Context;
use cpal::{
    InputCallbackInfo,
    traits::{DeviceTrait, HostTrait, StreamTrait},
};
use itertools::Itertools;
use pitch_detection::detector::{PitchDetector, mcleod::McLeodDetector, yin::YINDetector};

fn main() -> anyhow::Result<()> {
    let size = 4096;
    let mut detector = YINDetector::new(size, 0);

    let host = cpal::default_host();
    let input_device = host
        .default_input_device()
        .context("Failed to open an input device")?;
    println!("Using input device: \"{}\"", input_device.name()?);

    let config: cpal::SupportedStreamConfig = input_device.default_input_config()?;
    println!("Using input format: {config:?}");
    let config = config.into();
    println!("Using input format: {config:?}");

    let (input_tx, input_rx) = mpsc::channel();

    let input_data_fn = move |data: &[f32], _info: &InputCallbackInfo| {
        // println!("Read data: {info:?}, data length: {}", data.len());
        if let Err(e) = input_tx.send(data.to_owned()) {
            println!("Send error: {e}");
        }
    };
    let err_fn = |err: cpal::StreamError| {
        println!("An error occurred on stream: {err}");
    };
    let input_stream = input_device.build_input_stream(&config, input_data_fn, err_fn, None)?;
    input_stream.play()?;

    let mut buffer = VecDeque::new();
    while let Ok(data) = input_rx.recv() {
        buffer.extend(data.iter().tuples().map(|(w, x, y, z)| w + x + y + z));
        while buffer.len() >= size {
            let waveform = buffer.drain(..size).collect_vec();
            let res = detector.get_pitch(&waveform, config.sample_rate.0 as usize, 0.15, 0.8);
            println!(
                "{:?}{:100}",
                res.map(|x| format!("frequency = {} Hz, clarity = {}", x.frequency, x.clarity)),
                "",
            );
        }
    }

    Ok(())
}
