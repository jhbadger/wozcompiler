mod ast;
mod codegen;
mod lexer;
mod parser;
mod token;

use std::env;
use std::fs;
use std::process::ExitCode;

fn usage(prog: &str) {
    eprintln!("usage: {prog} <file.woz> -o <output.s>");
    eprintln!("       {prog} <file.woz> --ast    (print AST for debugging, no codegen)");
}

fn run() -> Result<(), String> {
    let args: Vec<String> = env::args().collect();
    let prog = args.first().cloned().unwrap_or_else(|| "wozc".to_string());

    if args.len() < 2 {
        usage(&prog);
        return Err("missing input file".to_string());
    }
    let input_path = &args[1];
    let print_ast = args.iter().any(|a| a == "--ast");
    let out_path = args
        .iter()
        .position(|a| a == "-o")
        .and_then(|i| args.get(i + 1));

    if !print_ast && out_path.is_none() {
        usage(&prog);
        return Err("need either -o <output.s> or --ast".to_string());
    }

    let source = fs::read_to_string(input_path).map_err(|e| format!("reading {input_path}: {e}"))?;

    let tokens = lexer::Lexer::new(&source)
        .tokenize()
        .map_err(|e| format!("{input_path}:{e}"))?;
    let program = parser::parse(tokens).map_err(|e| format!("{input_path}:{e}"))?;

    if print_ast {
        println!("{program:#?}");
    }

    if let Some(out_path) = out_path {
        let asm = codegen::generate(&program).map_err(|e| format!("{input_path}: {e}"))?;
        fs::write(out_path, asm).map_err(|e| format!("writing {out_path}: {e}"))?;
        println!("wrote {out_path}");
    }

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
