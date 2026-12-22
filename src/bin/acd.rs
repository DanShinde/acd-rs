use std::path::PathBuf;
use std::process::ExitCode;

use acd::{Archive, Dat};

const USAGE: &str = "usage:
  acd list <file.ACD>              list the files inside the archive
  acd extract <file.ACD> <dir>     write every file, gunzipped, into <dir>
  acd records <file.ACD>           count the records in each .Dat database
  acd comps <file.ACD>             one line per Comps object: id, parent, seq, type, payload size, name
  acd rungs <file.ACD>             rung text from SbRegion, tag references resolved
  acd comments <file.ACD>          decoded Comments records, tab separated
  acd nameless <file.ACD>          Nameless records: object id, identifier, buffer size
  acd region-map <file.ACD>        Region Map entries: routine id, unknown, seq, rung id
  acd rx <file.ACD>                each Comps object's Rx header, tag fields and attributes";

/// Keep one record per line: escape backslash, tab, CR and LF.
fn escape(s: &str) -> String {
    s.replace('\\', "\\\\")
        .replace('\t', "\\t")
        .replace('\r', "\\r")
        .replace('\n', "\\n")
}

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
        [cmd, file] if cmd == "comps" => {
            let a = Archive::open(file)?;
            let bytes = a.file("Comps.Dat")?;
            let dat = Dat::parse(&bytes)?;
            let objects = acd::comps::objects(&dat)?;
            let mut ids: Vec<_> = objects.keys().copied().collect();
            ids.sort_unstable();
            for id in ids {
                let c = &objects[&id];
                println!(
                    "{}\t{}\t{}\t{}\t{}\t{}",
                    c.object_id,
                    c.parent_id,
                    c.seq_number,
                    c.record_type,
                    c.payload.len(),
                    c.name
                );
            }
        }
        [cmd, file] if cmd == "rungs" => {
            let a = Archive::open(file)?;
            let comps = a.file("Comps.Dat")?;
            let comps = Dat::parse(&comps)?;
            let names: std::collections::HashMap<u32, String> = acd::comps::objects(&comps)?
                .into_iter()
                .map(|(id, c)| (id, c.name))
                .collect();
            let sb = a.file("SbRegion.Dat")?;
            for record in &Dat::parse(&sb)?.records {
                if let Some(r) = acd::sbregion::Rung::parse(record, &names)? {
                    println!("{}\t{}", r.object_id, r.text);
                }
            }
        }
        [cmd, file] if cmd == "comments" => {
            let a = Archive::open(file)?;
            let bytes = a.file("Comments.Dat")?;
            for record in &Dat::parse(&bytes)?.records {
                if let Some(c) = acd::comments::Comment::parse(record) {
                    println!(
                        "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
                        c.seq_number,
                        c.sub_record_length,
                        c.object_id,
                        escape(&c.text),
                        c.record_type,
                        c.parent,
                        escape(&c.tag_reference),
                        c.rung_content,
                        c.member_ref
                    );
                }
            }
        }
        [cmd, file] if cmd == "nameless" => {
            let a = Archive::open(file)?;
            let bytes = a.file("Nameless.Dat")?;
            for record in &Dat::parse(&bytes)?.records {
                if let Some(n) = acd::nameless::Nameless::parse(record) {
                    println!("{}\t{}\t{}", n.object_id, n.identifier, n.buffer.len());
                }
            }
        }
        [cmd, file] if cmd == "region-map" => {
            let a = Archive::open(file)?;
            let comps = a.file("Comps.Dat")?;
            let comps = Dat::parse(&comps)?;
            let objects = acd::comps::objects(&comps)?;
            let names: std::collections::HashMap<u32, String> = objects
                .iter()
                .map(|(id, c)| (*id, c.name.clone()))
                .collect();
            let sb = a.file("SbRegion.Dat")?;
            let mut order = Vec::new();
            for record in &Dat::parse(&sb)?.records {
                if let Some(r) = acd::sbregion::Rung::parse(record, &names)? {
                    order.push(r.object_id);
                }
            }
            let known = order.iter().copied().collect();
            let Some(rm) = objects
                .values()
                .find(|c| c.parent_id == 0 && c.name == "Region Map")
            else {
                return Ok(());
            };
            let mut map = acd::region_map::parse(rm.payload, &known)?;
            acd::region_map::repair_gaps(&mut map, &order, &names);
            for w in &map.warnings {
                eprintln!("warning: {w}");
            }
            for e in &map.entries {
                if let Some(id) = e.object_id {
                    println!("{}\t{}\t{}\t{}", e.parent_id, e.unknown, e.seq, id);
                }
            }
        }
        [cmd, file] if cmd == "rx" => {
            let a = Archive::open(file)?;
            let comps = a.file("Comps.Dat")?;
            let comps = Dat::parse(&comps)?;
            let objects = acd::comps::objects(&comps)?;
            let mut ids: Vec<_> = objects.keys().copied().collect();
            ids.sort_unstable();
            for id in ids {
                match acd::rx::Rx::parse(objects[&id].payload) {
                    Err(_) => println!("{id}\tERR"),
                    Ok(r) => {
                        let tag = r.tag.map_or("-".to_string(), |t| {
                            format!(
                                "{},{},{},{},{},{},{},{}",
                                t.dimension_1,
                                t.dimension_2,
                                t.dimension_3,
                                t.data_type,
                                t.radix,
                                t.external_access,
                                t.data_table_instance,
                                t.cip_data_type
                            )
                        });
                        let attrs: Vec<String> = r
                            .attributes
                            .iter()
                            .map(|x| format!("{:x}:{}", x.id, x.value.len()))
                            .collect();
                        println!(
                            "{id}\t{}\t{}\t{}\t{}\t{}\t{}\t{tag}\t{}",
                            u8::from(r.legacy),
                            r.parent_id,
                            r.unique_tag_identifier,
                            r.cip_type,
                            r.comment_id,
                            r.count_record,
                            attrs.join(" ")
                        );
                    }
                }
            }
        }
        [cmd, file, part] if cmd == "l5x-part" => {
            let a = Archive::open(file)?;
            let db = acd::db::Db::load(&a)?;
            let ctl = acd::l5x::controller::controller_id(&db)?;
            if part == "tags" {
                let (_, types) = acd::l5x::controller::data_types(&db, ctl)?;
                let mut notes = acd::l5x::notes::Notes::default();
                let tags = acd::l5x::controller::controller_tags(&db, ctl, &mut notes)?;
                let inner: String = tags
                    .iter()
                    .filter(|t| !t.excluded())
                    .map(|t| t.to_xml(&types))
                    .collect();
                if inner.is_empty() {
                    println!("<Tags/>");
                } else {
                    println!("<Tags>{inner}</Tags>");
                }
            }
            if part == "programs" || part == "tasks" {
                let (_, types) = acd::l5x::controller::data_types(&db, ctl)?;
                let mut notes = acd::l5x::notes::Notes::default();
                let redundant = std::env::var_os("ACD_REDUNDANT").is_some();
                let (progs, ids) = acd::l5x::controller::programs(&db, ctl, redundant, &mut notes)?;
                let inner: String = if part == "programs" {
                    progs.iter().map(|p| p.to_xml(&types)).collect()
                } else {
                    acd::l5x::controller::tasks(&db, ctl, &ids)?
                        .iter()
                        .map(|t| t.to_xml())
                        .collect()
                };
                let tag = if part == "programs" {
                    "Programs"
                } else {
                    "Tasks"
                };
                if inner.is_empty() {
                    println!("<{tag}/>");
                } else {
                    println!("<{tag}>{inner}</{tag}>");
                }
            }
            if part == "aois" {
                let mut notes = acd::l5x::notes::Notes::default();
                let inner: String = acd::l5x::controller::aois(&db, ctl, &mut notes)?
                    .iter()
                    .map(|a| a.to_xml())
                    .collect();
                if inner.is_empty() {
                    println!("<AddOnInstructionDefinitions/>");
                } else {
                    println!("<AddOnInstructionDefinitions>{inner}</AddOnInstructionDefinitions>");
                }
            }
            if part == "datatypes" {
                let (dts, _) = acd::l5x::controller::data_types(&db, ctl)?;
                let inner: String = dts
                    .iter()
                    .filter(|d| !d.excluded())
                    .map(|d| d.to_xml())
                    .collect();
                if inner.is_empty() {
                    println!("<DataTypes/>");
                } else {
                    println!("<DataTypes>{inner}</DataTypes>");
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
