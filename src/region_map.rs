//! The Region Map: which rungs belong to which routine, and in what order.
//!
//! It lives in the payload of the top-level Comps object named "Region Map"
//! as an array of 16-byte entries (parent id, unknown, seq, rung object id).
//! Three header layouts exist:
//!
//! * a header-only record of 0x4A bytes in empty projects;
//! * modern: a u32 at 0x4A equal to the bytes that follow it, entries from
//!   0x4E, optionally followed by a 12-byte trailer;
//! * legacy: a u32 at 0x18 counting the bytes after 0x1C (or 0x18), entries
//!   from 0x1C.
//!
//! When neither length matches, the entry start is found by scoring every
//! offset against the known rung ids. A 12-byte trailer whose first field is
//! a known routine is a last entry with its rung id cut off; [`repair_gaps`]
//! recovers it from the on-disk order of the rungs.
//!
//! Ported from `populate_region_map`, `_parse_region_map`,
//! `_find_region_map_alignment` and `_repair_region_map_gaps` in
//! `acd/l5x/export_l5x.py` of hutcheb/acd.

use std::collections::{HashMap, HashSet};

use crate::error::{Error, Result};

/// One Region Map entry. `object_id` is `None` for a truncated last entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub object_id: Option<u32>,
    pub parent_id: u32,
    pub unknown: u32,
    pub seq: u32,
}

/// The parsed map, plus anything worth telling the user.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RegionMap {
    pub entries: Vec<Entry>,
    pub warnings: Vec<String>,
}

fn u32_at(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

/// Find where the 16-byte entries start when no length field can be
/// trusted: the offset (below 512) whose entries' last field most often is
/// a known rung id, if at least 80% and 3 of them are.
pub fn find_alignment(record: &[u8], known_rung_ids: &HashSet<u32>) -> Option<usize> {
    if known_rung_ids.is_empty() || record.len() < 16 {
        return None;
    }
    let limit = (record.len() - 16).min(512);
    let mut best: Option<(usize, f64, usize)> = None;
    for offset in 0..limit {
        let (mut hits, mut total) = (0usize, 0usize);
        let mut pos = offset;
        while pos + 16 <= record.len() {
            total += 1;
            if known_rung_ids.contains(&u32_at(record, pos + 12)) {
                hits += 1;
            }
            pos += 16;
        }
        if total < 3 {
            continue;
        }
        let ratio = hits as f64 / total as f64;
        let (best_ratio, best_hits) = best.map_or((0.0, 0), |b| (b.1, b.2));
        if ratio > best_ratio || (ratio == best_ratio && hits > best_hits) {
            best = Some((offset, ratio, hits));
        }
    }
    best.filter(|b| b.1 >= 0.8 && b.2 >= 3).map(|b| b.0)
}

/// Parse a Region Map payload.
pub fn parse(record: &[u8], known_rung_ids: &HashSet<u32>) -> Result<RegionMap> {
    let mut map = RegionMap::default();
    let n = record.len();
    if n == 0x4A {
        return Ok(map);
    }
    let (mut at, entries_length, trailers): (usize, usize, &[usize]) =
        if n >= 78 && u32_at(record, 0x4A) as usize == n - 0x4A {
            (0x4E, u32_at(record, 0x4A) as usize - 4, &[0, 12])
        } else {
            let legacy = if n >= 28 {
                u32_at(record, 0x18) as usize
            } else {
                0
            };
            if n >= 0x1C && (legacy == n - 0x1C || legacy == n - 0x18) {
                (0x1C, n - 0x1C, &[0])
            } else if n >= 78 {
                let at = match find_alignment(record, known_rung_ids) {
                    Some(at) => at,
                    None => {
                        map.warnings.push(format!(
                            "Region Map: its stored length doesn't match its size ({n} bytes) \
                             and entries could not be matched to known rungs; assumed the \
                             usual offset 0x4E, which may be wrong"
                        ));
                        0x4E
                    }
                };
                (
                    at,
                    n - at,
                    &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15],
                )
            } else {
                return Err(Error::Malformed("invalid Region Map length".into()));
            }
        };
    let trailer = entries_length % 16;
    if !trailers.contains(&trailer) {
        return Err(Error::Malformed("invalid Region Map entry length".into()));
    }
    let end = at + entries_length - trailer;
    if end > n {
        return Err(Error::Malformed(
            "Region Map entries run past the record".into(),
        ));
    }
    while at + 16 <= end {
        map.entries.push(Entry {
            parent_id: u32_at(record, at),
            unknown: u32_at(record, at + 4),
            seq: u32_at(record, at + 8),
            object_id: Some(u32_at(record, at + 12)),
        });
        at += 16;
    }
    if trailer == 12 && end + 12 <= n {
        let parent_id = u32_at(record, end);
        if map.entries.iter().any(|e| e.parent_id == parent_id) {
            map.entries.push(Entry {
                parent_id,
                unknown: u32_at(record, end + 4),
                seq: u32_at(record, end + 8),
                object_id: None,
            });
        }
    }
    Ok(map)
}

