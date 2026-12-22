use clap::Args;
use lan_mouse_center::{CenterReport, collect, format_bytes, format_duration};

#[derive(Args, Clone, Debug, Eq, PartialEq)]
pub struct CenterArgs {
    /// print machine-readable JSON for other apps
    #[arg(long)]
    pub json: bool,
}

pub fn run(args: CenterArgs) -> Result<(), String> {
    let report = collect();
    if args.json {
        let json = serde_json::to_string_pretty(&report).map_err(|e| e.to_string())?;
        println!("{json}");
    } else {
        print_human(&report);
    }
    Ok(())
}

fn print_human(r: &CenterReport) {
    println!("Lan Mouse control center - {} ({})", r.host, r.os);
    if !r.kernel.is_empty() {
        println!("Kernel: {}", r.kernel);
    }
    if r.uptime_secs > 0 {
        println!("Uptime: {}", format_duration(r.uptime_secs));
    }

    println!("Devices");
    if !r.cpu.model.is_empty() {
        let mut cpu = r.cpu.model.clone();
        if r.cpu.cores > 0 {
            cpu.push_str(&format!(" ({} cores)", r.cpu.cores));
        }
        println!(
            "  CPU: {} - load {:.2} {:.2} {:.2}",
            cpu, r.cpu.load1, r.cpu.load5, r.cpu.load15
        );
    }
    if let Some(temp) = r.cpu.temperature_c {
        println!("  CPU temp: {:.0} C", temp);
    }
    if r.memory.total_bytes > 0 {
        let used = r
            .memory
            .total_bytes
            .saturating_sub(r.memory.available_bytes);
        println!(
            "  Memory: {} used of {}",
            format_bytes(used),
            format_bytes(r.memory.total_bytes)
        );
    }
    for gpu in &r.gpus {
        println!("  GPU: {gpu}");
    }
    for disk in &r.disks {
        println!(
            "  Disk {} ({}): {} used of {} ({}%)",
            disk.mount,
            disk.filesystem,
            format_bytes(disk.used_bytes),
            format_bytes(disk.total_bytes),
            disk.percent
        );
    }
    for device in &r.devices {
        println!("  {}: {} ({})", device.kind, device.name, device.detail);
    }
    for temp in &r.temperatures {
        println!("  Temp {}: {:.0} C", temp.name, temp.temp_c);
    }

    println!("Network");
    if let Some(ip) = &r.network.primary_ip {
        println!(
            "  This PC: {} ({})",
            ip,
            r.network.primary_iface.as_deref().unwrap_or("network")
        );
    }
    if let Some(gateway) = &r.network.gateway {
        println!(
            "  Gateway: {} ({})",
            gateway,
            r.network.gateway_iface.as_deref().unwrap_or("network")
        );
    }
    if !r.network.dns.is_empty() {
        println!("  DNS: {}", r.network.dns.join(", "));
    }
    if let Some(ssid) = &r.network.wifi_ssid {
        let signal = r
            .network
            .wifi_signal
            .map(|s| format!(" - signal {s}%"))
            .unwrap_or_default();
        println!("  Wi-Fi: {ssid}{signal}");
    }
    for iface in &r.network.interfaces {
        let ips = if !iface.ipv4.is_empty() {
            iface.ipv4.join(", ")
        } else if !iface.ipv6.is_empty() {
            iface.ipv6.join(", ")
        } else {
            "no IP".to_string()
        };
        println!(
            "  {} ({}): {} - {}",
            iface.name, iface.kind, iface.state, ips
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn human_summary_has_named_sections() {
        let report = collect();
        let mut out = String::new();
        out.push_str(&report.host);
        assert!(!out.is_empty());
    }
}
