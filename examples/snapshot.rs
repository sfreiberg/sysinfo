// Take a look at the license at the top of the repository in the LICENSE file.

// Prints everything sysinfo reads, once, in raw units (bytes, MHz, seconds, °C), so it can be
// compared with the operating system's own tools.

use sysinfo::{Components, Disks, Networks, Product, System, Users};

fn main() {
    println!("== system");
    println!("name:             {:?}", System::name());
    println!("os_version:       {:?}", System::os_version());
    println!("long_os_version:  {:?}", System::long_os_version());
    println!("kernel_version:   {:?}", System::kernel_version());
    println!("host_name:        {:?}", System::host_name());
    println!("cpu_arch:         {:?}", System::cpu_arch());
    println!("physical_cores:   {:?}", System::physical_core_count());
    println!("boot_time:        {:?}", System::boot_time());
    println!("uptime:           {:?}", System::uptime());
    println!("load_average:     {:?}", System::load_average());
    println!("open_files_limit: {:?}", System::open_files_limit());

    println!("== product");
    println!("name:          {:?}", Product::name());
    println!("vendor_name:   {:?}", Product::vendor_name());
    println!("version:       {:?}", Product::version());
    println!("serial_number: {:?}", Product::serial_number());
    println!("uuid:          {:?}", Product::uuid());
    println!("family:        {:?}", Product::family());
    println!("sku:           {:?}", Product::stock_keeping_unit());

    let Ok(mut sys) = System::new_all() else {
        println!("System is not supported");
        return;
    };
    std::thread::sleep(sysinfo::MINIMUM_CPU_UPDATE_INTERVAL.max(std::time::Duration::from_secs(1)));
    sys.refresh_all();

    println!("== memory (bytes)");
    println!("total_memory:     {}", sys.total_memory());
    println!("used_memory:      {}", sys.used_memory());
    println!("free_memory:      {}", sys.free_memory());
    println!("available_memory: {}", sys.available_memory());
    println!("total_swap:       {}", sys.total_swap());
    println!("used_swap:        {}", sys.used_swap());
    println!("free_swap:        {}", sys.free_swap());

    println!("== cpus");
    println!("global usage: {:.1}%", sys.global_cpu_usage());
    for cpu in sys.cpus() {
        println!(
            "{}: usage {:.1}% frequency {} MHz vendor {:?} brand {:?}",
            cpu.name(),
            cpu.usage(),
            cpu.frequency(),
            cpu.vendor_id(),
            cpu.brand(),
        );
    }

    println!("== processes ({})", sys.processes().len());
    println!(
        "{:>6} {:>6} {:>6} {:>10} {:>10} {:>6} {:>8} {:>10} {:<10} {:<16} cmd / cwd / environ",
        "pid", "ppid", "uid", "vsz(KiB)", "rss(KiB)", "%cpu", "time(ms)", "start", "status", "name"
    );
    let mut processes: Vec<_> = sys.processes().values().collect();
    processes.sort_by_key(|p| p.pid());
    for p in processes {
        println!(
            "{:>6} {:>6} {:>6} {:>10} {:>10} {:>6.1} {:>8} {:>10} {:<10} {:<16} {:?} / {:?} / {} vars",
            p.pid().as_u32(),
            p.parent()
                .map(|p| p.as_u32().to_string())
                .unwrap_or_default(),
            p.user_id().map(|u| (**u).to_string()).unwrap_or_default(),
            p.virtual_memory() / 1024,
            p.memory() / 1024,
            p.cpu_usage(),
            p.accumulated_cpu_time(),
            p.start_time(),
            p.status().to_string(),
            p.name().to_string_lossy(),
            p.cmd(),
            p.cwd(),
            p.environ().len(),
        );
    }
    if let Some(p) = sysinfo::get_current_pid()
        .ok()
        .and_then(|pid| sys.process(pid))
    {
        println!(
            "this process: open_files {:?} open_files_limit {:?} exe {:?} root {:?} session {:?}",
            p.open_files(),
            p.open_files_limit(),
            p.exe(),
            p.root(),
            p.session_id(),
        );
    }

    println!("== disks");
    if let Ok(mut disks) = Disks::new_with_refreshed_list() {
        std::thread::sleep(std::time::Duration::from_secs(1));
        disks.refresh(true);
        for disk in disks.iter() {
            let usage = disk.usage();
            println!(
                "{:?} on {:?} ({:?}): total {} available {} (KiB: {} / {}) read_only {} removable {} kind {:?} read {} written {}",
                disk.name(),
                disk.mount_point(),
                disk.file_system(),
                disk.total_space(),
                disk.available_space(),
                disk.total_space() / 1024,
                disk.available_space() / 1024,
                disk.is_read_only(),
                disk.is_removable(),
                disk.kind(),
                usage.total_read_bytes,
                usage.total_written_bytes,
            );
        }
    }

    println!("== networks");
    if let Ok(networks) = Networks::new_with_refreshed_list() {
        let mut networks: Vec<_> = networks.iter().collect();
        networks.sort_by_key(|(name, _)| *name);
        for (name, data) in networks {
            println!(
                "{}: rx {} bytes {} packets {} errors, tx {} bytes {} packets {} errors, mtu {} speed {:?} state {:?} mac {} ips {:?}",
                name.to_string_lossy(),
                data.total_received(),
                data.total_packets_received(),
                data.total_errors_on_received(),
                data.total_transmitted(),
                data.total_packets_transmitted(),
                data.total_errors_on_transmitted(),
                data.mtu(),
                data.receive_link_speed(),
                data.operational_state(),
                data.mac_address(),
                data.ip_networks(),
            );
        }
    }

    println!("== components");
    if let Ok(components) = Components::new_with_refreshed_list() {
        for c in components.iter() {
            println!(
                "{:?} {:?}: {:?} °C (max {:?}, critical {:?})",
                c.id(),
                c.label(),
                c.temperature(),
                c.max(),
                c.critical(),
            );
        }
    }

    println!("== users");
    if let Ok(users) = Users::new_with_refreshed_list() {
        for user in users.iter() {
            println!(
                "{} uid {} gid {} groups {:?}",
                user.name(),
                **user.id(),
                *user.group_id(),
                user.groups()
                    .iter()
                    .map(|g| g.name().to_owned())
                    .collect::<Vec<_>>(),
            );
        }
    }
}
