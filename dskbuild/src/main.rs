use std::env;
use std::fs;
use std::path::Path;
use std::process::ExitCode;

fn usage(prog: &str) {
    eprintln!("usage: {prog} [--autoboot] <template.dsk> <output.dsk> <binary.bin> <load_addr_hex>");
    eprintln!("  --autoboot: rewrite HELLO as a 1-line Applesoft launcher that BRUNs");
    eprintln!("              this binary, so it runs automatically on boot");
}

fn run() -> Result<(), String> {
    let all_args: Vec<String> = env::args().collect();
    let prog = all_args.first().cloned().unwrap_or_else(|| "dskbuild".to_string());
    let mut args: Vec<String> = all_args.into_iter().skip(1).collect();

    let autoboot = if let Some(pos) = args.iter().position(|a| a == "--autoboot") {
        args.remove(pos);
        true
    } else {
        false
    };

    if args.len() != 4 {
        usage(&prog);
        return Err("wrong number of arguments".to_string());
    }

    let template_path = &args[0];
    let out_path = &args[1];
    let bin_path = &args[2];
    let load_addr = u16::from_str_radix(args[3].trim_start_matches("0x"), 16)
        .map_err(|e| format!("invalid load address: {e}"))?;

    let mut image = fs::read(template_path).map_err(|e| format!("reading {template_path}: {e}"))?;
    let expected_size = dskbuild::TRACKS as usize * dskbuild::SECTORS_PER_TRACK as usize * dskbuild::SECTOR_SIZE;
    if image.len() != expected_size {
        return Err(format!(
            "unexpected image size: got {}, expected {expected_size}",
            image.len()
        ));
    }

    let code = fs::read(bin_path).map_err(|e| format!("reading {bin_path}: {e}"))?;
    let filename = Path::new(bin_path)
        .file_stem()
        .and_then(|s| s.to_str())
        .ok_or_else(|| format!("cannot derive filename from {bin_path}"))?
        .to_string();

    dskbuild::add_binary_file(&mut image, &filename, load_addr, &code)?;

    if autoboot {
        dskbuild::remove_file(&mut image, "HELLO")?;
        dskbuild::add_applesoft_hello(&mut image, &format!("BRUN {}", filename.to_uppercase()))?;
    }

    fs::write(out_path, &image).map_err(|e| format!("writing {out_path}: {e}"))?;

    let mode = if autoboot { " (autoboot)" } else { "" };
    println!(
        "wrote {out_path}: added {filename}{mode} ({} bytes) as DOS 3.3 binary file, load ${load_addr:04X}",
        code.len()
    );
    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}
