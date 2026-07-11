use std::env;
use std::fs;
use std::process::ExitCode;

fn usage(prog: &str) {
    eprintln!("usage: {prog} <file1.s> [file2.s ...] -o <output.bin> [--code-org 0x6000] [--bss-org 0x8000]");
}

fn parse_hex_or_dec(s: &str) -> Result<u16, String> {
    if let Some(hex) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        u16::from_str_radix(hex, 16).map_err(|e| e.to_string())
    } else {
        s.parse::<u16>().map_err(|e| e.to_string())
    }
}

fn run() -> Result<(), String> {
    let args: Vec<String> = env::args().collect();
    let prog = args.first().cloned().unwrap_or_else(|| "asm6502".to_string());

    let mut inputs: Vec<String> = Vec::new();
    let mut out_path: Option<String> = None;
    let mut code_org: u16 = 0x6000;
    let mut bss_org: u16 = 0x8000;

    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "-o" => {
                i += 1;
                out_path = Some(args.get(i).ok_or("-o requires a value")?.clone());
            }
            "--code-org" => {
                i += 1;
                code_org = parse_hex_or_dec(args.get(i).ok_or("--code-org requires a value")?)
                    .map_err(|e| format!("invalid --code-org: {e}"))?;
            }
            "--bss-org" => {
                i += 1;
                bss_org = parse_hex_or_dec(args.get(i).ok_or("--bss-org requires a value")?)
                    .map_err(|e| format!("invalid --bss-org: {e}"))?;
            }
            other => inputs.push(other.to_string()),
        }
        i += 1;
    }

    if inputs.is_empty() || out_path.is_none() {
        usage(&prog);
        return Err("missing input file(s) or -o output path".to_string());
    }
    let out_path = out_path.unwrap();

    let mut sources = Vec::new();
    for path in &inputs {
        let content = fs::read_to_string(path).map_err(|e| format!("reading {path}: {e}"))?;
        sources.push(content);
    }
    let files: Vec<(&str, &str)> = inputs.iter().zip(sources.iter()).map(|(p, s)| (p.as_str(), s.as_str())).collect();

    let bytes = asm6502::assemble(&files, code_org, bss_org).map_err(|e| e.to_string())?;

    fs::write(&out_path, &bytes).map_err(|e| format!("writing {out_path}: {e}"))?;
    println!("wrote {out_path}: {} bytes", bytes.len());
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
