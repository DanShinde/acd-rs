use std::path::PathBuf;
use std::process::ExitCode;

use acd::{Archive, Dat};

const USAGE: &str = "usage:
  acd list <file.ACD>              list the files inside the archive
  acd extract <file.ACD> <dir>     write every file, gunzipped, into <dir>
  acd records <file.ACD>           count the records in each .Dat database";

fn run(args: &[String]) -> acd::Result<()> {
    match args {
        [cmd, file] if cmd == "list" => {
            let a = Archive::open(file)?;
            for e in a.entries() {
                println!("{:>10}  {}", e.length, e.name);
            }
        }
        [cmd, file, dir] if cmd == "extract" => {
            let a = Archive::open(file)?;
            let dir = PathBuf::from(dir);
            std::fs::create_dir_all(&dir)?;
            for e in a.entries() {
                let name = std::path::Path::new(&e.name)
                    .file_name()
                    .ok_or_else(|| acd::Error::Malformed(format!("bad entry name {:?}", e.name)))?;
                std::fs::write(dir.join(name), a.contents(e)?)?;
            }
        }
        [cmd, file] if cmd == "records" => {
            let a = Archive::open(file)?;
            for e in a.entries() {
                if !e.name.to_ascii_lowercase().ends_with(".dat") {
                    continue;
                }
                let bytes = a.contents(e)?;
                match Dat::parse(&bytes) {
                    Ok(d) => println!("{:<16} {:>7} records", e.name, d.records.len()),
                    Err(err) => println!("{:<16} not a record database ({err})", e.name),
                }
            }
        }
        _ => {
            eprintln!("{USAGE}");
            std::process::exit(2);
        }
    }
    Ok(())
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("acd: {e}");
            ExitCode::FAILURE
        }
    }
}
