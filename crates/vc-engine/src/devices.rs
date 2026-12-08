//! `devices` subcommand: enumerate active WASAPI capture and render endpoints.

use vc_audio_io::device;

pub fn print_devices() {
    match device::enumerate_active() {
        Ok(list) => {
            println!("devices active={}", list.len());
            for endpoint in &list {
                println!(
                    "{:?}\t{}\t{} Hz\t{} ch\tdefault={}\tid={}",
                    endpoint.flow,
                    endpoint.name,
                    endpoint.sample_rate,
                    endpoint.channels,
                    endpoint.is_default,
                    endpoint.id
                );
            }
        }
        Err(error) => println!("devices enumeration failed: {error}"),
    }
}
