//! Checks against the sample projects in hutcheb/acd's `resources/` folder.
//! They are not committed here: point `ACD_SAMPLES` at that folder to run
//! these, e.g. `ACD_SAMPLES=../acd/resources cargo test`. Without it the tests
//! pass without checking anything.

use std::path::PathBuf;

use acd::{Archive, Dat};

fn sample(name: &str) -> Option<PathBuf> {
    let dir = std::env::var_os("ACD_SAMPLES")?;
    let path = PathBuf::from(dir).join(name);
    path.exists().then_some(path)
}

/// Record counts per database, as hutcheb/acd's Kaitai reader reports them.
const COUNTS: &[(&str, [(&str, usize); 4])] = &[
    (
        "CuteLogix.ACD",
        [
            ("Comps.Dat", 7297),
            ("SbRegion.Dat", 136),
            ("Comments.Dat", 338),
            ("Nameless.Dat", 189),
        ],
    ),
    (
        "ACDTestsWithAOI.ACD",
        [
            ("Comps.Dat", 13389),
            ("SbRegion.Dat", 21),
            ("Comments.Dat", 1688),
            ("Nameless.Dat", 221),
        ],
    ),
    (
        "ACDTestsEmptyRedundant.ACD",
        [
            ("Comps.Dat", 13289),
            ("SbRegion.Dat", 3),
            ("Comments.Dat", 1652),
            ("Nameless.Dat", 18),
        ],
    ),
];

#[test]
fn record_counts_match_the_python_reader() {
    for (file, dbs) in COUNTS {
        let Some(path) = sample(file) else { continue };
        let archive = Archive::open(&path).unwrap();
        for (db, want) in dbs {
            let bytes = archive.file(db).unwrap();
            let dat = Dat::parse(&bytes).unwrap();
            assert_eq!(dat.records.len(), *want, "{file} {db}");
        }
    }
}

#[test]
fn every_sample_lists_its_databases() {
    let Some(dir) = std::env::var_os("ACD_SAMPLES") else {
        return;
    };
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if !path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("acd"))
        {
            continue;
        }
        let archive = Archive::open(&path).unwrap();
        for db in ["Comps.Dat", "SbRegion.Dat", "Comments.Dat", "Nameless.Dat"] {
            let bytes = archive.file(db).unwrap_or_else(|e| panic!("{path:?}: {e}"));
            Dat::parse(&bytes).unwrap_or_else(|e| panic!("{path:?} {db}: {e}"));
        }
    }
}

/// Distinct Comps objects, as hutcheb/acd's `CompsRecord.parse` plus its
/// keep-the-largest dedupe gives them.
const OBJECTS: &[(&str, usize)] = &[
    ("ACDTestsEmptyRedundant.ACD", 12853),
    ("ACDTestsFilledRedundant.ACD", 12938),
    ("ACDTestsNonRedundant.ACD", 12941),
    ("ACDTestsWithAOI.ACD", 12969),
    ("CuteLogix.ACD", 7074),
    ("ProjectTemplate.ACD", 7200),
    ("Test_IO.ACD", 12885),
];

#[test]
fn comps_objects_match_the_python_reader() {
    for (file, want) in OBJECTS {
        let Some(path) = sample(file) else { continue };
        let archive = Archive::open(&path).unwrap();
        let bytes = archive.file("Comps.Dat").unwrap();
        let dat = Dat::parse(&bytes).unwrap();
        let objects = acd::comps::objects(&dat).unwrap();
        assert_eq!(objects.len(), *want, "{file}");
        assert!(
            objects.values().all(|c| c.object_id != 0xFFFF_FFFF),
            "{file}"
        );
    }
}