/// Fill in truncated entries. `rung_order` is every rung id in on-disk
/// order. A gap at seq N of a routine takes the one unclaimed rung that sits
/// between that routine's seq N-1 and N+1 rungs on disk; if there is no
/// such rung, nothing is missing, and if there are several, the gap is
/// dropped with a warning.
pub fn repair_gaps(map: &mut RegionMap, rung_order: &[u32], names: &HashMap<u32, String>) {
    let mut row: HashMap<u32, usize> = HashMap::new();
    for (i, id) in rung_order.iter().enumerate() {
        row.insert(*id, i);
    }
    let (gaps, mut done): (Vec<Entry>, Vec<Entry>) =
        map.entries.drain(..).partition(|e| e.object_id.is_none());
    let mut claimed: HashSet<u32> = done.iter().filter_map(|e| e.object_id).collect();
    let mut resolved = Vec::new();
    for gap in gaps {
        let sibling = |seq: u32| {
            done.iter()
                .find(|e| e.parent_id == gap.parent_id && e.seq == seq)
                .and_then(|e| e.object_id)
                .and_then(|id| row.get(&id).copied())
        };
        let prev = gap.seq.checked_sub(1).and_then(sibling);
        let next = gap.seq.checked_add(1).and_then(sibling);
        let candidates: Vec<u32> = row
            .iter()
            .filter(|(id, r)| {
                !claimed.contains(id)
                    && prev.map_or(true, |p| **r > p)
                    && next.map_or(true, |n| **r < n)
            })
            .map(|(id, _)| *id)
            .collect();
        if let [id] = candidates[..] {
            claimed.insert(id);
            resolved.push(Entry {
                object_id: Some(id),
                ..gap
            });
        } else if !candidates.is_empty() {
            let routine = names
                .get(&gap.parent_id)
                .map_or(gap.parent_id.to_string(), |n| format!("'{n}'"));
            map.warnings.push(format!(
                "Routine {routine}: a truncated Region Map entry (seq {}) could be any of {} \
                 rungs; that rung will be missing from the export",
                gap.seq,
                candidates.len()
            ));
        }
    }
    done.extend(resolved);
    map.entries = done;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(p: u32, s: u32, o: u32) -> [u8; 16] {
        let mut b = [0u8; 16];
        b[0..4].copy_from_slice(&p.to_le_bytes());
        b[8..12].copy_from_slice(&s.to_le_bytes());
        b[12..16].copy_from_slice(&o.to_le_bytes());
        b
    }

    #[test]
    fn truncated_last_entry_is_recovered_from_disk_order() {
        let mut rec = vec![0u8; 0x4E];
        for e in [entry(7, 0, 100), entry(7, 2, 102)] {
            rec.extend_from_slice(&e);
        }
        rec.extend_from_slice(&entry(7, 1, 0)[..12]);
        let len = (rec.len() - 0x4A) as u32;
        rec[0x4A..0x4E].copy_from_slice(&len.to_le_bytes());
        let mut map = parse(&rec, &HashSet::new()).unwrap();
        assert_eq!(map.entries.len(), 3);
        assert_eq!(map.entries[2].object_id, None);
        repair_gaps(&mut map, &[100, 101, 102], &HashMap::new());
        let got = map.entries.iter().find(|e| e.seq == 1).unwrap();
        assert_eq!(got.object_id, Some(101));
        assert!(map.warnings.is_empty());
    }

    // The cases below are ported from hutcheb/acd's test_region_map.py and
    // test_conversion_notes.py.

    #[test]
    fn empty_modern_map_has_no_entries() {
        assert_eq!(
            parse(&[0u8; 0x4A], &HashSet::new()).unwrap().entries,
            vec![]
        );
    }

    #[test]
    fn modern_and_legacy_layouts() {
        for legacy in [false, true] {
            let start = if legacy { 0x1C } else { 0x4E };
            let mut rec = vec![0u8; start];
            rec.extend_from_slice(&entry(1, 3, 0x1111_1111));
            rec.extend_from_slice(&entry(4, 6, 0x2222_2222));
            if legacy {
                let n = (rec.len() - 0x1C) as u32;
                rec[0x18..0x1C].copy_from_slice(&n.to_le_bytes());
            } else {
                rec[0x4A..0x4E].copy_from_slice(&36u32.to_le_bytes());
            }
            let ids: Vec<_> = parse(&rec, &HashSet::new())
                .unwrap()
                .entries
                .iter()
                .map(|e| (e.object_id, e.parent_id, e.seq))
                .collect();
            assert_eq!(ids, [(Some(0x1111_1111), 1, 3), (Some(0x2222_2222), 4, 6)]);
        }
    }

    #[test]
    fn truncated_record_is_an_error() {
        let mut rec = vec![0u8; 0x1C + 16];
        rec[0x18..0x1C].copy_from_slice(&32u32.to_le_bytes());
        assert!(parse(&rec, &HashSet::new()).is_err());
    }

    #[test]
    fn modern_length_wins_over_a_colliding_legacy_length() {
        let mut rec = vec![0u8; 0x4E];
        let n = (rec.len() + 16 - 0x1C) as u32;
        rec[0x18..0x1C].copy_from_slice(&n.to_le_bytes());
        rec[0x4A..0x4E].copy_from_slice(&20u32.to_le_bytes());
        for v in [1u32, 2, 3, 4] {
            rec.extend_from_slice(&v.to_le_bytes());
        }
        let e = &parse(&rec, &HashSet::new()).unwrap().entries;
        assert_eq!(e.len(), 1);
        assert_eq!((e[0].object_id, e[0].parent_id), (Some(4), 1));
    }

    #[test]
    fn guessing_offset_0x4e_is_warned_about() {
        let mut rec = vec![0u8; 0x4E + 32];
        rec[0x18..0x1C].copy_from_slice(&999u32.to_le_bytes());
        rec[0x4A..0x4E].copy_from_slice(&999u32.to_le_bytes());
        let map = parse(&rec, &HashSet::from([999_999])).unwrap();
        assert_eq!(map.warnings.len(), 1);
        assert!(map.warnings[0].contains("0x4E"));
    }

    #[test]
    fn gap_repair_warns_only_when_ambiguous() {
        let names = HashMap::from([(5, "MainRoutine".to_string())]);
        // (rungs on disk, known (id, seq), gap seq, recovered id, warnings)
        type Case<'a> = (&'a [u32], &'a [(u32, u32)], u32, Option<u32>, usize);
        let cases: [Case; 3] = [
            (&[10, 11, 12], &[(10, 1), (12, 3)], 2, Some(11), 0),
            (&[10, 11, 12, 13], &[(10, 1), (13, 4)], 2, None, 1),
            (&[10], &[(10, 1)], 2, None, 0),
        ];
        for (rungs, known, gap_seq, want, warnings) in cases {
            let mut map = RegionMap::default();
            for (id, seq) in known {
                map.entries.push(Entry {
                    object_id: Some(*id),
                    parent_id: 5,
                    unknown: 0,
                    seq: *seq,
                });
            }
            map.entries.push(Entry {
                object_id: None,
                parent_id: 5,
                unknown: 0,
                seq: gap_seq,
            });
            repair_gaps(&mut map, rungs, &names);
            let got = map
                .entries
                .iter()
                .find(|e| e.seq == gap_seq)
                .and_then(|e| e.object_id);
            assert_eq!(got, want);
            assert_eq!(map.warnings.len(), warnings);
        }
        let mut map = RegionMap::default();
        map.entries.push(Entry {
            object_id: Some(10),
            parent_id: 5,
            unknown: 0,
            seq: 1,
        });
        map.entries.push(Entry {
            object_id: Some(13),
            parent_id: 5,
            unknown: 0,
            seq: 4,
        });
        map.entries.push(Entry {
            object_id: None,
            parent_id: 5,
            unknown: 0,
            seq: 2,
        });
        repair_gaps(&mut map, &[10, 11, 12, 13], &names);
        assert_eq!(
            map.warnings,
            [
                "Routine 'MainRoutine': a truncated Region Map entry (seq 2) could be any of 2 \
              rungs; that rung will be missing from the export"
            ]
        );
    }
}
