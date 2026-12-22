//! The whole L5X: the `RSLogix5000Content` root and the `Controller`.
//!
//! Ported from `ControllerBuilder`, `Controller.to_xml`, `ProjectBuilder`
//! and `RSLogix5000Content` in hutcheb/acd's `acd/l5x/elements.py`.

use regex::Regex;

use super::controller::{aois, controller_id, controller_tags, data_types, programs, tasks};
use super::modules::{modules, port_defs};
use super::notes::{xml_comment, Notes};
use super::u32_at;
use super::xml::El;
use crate::archive::Archive;
use crate::db::Db;
use crate::error::{Error, Result};
use crate::rx::Rx;

fn bad(msg: &str) -> Error {
    Error::Malformed(msg.into())
}

/// Days since 1970-01-01 to (year, month, day).
fn civil(days: i64) -> (i64, usize, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as usize;
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

/// `strftime("%a %b %d %H:%M:%S %Y")` of seconds since 1970 (UTC).
pub fn ctime(secs: i64) -> String {
    const DAYS: [&str; 7] = ["Thu", "Fri", "Sat", "Sun", "Mon", "Tue", "Wed"];
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let (y, m, d) = civil(days);
    format!(
        "{} {} {d:02} {:02}:{:02}:{:02} {y}",
        DAYS[days.rem_euclid(7) as usize],
        MONTHS[m - 1],
        rem / 3600,
        (rem / 60) % 60,
        rem % 60
    )
}

/// A FILETIME as Python's `datetime(1601,1,1) + timedelta(seconds=ft/1e7)`
/// prints it: whole seconds, with the microsecond rounding that can carry
/// into the next second.
fn filetime_ctime(ft: u64) -> String {
    let mut secs = (ft / 10_000_000) as i64;
    if ft % 10_000_000 >= 9_999_995 {
        secs += 1;
    }
    ctime(secs - 11_644_473_600)
}

fn utf16_lossy(b: &[u8]) -> String {
    let units: Vec<u16> = b
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect();
    let mut s = String::from_utf16_lossy(&units);
    if b.len() % 2 == 1 {
        s.push('\u{FFFD}');
    }
    s
}

/// The project's root attributes from QuickInfo.XML.
struct QuickInfo {
    target_name: String,
    schema_revision: String,
    software_revision: String,
}

fn unescape(s: &str) -> String {
    s.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

fn quick_info(bytes: &[u8]) -> Result<QuickInfo> {
    let text = if bytes.starts_with(&[0xFF, 0xFE]) {
        utf16_lossy(&bytes[2..])
    } else {
        String::from_utf8_lossy(bytes)
            .trim_start_matches('\u{feff}')
            .to_string()
    };
    let el = Regex::new(
        r"<([A-Za-z_][\w.-]*)((?:\s+[\w:.-]+\s*=\s*(?:\x22[^\x22]*\x22|'[^']*'))*)\s*/?>",
    )
    .expect("valid regex");
    let at = Regex::new(r#"([\w:.-]+)\s*=\s*(?:"([^"]*)"|'([^']*)')"#).expect("valid regex");
    let attrs = |s: &str| -> Vec<(String, String)> {
        at.captures_iter(s)
            .map(|c| {
                let v = c.get(2).or(c.get(3)).map_or("", |m| m.as_str());
                (c[1].to_string(), unescape(v))
            })
            .collect()
    };
    let elements: Vec<(String, Vec<(String, String)>)> = el
        .captures_iter(&text)
        .map(|c| (c[1].to_string(), attrs(c.get(2).map_or("", |m| m.as_str()))))
        .collect();
    let get = |name: &str, key: &str| -> Option<String> {
        elements
            .iter()
            .skip(1)
            .find(|(n, _)| n == name)
            .and_then(|(_, a)| a.iter().find(|(k, _)| k == key).map(|(_, v)| v.clone()))
    };
    let (_, root) = elements
        .first()
        .ok_or_else(|| bad("QuickInfo.XML has no root element"))?;
    let target_name = root
        .iter()
        .find(|(k, _)| k == "Name")
        .map(|(_, v)| v.clone())
        .ok_or_else(|| bad("QuickInfo.XML root has no Name"))?;
    let schema_revision = match (get("SchemaVersion", "Major"), get("SchemaVersion", "Minor")) {
        (Some(a), Some(b)) => format!("{a}.{b}"),
        _ => "1.0".into(),
    };
    let device = || match (
        get("DeviceIdentity", "MajorRevision"),
        get("DeviceIdentity", "MinorRevision"),
    ) {
        (Some(a), Some(b)) => format!("{a}.{b}"),
        _ => "33.01".into(),
    };
    let ver = Regex::new(r"v(\d+\.\d+)$").expect("valid regex");
    let software_revision = match get("SWVersion", "String") {
        Some(s) => ver
            .captures(s.trim())
            .map(|c| c[1].to_string())
            .unwrap_or_else(device),
        None => device(),
    };
    Ok(QuickInfo {
        target_name,
        schema_revision,
        software_revision,
    })
}

/// Convert one ACD archive to L5X text, starting with the XML declaration.
/// `export_date` goes into the ExportDate attribute as is.
pub fn to_l5x(archive: &Archive, export_date: &str) -> Result<String> {
    let db = Db::load(archive)?;
    let mut notes = Notes::default();
    for n in &db.notes {
        notes.warn(n.clone(), "");
    }
    let qi = quick_info(&archive.file("QuickInfo.XML")?)?;

    let ctl = controller_id(&db)?;
    let obj = db
        .get(ctl)
        .ok_or_else(|| bad("controller object is missing"))?;
    let r = Rx::parse(&obj.record)?;
    let ext = |id| r.attr(id);
    let utf16_attr = |id| match ext(id) {
        Some(v) if v.len() >= 2 => utf16_lossy(&v[..v.len() - 2]),
        _ => String::new(),
    };
    let sfc_execution_control = utf16_attr(0x6F);
    let sfc_restart_position = utf16_attr(0x70);
    let sfc_last_scan = utf16_attr(0x71);

    let mut comm_path_prefix = None;
    if let Some(v) = ext(0x6A) {
        let s = utf16_lossy(v).trim_end_matches('\0').to_string();
        if !s.is_empty() {
            comm_path_prefix = Some(s);
        }
    } else {
        let at = 82
            + r.attributes
                .iter()
                .map(|a| 8 + a.value.len())
                .sum::<usize>();
        let tail = obj.record.get(at..).unwrap_or(&[]);
        if tail.len() >= 8 {
            let id = u32_at(tail, 0).unwrap_or(0);
            let len = u32_at(tail, 4).unwrap_or(0) as usize;
            if id == 0x6A && len >= 4 {
                let n = len - 4;
                if tail.len() >= 8 + n && n > 0 {
                    let s = utf16_lossy(&tail[8..8 + n])
                        .trim_end_matches('\0')
                        .to_string();
                    if !s.is_empty() {
                        comm_path_prefix = Some(s);
                    }
                }
            }
        }
    }

    let project_sn = match ext(0x75) {
        Some(v) => {
            let v: [u8; 4] = v
                .try_into()
                .map_err(|_| bad("controller serial number is not 4 bytes"))?;
            let h = format!("{:08x}", u32::from_le_bytes(v));
            format!("16#{}_{}", &h[..4], &h[4..])
        }
        None => "Unknown".into(),
    };
    let date = |id| -> Result<String> {
        let v: [u8; 8] = ext(id)
            .ok_or_else(|| bad("controller has no project date"))?
            .try_into()
            .map_err(|_| bad("controller project date is not 8 bytes"))?;
        Ok(filetime_ctime(u64::from_le_bytes(v)))
    };
    let last_modified_date = date(0x66)?;
    let project_creation_date = date(0x65)?;
    let major_fault_program = ext(0x68)
        .filter(|v| v.len() >= 4)
        .and_then(|v| u32_at(v, 0))
        .filter(|id| *id != 0 && *id != 0xFFFF_FFFF)
        .and_then(|id| db.get(id))
        .map(|o| o.name.clone());
    let redundancy_enabled = ext(0x01).and_then(|v| v.get(0x0E)).is_some_and(|b| *b != 0);

    let (types_user, types_all) = data_types(&db, ctl)?;
    let tags = controller_tags(&db, ctl, &mut notes)?;
    let (progs, schedule_ids) = programs(&db, ctl, redundancy_enabled, &mut notes)?;
    let task_list = tasks(&db, ctl, &schedule_ids)?;
    let aoi_list = aois(&db, ctl, &mut notes)?;
    let mods = modules(&db, ctl);

    let root = mods.iter().find(|m| m.major_fault == "true");
    let processor_type = mods
        .iter()
        .find(|m| m.major_fault == "true" && !m.catalog_number.is_empty())
        .map(|m| m.catalog_number.clone());
    let local = mods.iter().find(|m| m.name == "Local").or(root);
    let (major_rev, minor_rev) = local.map_or(("0".into(), "0".into()), |m| {
        (m.major.to_string(), m.minor.to_string())
    });
    let comm_path = match (&comm_path_prefix, root) {
        (Some(p), Some(m)) => Some(format!("{p}{}", m.slot)),
        _ => None,
    };

    let open = El::new("Controller")
        .attr("Use", "Target")
        .attr("Name", &obj.name)
        .opt("ProcessorType", processor_type.as_deref())
        .attr("MajorRev", &major_rev)
        .attr("MinorRev", &minor_rev)
        .opt("MajorFaultProgram", major_fault_program.as_deref())
        .attr("ProjectCreationDate", &project_creation_date)
        .attr("LastModifiedDate", &last_modified_date)
        .attr("SFCExecutionControl", &sfc_execution_control)
        .attr("SFCRestartPosition", &sfc_restart_position)
        .attr("SFCLastScan", &sfc_last_scan)
        .opt("CommPath", comm_path.as_deref())
        .attr("ProjectSN", &project_sn)
        .attr("MatchProjectToController", "false")
        .attr("CanUseRPIFromProducer", "false")
        .attr("InhibitAutomaticFirmwareUpdate", "0")
        .attr("PassThroughConfiguration", "EnabledWithAppend")
        .attr("DownloadProjectDocumentationAndExtendedProperties", "true")
        .attr("DownloadProjectCustomProperties", "true")
        .attr("ReportMinorOverflow", "false")
        .attr("AutoDiagsEnabled", "false")
        .attr("WebServerEnabled", "false")
        .finish();
    let open = &open[..open.find('>').map_or(open.len(), |i| i + 1)];

    fn section(name: &str, items: Vec<String>) -> String {
        if items.is_empty() {
            format!("<{name}/>")
        } else {
            format!("<{name}>{}</{name}>", items.concat())
        }
    }
    let eth = match root {
        None => "<EthernetPorts/>".to_string(),
        Some(m) => {
            let n = port_defs(m.identity())
                .unwrap_or(&[])
                .iter()
                .filter(|d| d.port_type == "Ethernet")
                .count();
            if n == 0 {
                "<EthernetPorts/>".to_string()
            } else {
                let inner: String = (1..=n)
                    .map(|i| {
                        format!("<EthernetPort Port=\"{i}\" Label=\"{i}\" PortEnabled=\"true\"/>")
                    })
                    .collect();
                format!("<EthernetPorts>{inner}</EthernetPorts>")
            }
        }
    };
    let controller = [
        open.to_string(),
        "<Description></Description>".into(),
        format!(
            "<RedundancyInfo Enabled=\"{}\" KeepTestEditsOnSwitchOver=\"false\"/>",
            if redundancy_enabled { "true" } else { "false" }
        ),
        "<Security Code=\"0\" ChangesToDetect=\"16#ffff_ffff_ffff_ffff\"/>".into(),
        "<SafetyInfo/>".into(),
        section("DataTypes", types_user.iter().map(|d| d.to_xml()).collect()),
        section("Modules", mods.iter().map(|m| m.to_xml()).collect()),
        section(
            "AddOnInstructionDefinitions",
            aoi_list.iter().map(|a| a.to_xml()).collect(),
        ),
        section("Tags", tags.iter().map(|t| t.to_xml(&types_all)).collect()),
        section(
            "Programs",
            progs.iter().map(|p| p.to_xml(&types_all)).collect(),
        ),
        section("Tasks", task_list.iter().map(|t| t.to_xml()).collect()),
        "<CST MasterID=\"0\"/>".into(),
        "<WallClockTime LocalTimeAdjustment=\"0\" TimeZone=\"0\"/>".into(),
        "<Trends/>".into(),
        "<DataLogs/>".into(),
        "<TimeSynchronize Priority1=\"128\" Priority2=\"128\" PTPEnable=\"true\"/>".into(),
        eth,
        "</Controller>".into(),
    ]
    .concat();

    let root_el = El::new("RSLogix5000Content")
        .child(&controller)
        .attr("SchemaRevision", &qi.schema_revision)
        .attr("SoftwareRevision", &qi.software_revision)
        .attr("TargetName", &qi.target_name)
        .attr("TargetType", "Controller")
        .attr("ContainsContext", "false")
        .attr("ExportDate", export_date)
        .attr(
            "ExportOptions",
            "NoRawData L5KData DecoratedData ForceProtectedEncoding AllProjDocTrans",
        )
        .finish();
    Ok(format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n{}{root_el}",
        xml_comment(&notes.current())
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ctime_matches_python() {
        assert_eq!(ctime(0), "Thu Jan 01 00:00:00 1970");
        assert_eq!(ctime(1_666_194_530), "Wed Oct 19 15:48:50 2022");
    }
}
