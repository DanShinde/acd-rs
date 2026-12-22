//! Everything the project model needs from one ACD file, in memory.
//!
//! This stands in for the SQLite database hutcheb/acd builds in
//! `ExportL5x._extract_files`. Rows keep their insertion order, which is
//! what SQLite returns for the Python queries (none of them sort Comps), so
//! iteration order here matches the Python exporter.

use std::collections::HashMap;

use crate::archive::Archive;
use crate::comments::Comment;
use crate::comps::Comp;
use crate::dat::Dat;
use crate::error::Result;
use crate::nameless::Nameless;
use crate::region_map::{self, Entry};
use crate::sbregion::Rung;

/// One Comps object, owned.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Obj {
    pub object_id: u32,
    pub parent_id: u32,
    pub name: String,
    pub seq_number: u16,
    pub record_type: u16,
    pub record: Vec<u8>,
}

/// One Nameless record, owned.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NamelessRow {
    pub object_id: u32,
    pub identifier: u32,
    pub record: Vec<u8>,
}

#[derive(Debug, Default)]
pub struct Db {
    pub comps: Vec<Obj>,
    by_id: HashMap<u32, usize>,
    by_parent: HashMap<u32, Vec<usize>>,
    pub names: HashMap<u32, String>,
    pub rungs: Vec<Rung>,
    pub region_map: Vec<Entry>,
    pub comments: Vec<Comment>,
    pub nameless: Vec<NamelessRow>,
    /// Things worth telling the user, as hutcheb/acd's conversion notes.
    pub notes: Vec<String>,
}

impl Db {
    pub fn load(archive: &Archive) -> Result<Self> {
        let mut db = Db::default();

        let bytes = archive.file("Comps.Dat")?;
        let dat = Dat::parse(&bytes)?;
        for record in &dat.records {
            let Some(c) = Comp::parse(record)? else {
                continue;
            };
            match db.by_id.get(&c.object_id) {
                Some(&i) => {
                    if c.payload.len() > db.comps[i].record.len() {
                        db.comps[i] = owned(&c);
                    }
                }
                None => {
                    db.by_id.insert(c.object_id, db.comps.len());
                    db.comps.push(owned(&c));
                }
            }
        }
        for (i, c) in db.comps.iter().enumerate() {
            db.by_parent.entry(c.parent_id).or_default().push(i);
            db.names.insert(c.object_id, c.name.clone());
        }

        let bytes = archive.file("SbRegion.Dat")?;
        for record in &Dat::parse(&bytes)?.records {
            if let Some(r) = Rung::parse(record, &db.names)? {
                db.rungs.push(r);
            }
        }

        let region = db
            .children(0)
            .find(|c| c.name == "Region Map")
            .map(|c| c.record.clone());
        if let Some(record) = region {
            let order: Vec<u32> = db.rungs.iter().map(|r| r.object_id).collect();
            let known = order.iter().copied().collect();
            let mut map = region_map::parse(&record, &known)?;
            region_map::repair_gaps(&mut map, &order, &db.names);
            db.notes.extend(map.warnings);
            db.region_map = map.entries;
        }

        let bytes = archive.file("Comments.Dat")?;
        db.comments = Dat::parse(&bytes)?
            .records
            .iter()
            .filter_map(Comment::parse)
            .collect();

        let bytes = archive.file("Nameless.Dat")?;
        db.nameless = Dat::parse(&bytes)?
            .records
            .iter()
            .filter_map(Nameless::parse)
            .map(|n| NamelessRow {
                object_id: n.object_id,
                identifier: n.identifier,
                record: n.buffer.to_vec(),
            })
            .collect();
        Ok(db)
    }

    /// A database holding only these Comps objects, for tests and tools.
    pub fn from_objects(objects: Vec<Obj>) -> Self {
        let mut db = Db::default();
        for o in objects {
            db.by_id.insert(o.object_id, db.comps.len());
            db.by_parent
                .entry(o.parent_id)
                .or_default()
                .push(db.comps.len());
            db.names.insert(o.object_id, o.name.clone());
            db.comps.push(o);
        }
        db
    }

    /// The object with this id.
    pub fn get(&self, object_id: u32) -> Option<&Obj> {
        self.by_id.get(&object_id).map(|&i| &self.comps[i])
    }

    /// Children of `parent_id`, in insertion order.
    pub fn children(&self, parent_id: u32) -> impl Iterator<Item = &Obj> {
        self.by_parent
            .get(&parent_id)
            .into_iter()
            .flatten()
            .map(|&i| &self.comps[i])
    }

    /// Children of `parent_id` with this name.
    pub fn children_named<'s>(
        &'s self,
        parent_id: u32,
        name: &'s str,
    ) -> impl Iterator<Item = &'s Obj> {
        self.children(parent_id).filter(move |c| c.name == name)
    }

    /// Comments whose `parent` is this key (`comment_id * 0x10000 + cip_type`).
    pub fn comments_for(&self, parent: u32) -> impl Iterator<Item = &Comment> {
        self.comments.iter().filter(move |c| c.parent == parent)
    }
}

fn owned(c: &Comp<'_>) -> Obj {
    Obj {
        object_id: c.object_id,
        parent_id: c.parent_id,
        name: c.name.clone(),
        seq_number: c.seq_number,
        record_type: c.record_type,
        record: c.payload.to_vec(),
    }
}
