// ! The command line of the NPU client.
//!
// ! Three commands:
//!
//! * `inventory` — what the phone has: the node, the firmware, the user
// !   land libraries, the heaps.  Read only.
//! * `probe` — open the node and ask the driver, command by command, what
// !   it supports (the size probe, without a payload).
//! * `ncp` — parse a compiled graph and print its tensors.  Pure: it does
// !   don't need the phone.

use std::fs;
use std::os::unix::fs::MetadataExt;

use md_npu_vs4l::abi::VS4L_COMMANDS;
use md_npu_vs4l::device::{NpuDevice, ProbeOutcome};
use md_npu_vs4l::ncp::NcpGraph;

const USAGE: &str = "usage: md-npu-vs4l <command> [args]

commands:
  inventory [node]        what the phone has (the node, the firmware, the libraries)
  probe [node]            open the node and probe every command of the ABI
  ncp <file>              parse a compiled graph and print its tensors
  help                    this text
";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let command = args.first().map(String::as_str).unwrap_or("help");
    let code = match command {
        "inventory" => inventory(args.get(1).map(String::as_str)),
        "probe" => probe(args.get(1).map(String::as_str)),
        "ncp" => match args.get(1) {
            Some(path) => ncp(path),
            None => {
                eprintln!("ncp: the path of the compiled graph is missing");
                2
            }
        },
        "help" | "--help" | "-h" => {
            print!("{USAGE}");
            0
        }
        other => {
            eprintln!("unknown command: {other}");
            eprint!("{USAGE}");
            2
        }
    };
    std::process::exit(code);
}

// / The libraries of the NPU runtime of Samsung, as they are on the phone.
const EDEN_LIBRARIES: [&str; 14] = [
    "/vendor/lib64/libeden_ud_npu.so",
    "/vendor/lib64/libeden_ud_cpu.so",
    "/vendor/lib64/libeden_ud_gpu.so",
    "/vendor/lib64/libeden_ud_dsp.so",
    "/vendor/lib64/libeden_nn.so",
    "/vendor/lib64/libeden_rt.so",
    "/vendor/lib64/libeden_model.so",
    "/vendor/lib64/libnpuc_common.so",
    "/vendor/lib64/libnpuc_cmdq.so",
    "/vendor/lib64/libnpuc_graph.so",
    "/vendor/lib64/libnpu_compiler.so",
    "/vendor/lib64/libsait_npu_compiler.so",
    "/vendor/bin/hw/android.hardware.neuralnetworks@1.3-service.eden-drv",
    "/vendor/firmware/NPU.bin",
];

fn inventory(node: Option<&str>) -> i32 {
    let node = node.unwrap_or(md_npu_vs4l::device::DEFAULT_NODE);
    println!("node            {node}");
    match fs::metadata(node) {
        Ok(meta) => println!(
            "  present       mode {:04o} uid {} gid {} size {} bytes",
            meta.mode() & 0o7777,
            meta.uid(),
            meta.gid(),
            meta.len()
        ),
        Err(err) => println!("  ABSENT        {err}"),
    }
    println!();
    println!("user land");
    for path in EDEN_LIBRARIES {
        match fs::metadata(path) {
            Ok(meta) => println!("  {meta:>12} bytes  {path}", meta = meta.len()),
            Err(_) => println!("  {:>12}        {path}", "-"),
        }
    }
    println!();
    println!("memory heaps");
    for dir in ["/dev/dma_heap", "/dev/ion"] {
        match fs::read_dir(dir) {
            Ok(entries) => {
                let mut names: Vec<String> = entries
                    .flatten()
                    .map(|entry| entry.file_name().to_string_lossy().to_string())
                    .collect();
                names.sort();
                if names.is_empty() {
                    println!("  {dir}: empty");
                } else {
                    println!("  {dir}: {}", names.join(", "));
                }
            }
            Err(err) => println!("  {dir}: {err}"),
        }
    }
    println!();
    println!("nnapi devices");
    match fs::read_dir("/sys/class/nnapi") {
        Ok(entries) => {
            let mut found = false;
            for entry in entries.flatten() {
                found = true;
                let devices = entry.path().join("devices");
                println!("  {}", devices.display());
                if let Ok(text) = fs::read_to_string(&devices) {
                    for line in text.lines() {
                        println!("    {line}");
                    }
                }
            }
            if !found {
                println!("  /sys/class/nnapi is empty");
            }
        }
        Err(err) => println!("  /sys/class/nnapi: {err}"),
    }
    0
}

fn probe(node: Option<&str>) -> i32 {
    let node = node.unwrap_or(md_npu_vs4l::device::DEFAULT_NODE);
    let device = match NpuDevice::open(node) {
        Ok(device) => device,
        Err(err) => {
            eprintln!("cannot open {node}: {err}");
            return 1;
        }
    };
    println!("node {node} opened (fd {})", device.as_raw_fd());
    println!();
    println!(
        "{:<14} {:>10} {:>8}  {}",
        "command", "code", "abi size", "answer of the driver"
    );
    let mut supported = 0usize;
    for (command, outcome) in device.probe_all() {
        let answer = match outcome {
            ProbeOutcome::Size(size) => {
                supported += 1;
                format!("size {size}")
            }
            ProbeOutcome::Refused(errno) => format!("refused (errno {errno})"),
        };
        println!(
            "{:<14} {:#010x} {:>8}  {answer}",
            command.name, command.code, command.size
        );
    }
    println!();
    println!(
        "{supported} of {} commands answered with a size",
        VS4L_COMMANDS.len()
    );
    0
}

fn ncp(path: &str) -> i32 {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(err) => {
            eprintln!("cannot read {path}: {err}");
            return 1;
        }
    };
    let graph = match NcpGraph::parse(&bytes) {
        Ok(graph) => graph,
        Err(err) => {
            eprintln!("{path} is not a valid NCP: {err:?}");
            return 1;
        }
    };
    let header = &graph.header;
    println!("file            {path} ({} bytes)", bytes.len());
    println!("hdr_version     {}", header.hdr_version);
    println!("intrinsic       {}", header.intrinsic_version);
    println!("net_id          {}", header.net_id);
    println!(
        "body            offset {} size {}",
        header.body_offset, header.body_size
    );
    println!(
        "transfer        flc {} bytes, sdma {} bytes",
        header.total_flc_transfer_size, header.total_sdma_transfer_size
    );
    println!();
    println!("tensors");
    for tensor in graph.tensors() {
        println!(
            "  {:<9} {}x{}x{}  row {:>8} B  channel {:>8} B  buffer {:>10} B  fmt {:#010x}",
            tensor.kind.name(),
            tensor.height,
            tensor.width,
            tensor.channels,
            tensor.wstride,
            tensor.cstride,
            tensor.bytes,
            tensor.pixel_format
        );
    }
    println!();
    println!("weights         {} bytes", graph.weight_bytes());
    0
}