#[test]
fn rung_text_matches_the_python_reader() {
    // Rung counts and the first rung of CuteLogix, as hutcheb/acd gives them.
    let counts = [
        ("ACDTestsWithAOI.ACD", 10),
        ("ACDTestsFilledRedundant.ACD", 9),
        ("CuteLogix.ACD", 133),
    ];
    for (file, want) in counts {
        let Some(path) = sample(file) else { continue };
        let archive = Archive::open(&path).unwrap();
        let comps = archive.file("Comps.Dat").unwrap();
        let comps = Dat::parse(&comps).unwrap();
        let names: std::collections::HashMap<u32, String> = acd::comps::objects(&comps)
            .unwrap()
            .into_iter()
            .map(|(id, c)| (id, c.name))
            .collect();
        let sb = archive.file("SbRegion.Dat").unwrap();
        let rungs: Vec<_> = Dat::parse(&sb)
            .unwrap()
            .records
            .iter()
            .filter_map(|r| acd::sbregion::Rung::parse(r, &names).unwrap())
            .collect();
        assert_eq!(rungs.len(), want, "{file}");
        if file == "CuteLogix.ACD" {
            assert_eq!(rungs[0].object_id, 199940744);
            assert_eq!(
                rungs[0].text,
                "[XIC(Branching[0].0) ,XIC(Branching[0].1) ]OTE(Branching[0].2);"
            );
        }
    }
}

#[test]
fn comments_match_the_python_reader() {
    let counts = [
        ("ACDTestsEmptyRedundant.ACD", 1649),
        ("ACDTestsWithAOI.ACD", 1675),
        ("CuteLogix.ACD", 335),
        ("ProjectTemplate.ACD", 403),
    ];
    for (file, want) in counts {
        let Some(path) = sample(file) else { continue };
        let archive = Archive::open(&path).unwrap();
        let bytes = archive.file("Comments.Dat").unwrap();
        let n = Dat::parse(&bytes)
            .unwrap()
            .records
            .iter()
            .filter_map(acd::comments::Comment::parse)
            .count();
        assert_eq!(n, want, "{file}");
    }
}

#[test]
fn region_map_and_nameless_match_the_python_reader() {
    // (file, Region Map entries, Nameless records)
    let counts = [
        ("ACDTestsEmptyRedundant.ACD", 0, 15),
        ("ACDTestsWithAOI.ACD", 19, 218),
        ("CuteLogix.ACD", 132, 186),
        ("ProjectTemplate.ACD", 0, 6),
    ];
    for (file, want_map, want_nameless) in counts {
        let Some(path) = sample(file) else { continue };
        let archive = Archive::open(&path).unwrap();
        let nameless = archive.file("Nameless.Dat").unwrap();
        let n = Dat::parse(&nameless)
            .unwrap()
            .records
            .iter()
            .filter_map(acd::nameless::Nameless::parse)
            .count();
        assert_eq!(n, want_nameless, "{file} nameless");

        let comps = archive.file("Comps.Dat").unwrap();
        let comps = Dat::parse(&comps).unwrap();
        let objects = acd::comps::objects(&comps).unwrap();
        let names = objects.iter().map(|(k, v)| (*k, v.name.clone())).collect();
        let sb = archive.file("SbRegion.Dat").unwrap();
        let order: Vec<u32> = Dat::parse(&sb)
            .unwrap()
            .records
            .iter()
            .filter_map(|r| acd::sbregion::Rung::parse(r, &names).unwrap())
            .map(|r| r.object_id)
            .collect();
        let entries = match objects
            .values()
            .find(|c| c.parent_id == 0 && c.name == "Region Map")
        {
            Some(rm) => {
                let mut map =
                    acd::region_map::parse(rm.payload, &order.iter().copied().collect()).unwrap();
                acd::region_map::repair_gaps(&mut map, &order, &names);
                map.entries.len()
            }
            None => 0,
        };
        assert_eq!(entries, want_map, "{file} region map");
    }
}

#[test]
fn l5x_export_has_the_python_exporters_content() {
    // (file, <Rung, <Tag , <Routine , <Module )
    let counts = [
        ("CuteLogix.ACD", 132, 80, 29, 1),
        ("ACDTestsWithAOI.ACD", 4, 35, 5, 2),
    ];
    for (file, rungs, tags, routines, modules) in counts {
        let Some(path) = sample(file) else { continue };
        let archive = Archive::open(&path).unwrap();
        let xml = acd::l5x::project::to_l5x(&archive, "X").unwrap();
        assert!(xml.starts_with(
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<RSLogix5000Content "
        ));
        assert!(xml.ends_with("</Controller></RSLogix5000Content>"));
        assert_eq!(xml.matches("<Rung ").count(), rungs, "{file} rungs");
        assert_eq!(xml.matches("<Tag ").count(), tags, "{file} tags");
        assert_eq!(
            xml.matches("<Routine ").count(),
            routines,
            "{file} routines"
        );
        assert_eq!(xml.matches("<Module ").count(), modules, "{file} modules");
    }
}
