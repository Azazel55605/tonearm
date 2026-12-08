//! Lists ALSA playback devices and, with a device argument, checks whether it
//! opens in a format. Writes no audio, so it makes no sound.
//!
//! ```sh
//! cargo run -p tonearm-engine --example alsa-devices
//! cargo run -p tonearm-engine --example alsa-devices -- hw:CARD=Generic,DEV=0 96000 24
//! ```

#[cfg(target_os = "linux")]
fn main() {
    use tonearm_core::signal_path::{AudioFormat, SampleEncoding};
    use tonearm_engine::alsa::{AlsaOutput, devices};
    use tonearm_engine::{AudioOutput, OutputRequest};

    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(device) = args.first() else {
        for d in devices() {
            println!(
                "{} {:<40} {}",
                if d.direct { "direct " } else { "shared " },
                d.id,
                d.name
            );
        }
        return;
    };
    let rate = args.get(1).and_then(|v| v.parse().ok()).unwrap_or(44_100);
    let bits = args.get(2).and_then(|v| v.parse().ok()).unwrap_or(16);
    let format = AudioFormat {
        sample_rate: rate,
        bit_depth: bits,
        channels: 2,
        encoding: SampleEncoding::PcmInt,
    };
    match AlsaOutput::new(device.clone()).open(OutputRequest {
        format,
        exclusive: true,
    }) {
        Ok(session) => {
            let stage = session.signal_path_stage();
            println!("{} → {:?}", stage.summary, stage.effective_status());
            for p in &stage.properties {
                println!(
                    "  {:<14} configured {:<10} reported {}",
                    p.key,
                    p.configured.as_deref().unwrap_or("-"),
                    p.reported.as_deref().unwrap_or("not reported")
                );
            }
        }
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1);
        }
    }
}

#[cfg(not(target_os = "linux"))]
fn main() {
    eprintln!("ALSA is only available on Linux.");
}
