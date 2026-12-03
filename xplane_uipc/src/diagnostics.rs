//! Dataref lifecycle diagnostics: the user aircraft's identity, dataref
//! lifecycle events, and dataref dumps (from the menu, or on a schedule after
//! the user aircraft loads).
//!
//! Everything that calls the SDK runs on X-Plane's main thread: plugin entry
//! points, the message handler, the flight loop and the menu handler.

#[allow(non_upper_case_globals)]
#[allow(non_camel_case_types)]
#[allow(non_snake_case)]
#[allow(dead_code)]
mod bindings {
    include!(concat!(env!("OUT_DIR"), "/bindings.rs"));
}
use bindings::*;

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::ffi::{CStr, CString, c_char, c_void};
use std::fmt::Display;
use std::io::{self, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};
use std::time::Instant;

use ipc_host::runtime_level::RuntimeLevel;

/// Level for lifecycle event lines: `[log_levels] dataref_lifecycle`.
pub static DATAREF_LIFECYCLE_LOG_LEVEL: RuntimeLevel = RuntimeLevel::new();

/// A dataref that ships with the sim; its owner is taken to be X-Plane's own.
const SIM_OWNER_PROBE: &str = "sim/time/total_running_time_sec";
const NOTIFICATIONS_FEATURE: &CStr = c"XPLM_WANTS_DATAREF_NOTIFICATIONS";
/// Array elements shown in a dump's value column.
const ARRAY_HEAD: usize = 8;
/// Bytes of byte data shown in a dump's value column.
const DATA_HEAD: usize = 64;
/// Owner ID used when a dataref's info can't be read (`XPLM_NO_PLUGIN_ID`).
const NO_OWNER: i32 = -1;
pub const DEFAULT_SCHEDULE: [f64; 7] = [0.0, 1.0, 2.0, 5.0, 10.0, 20.0, 30.0];
pub const TSV_HEADER: &str = "index\tname\ttypes\twritable\tgood\towner_id\towner_name\tvalue";

// ─── Configuration ────────────────────────────────────────────────────────────

/// `[diagnostics]` as written in `config.toml`.
#[derive(Debug, Default, serde::Deserialize)]
pub struct RawDiagnostics {
    pub dump_on_aircraft_load: Option<bool>,
    pub dump_scope: Option<String>,
    pub dump_schedule_secs: Option<Vec<f64>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DumpScope {
    /// Datarefs registered by plugins.
    Plugins,
    /// Every dataref, X-Plane's own included.
    All,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DiagnosticsConfig {
    pub dump_on_aircraft_load: bool,
    pub scope: DumpScope,
    /// Delays in seconds after the user plane loads, ascending, no duplicates.
    pub schedule: Vec<f64>,
}

impl Default for DiagnosticsConfig {
    fn default() -> Self {
        Self {
            dump_on_aircraft_load: false,
            scope: DumpScope::Plugins,
            schedule: DEFAULT_SCHEDULE.to_vec(),
        }
    }
}

impl DiagnosticsConfig {
    /// Build the config from `[diagnostics]`, with a warning for each invalid value.
    pub fn from_raw(raw: &RawDiagnostics) -> (Self, Vec<String>) {
        let mut warnings = Vec::new();
        let scope = match raw.dump_scope.as_deref() {
            None => DumpScope::Plugins,
            Some(s) if s.eq_ignore_ascii_case("plugins") => DumpScope::Plugins,
            Some(s) if s.eq_ignore_ascii_case("all") => DumpScope::All,
            Some(s) => {
                warnings.push(format!(
                    "Invalid dump_scope '{}' in config.toml [diagnostics]. Falling back to plugins.",
                    s
                ));
                DumpScope::Plugins
            }
        };
        let schedule = match &raw.dump_schedule_secs {
            None => DEFAULT_SCHEDULE.to_vec(),
            Some(delays) => normalise_schedule(delays, &mut warnings),
        };
        let config = Self {
            dump_on_aircraft_load: raw.dump_on_aircraft_load.unwrap_or(false),
            scope,
            schedule,
        };
        (config, warnings)
    }
}

/// Drop negative and non-finite delays (with a warning), sort, and drop duplicates.
fn normalise_schedule(delays: &[f64], warnings: &mut Vec<String>) -> Vec<f64> {
    let mut schedule: Vec<f64> = Vec::with_capacity(delays.len());
    for &delay in delays {
        if delay.is_finite() && delay >= 0.0 {
            schedule.push(delay);
        } else {
            warnings.push(format!(
                "Ignoring invalid delay {} in config.toml [diagnostics] dump_schedule_secs",
                delay
            ));
        }
    }
    schedule.sort_by(f64::total_cmp);
    schedule.dedup();
    schedule
}

// ─── Schedule ─────────────────────────────────────────────────────────────────

/// Dumps still to run after a user plane load.
///
/// Delays count from the first flight-loop tick after the load, not from the
/// message: aircraft plugins only register their datarefs while the aircraft
/// loads, which takes anywhere from a few seconds to a minute and a half.
#[derive(Debug)]
pub struct Schedule {
    loaded_at: Instant,
    first_tick: Option<Instant>,
    pending: VecDeque<f64>,
}

/// When a scheduled dump actually ran.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DumpTiming {
    /// Seconds since the first flight-loop tick after the load.
    pub since_first_tick: f64,
    /// Seconds since the plane-loaded message.
    pub since_load: f64,
}

impl Schedule {
    pub fn new(loaded_at: Instant, delays: &[f64]) -> Self {
        Self {
            loaded_at,
            first_tick: None,
            pending: delays.iter().copied().collect(),
        }
    }

    /// The next dump due at the tick `now`, as (scheduled delay, timing). The
    /// first call marks the first tick. At most one dump per call, so one tick
    /// never runs two dumps.
    pub fn due(&mut self, now: Instant) -> Option<(f64, DumpTiming)> {
        let next = *self.pending.front()?;
        let first_tick = *self.first_tick.get_or_insert(now);
        let since_first_tick = now.saturating_duration_since(first_tick).as_secs_f64();
        if since_first_tick >= next {
            self.pending.pop_front();
            let since_load = now.saturating_duration_since(self.loaded_at).as_secs_f64();
            Some((
                next,
                DumpTiming {
                    since_first_tick,
                    since_load,
                },
            ))
        } else {
            None
        }
    }

    pub fn is_done(&self) -> bool {
        self.pending.is_empty()
    }
}

/// `T+<n>s`, the label of a scheduled dump.
pub fn delay_label(delay: f64) -> String {
    format!("T+{}s", delay)
}

// ─── Records and values ───────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq)]
pub enum RawValue {
    Int(i32),
    Float(f32),
    Double(f64),
    IntArray { len: usize, head: Vec<i32> },
    FloatArray { len: usize, head: Vec<f32> },
    Data { len: usize, head: Vec<u8> },
    Unreadable,
}

/// One dataref, as listed in a dump.
#[derive(Debug, Clone, PartialEq)]
pub struct RefRecord {
    /// Registration index, stable for the whole sim run.
    pub index: usize,
    pub name: String,
    pub types: i32,
    pub writable: bool,
    /// Valid and not orphaned.
    pub good: bool,
    pub owner: i32,
    pub value: RawValue,
}

/// The value column. Never contains a tab or newline.
pub fn format_value(value: &RawValue) -> String {
    match value {
        RawValue::Int(v) => v.to_string(),
        RawValue::Float(v) => v.to_string(),
        RawValue::Double(v) => v.to_string(),
        RawValue::IntArray { len, head } => format_array(*len, head),
        RawValue::FloatArray { len, head } => format_array(*len, head),
        RawValue::Data { len, head } => {
            // Strings are usually NUL-padded; the padding says nothing.
            let end = head.iter().rposition(|&b| b != 0).map_or(0, |i| i + 1);
            format!("len={} \"{}\"", len, escape_bytes(&head[..end]))
        }
        RawValue::Unreadable => "-".to_string(),
    }
}

fn format_array<T: Display>(len: usize, head: &[T]) -> String {
    let items: Vec<String> = head.iter().map(ToString::to_string).collect();
    let more = if len > head.len() { ", ..." } else { "" };
    format!("len={} [{}{}]", len, items.join(", "), more)
}

/// Printable ASCII as is; backslash, tab, CR and LF as `\\`, `\t`, `\r`,
/// `\n`; any other byte as `\xNN`.
pub fn escape_bytes(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len());
    for &b in bytes {
        match b {
            b'\\' => out.push_str("\\\\"),
            b'\t' => out.push_str("\\t"),
            b'\n' => out.push_str("\\n"),
            b'\r' => out.push_str("\\r"),
            0x20..=0x7e => out.push(b as char),
            _ => out.push_str(&format!("\\x{:02X}", b)),
        }
    }
    out
}

/// Escape a text field the same way as [`escape_bytes`], keeping non-ASCII text.
pub fn escape_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            c if c.is_control() => out.push_str(&format!("\\x{:02X}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

/// Type names joined with `|`, e.g. `float|double`; `-` for none.
pub fn types_text(types: i32) -> String {
    let names: Vec<&str> = [
        (xplmType_Int, "int"),
        (xplmType_Float, "float"),
        (xplmType_Double, "double"),
        (xplmType_FloatArray, "float[]"),
        (xplmType_IntArray, "int[]"),
        (xplmType_Data, "data"),
    ]
    .into_iter()
    .filter(|(bit, _)| types & *bit != 0)
    .map(|(_, name)| name)
    .collect();
    if names.is_empty() {
        "-".to_string()
    } else {
        names.join("|")
    }
}

// ─── Owners and scope ─────────────────────────────────────────────────────────

/// Plugin names by ID, and which owner ID is X-Plane itself.
pub struct OwnerNames {
    pub names: HashMap<i32, String>,
    pub sim_owner: Option<i32>,
}

impl OwnerNames {
    pub fn label(&self, owner: i32) -> &str {
        if Some(owner) == self.sim_owner {
            "X-Plane"
        } else {
            self.names.get(&owner).map_or("-", String::as_str)
        }
    }
}

/// Whether a dump lists the record. With the sim owner unknown, `Plugins`
/// can't tell X-Plane's datarefs apart and lists everything.
pub fn in_scope(record: &RefRecord, scope: DumpScope, sim_owner: Option<i32>) -> bool {
    match (scope, sim_owner) {
        (DumpScope::Plugins, Some(sim)) => record.owner != sim,
        _ => true,
    }
}

/// Listed datarefs per owner label.
pub fn owner_counts(listed: &[&RefRecord], owners: &OwnerNames) -> BTreeMap<String, usize> {
    let mut counts = BTreeMap::new();
    for record in listed {
        *counts
            .entry(owners.label(record.owner).to_string())
            .or_insert(0) += 1;
    }
    counts
}

// ─── Dump output ──────────────────────────────────────────────────────────────

pub fn write_tsv<W: Write>(
    out: &mut W,
    listed: &[&RefRecord],
    owners: &OwnerNames,
) -> io::Result<()> {
    writeln!(out, "{}", TSV_HEADER)?;
    for r in listed {
        writeln!(
            out,
            "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
            r.index,
            escape_text(&r.name),
            types_text(r.types),
            u8::from(r.writable),
            u8::from(r.good),
            r.owner,
            escape_text(owners.label(r.owner)),
            format_value(&r.value),
        )?;
    }
    Ok(())
}

/// `<timestamp>_<acf>_<label>.tsv`, with characters unsafe in a file name replaced.
pub fn dump_file_name(timestamp: &str, acf_stem: &str, label: &str) -> String {
    let acf: String = acf_stem
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || "-_.+".contains(c) {
                c
            } else {
                '_'
            }
        })
        .collect();
    let acf = if acf.is_empty() {
        "unknown".to_string()
    } else {
        acf
    };
    format!("{}_{}_{}.tsv", timestamp, acf, label)
}

/// The `.acf` file name without its extension.
pub fn acf_stem(file_name: &str) -> &str {
    Path::new(file_name)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("")
}

/// What changed between two dumps, by registration index.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct DumpDiff {
    pub new: usize,
    pub orphaned: usize,
    pub revived: usize,
}

/// Compare `good` flags of all datarefs, indexed by registration index.
pub fn diff(previous: &[bool], current: &[bool]) -> DumpDiff {
    let mut d = DumpDiff {
        new: current.len().saturating_sub(previous.len()),
        ..Default::default()
    };
    for (was, is) in previous.iter().zip(current) {
        match (was, is) {
            (true, false) => d.orphaned += 1,
            (false, true) => d.revived += 1,
            _ => {}
        }
    }
    d
}

pub fn summary_line(
    label: &str,
    path: &Path,
    listed: usize,
    counts: &BTreeMap<String, usize>,
    d: &DumpDiff,
    took_ms: u128,
    timing: Option<DumpTiming>,
) -> String {
    let at = timing
        .map(|t| {
            format!(
                " at {:.2}s after the first frame ({:.2}s after aircraft load)",
                t.since_first_tick, t.since_load
            )
        })
        .unwrap_or_default();
    let owners: Vec<String> = counts.iter().map(|(o, n)| format!("{}={}", o, n)).collect();
    format!(
        "Dataref dump '{}'{}: {} datarefs listed in {}; since previous dump: {} new, {} good->orphaned, {} orphaned->good; per owner: {}; took {} ms",
        label,
        at,
        listed,
        path.display(),
        d.new,
        d.orphaned,
        d.revived,
        owners.join(", "),
        took_ms
    )
}

// ─── Global state ─────────────────────────────────────────────────────────────

struct DiagState {
    config: DiagnosticsConfig,
    sim_owner: Option<i32>,
    /// `good` of every dataref at the previous dump, by registration index.
    previous_good: Vec<bool>,
    schedule: Option<Schedule>,
    /// Total from the last `DATAREFS_ADDED` (or plugin start).
    dataref_count: i32,
}

static STATE: LazyLock<Mutex<DiagState>> = LazyLock::new(|| {
    Mutex::new(DiagState {
        config: DiagnosticsConfig::default(),
        sim_owner: None,
        previous_good: Vec::new(),
        schedule: None,
        dataref_count: 0,
    })
});

/// Apply `[diagnostics]`. Takes effect on the next user plane load.
pub fn set_config(raw: &RawDiagnostics) {
    let (config, warnings) = DiagnosticsConfig::from_raw(raw);
    for w in warnings {
        tracing::warn!("{}", w);
    }
    STATE.lock().unwrap().config = config;
}

// ─── SDK layer ────────────────────────────────────────────────────────────────

/// Request dataref notifications and find X-Plane's own owner ID. Call from
/// `XPluginStart`, after tracing is set up.
pub fn init() {
    // SAFETY: main thread; the feature name is a NUL-terminated literal.
    let has_notifications = unsafe { XPLMHasFeature(NOTIFICATIONS_FEATURE.as_ptr()) } != 0;
    if has_notifications {
        unsafe { XPLMEnableFeature(NOTIFICATIONS_FEATURE.as_ptr(), 1) };
    } else {
        tracing::warn!(
            "X-Plane doesn't offer XPLM_WANTS_DATAREF_NOTIFICATIONS; datarefs-added events won't be logged"
        );
    }

    let sim_owner = find_dataref(SIM_OWNER_PROBE)
        .and_then(dataref_info)
        .map(|info| info.owner);
    let count = dataref_count();
    match sim_owner {
        Some(owner) => tracing::info!(
            "X-Plane's own datarefs report owner plugin ID {} (from {}); {} datarefs registered at plugin start",
            owner,
            SIM_OWNER_PROBE,
            count
        ),
        None => tracing::warn!(
            "Couldn't read the owner of {}; dumps with dump_scope = \"plugins\" will list every dataref",
            SIM_OWNER_PROBE
        ),
    }
    let mut state = STATE.lock().unwrap();
    state.sim_owner = sim_owner;
    state.dataref_count = count;
}

/// Handle an X-Plane message: lifecycle lines, aircraft identity, scheduled dumps.
pub fn on_message(msg: i32, param: *mut c_void) {
    let user_plane = param as isize as i32 == 0;
    match msg {
        XPLM_MSG_PLANE_LOADED if user_plane => on_user_plane_loaded(),
        XPLM_MSG_PLANE_UNLOADED if user_plane => log_lifecycle("user plane unloaded", ""),
        XPLM_MSG_LIVERY_LOADED if user_plane => log_lifecycle("user plane livery loaded", ""),
        XPLM_MSG_DATAREFS_ADDED => {
            let total = if param.is_null() {
                dataref_count()
            } else {
                // SAFETY: X-Plane passes a pointer to the new 32-bit total.
                unsafe { *(param as *const i32) }
            };
            let previous = std::mem::replace(&mut STATE.lock().unwrap().dataref_count, total);
            ipc_host::log_at!(
                DATAREF_LIFECYCLE_LOG_LEVEL,
                "Dataref lifecycle: datarefs added at {:.2}s elapsed, total {} -> {}",
                elapsed_time(),
                previous,
                total
            );
        }
        _ => {}
    }
}

fn log_lifecycle(event: &str, extra: &str) {
    ipc_host::log_at!(
        DATAREF_LIFECYCLE_LOG_LEVEL,
        "Dataref lifecycle: {} at {:.2}s elapsed, {} datarefs registered{}",
        event,
        elapsed_time(),
        dataref_count(),
        extra
    );
}

fn on_user_plane_loaded() {
    let loaded_at = Instant::now();
    log_lifecycle("user plane loaded", "");

    let id = read_identity();
    tracing::info!(
        "User aircraft: file '{}', path '{}', ui_name '{}', ICAO '{}', description '{}', author '{}'",
        id.file,
        id.path,
        id.ui_name,
        id.icao,
        id.descrip,
        id.author
    );

    let config = STATE.lock().unwrap().config.clone();
    // A new load cancels any dumps still pending from the previous one.
    STATE.lock().unwrap().schedule = None;
    if config.dump_on_aircraft_load {
        dump("msg", None);
        STATE.lock().unwrap().schedule = Some(Schedule::new(loaded_at, &config.schedule));
    }
}

/// Run the next scheduled dump if it's due. Call once per flight-loop tick.
pub fn run_due_dump() {
    let due = {
        let mut state = STATE.lock().unwrap();
        let Some(schedule) = state.schedule.as_mut() else {
            return;
        };
        let due = schedule.due(Instant::now());
        if schedule.is_done() {
            state.schedule = None;
        }
        due
    };
    if let Some((delay, timing)) = due {
        dump(&delay_label(delay), Some(timing));
    }
}

/// Write one dump and log its summary. Errors are logged, never raised.
pub fn dump(label: &str, timing: Option<DumpTiming>) {
    let started = Instant::now();
    let records = read_records();
    let (scope, sim_owner) = {
        let state = STATE.lock().unwrap();
        (state.config.scope, state.sim_owner)
    };
    if scope == DumpScope::Plugins && sim_owner.is_none() {
        tracing::warn!(
            "X-Plane's own datarefs can't be told apart; dump '{}' lists every dataref",
            label
        );
    }
    let owners = OwnerNames {
        names: plugin_names(),
        sim_owner,
    };
    let listed: Vec<&RefRecord> = records
        .iter()
        .filter(|r| in_scope(r, scope, sim_owner))
        .collect();

    let dir = dumps_dir();
    let timestamp = chrono::Local::now()
        .format("%Y-%m-%dT%H-%M-%S.%3fZ")
        .to_string();
    let path = dir.join(dump_file_name(
        &timestamp,
        acf_stem(&aircraft_file()),
        label,
    ));
    if let Err(e) = write_dump_file(&dir, &path, &listed, &owners) {
        tracing::error!("Failed to write dataref dump {}: {}", path.display(), e);
        return;
    }

    let current: Vec<bool> = records.iter().map(|r| r.good).collect();
    let d = {
        let mut state = STATE.lock().unwrap();
        let d = diff(&state.previous_good, &current);
        state.previous_good = current;
        d
    };
    tracing::info!(
        "{}",
        summary_line(
            label,
            &path,
            listed.len(),
            &owner_counts(&listed, &owners),
            &d,
            started.elapsed().as_millis(),
            timing,
        )
    );
}

fn write_dump_file(
    dir: &Path,
    path: &Path,
    listed: &[&RefRecord],
    owners: &OwnerNames,
) -> io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let mut out = BufWriter::new(std::fs::File::create(path)?);
    write_tsv(&mut out, listed, owners)?;
    out.flush()
}

fn dumps_dir() -> PathBuf {
    PathBuf::from(format!(
        "{}Resources/plugins/xplane-uipc/dataref-dumps",
        crate::get_system_path()
    ))
}

fn dataref_count() -> i32 {
    unsafe { XPLMCountDataRefs() }
}

fn elapsed_time() -> f32 {
    unsafe { XPLMGetElapsedTime() }
}

fn find_dataref(name: &str) -> Option<XPLMDataRef> {
    let cs = CString::new(name).ok()?;
    let handle = unsafe { XPLMFindDataRef(cs.as_ptr()) };
    (!handle.is_null()).then_some(handle)
}

fn dataref_info(handle: XPLMDataRef) -> Option<XPLMDataRefInfo_t> {
    if handle.is_null() {
        return None;
    }
    // SAFETY: a plain C struct; zero is a valid value for every field.
    let mut info: XPLMDataRefInfo_t = unsafe { std::mem::zeroed() };
    info.structSize = std::mem::size_of::<XPLMDataRefInfo_t>() as i32;
    unsafe { XPLMGetDataRefInfo(handle, &mut info) };
    Some(info)
}

/// Every registered dataref, in registration order.
fn read_records() -> Vec<RefRecord> {
    let count = dataref_count().max(0);
    let mut handles: Vec<XPLMDataRef> = vec![std::ptr::null_mut(); count as usize];
    if count > 0 {
        unsafe { XPLMGetDataRefsByIndex(0, count, handles.as_mut_ptr()) };
    }
    handles
        .into_iter()
        .enumerate()
        .map(|(index, handle)| read_record(index, handle))
        .collect()
}

fn read_record(index: usize, handle: XPLMDataRef) -> RefRecord {
    let Some(info) = dataref_info(handle) else {
        return RefRecord {
            index,
            name: "-".to_string(),
            types: 0,
            writable: false,
            good: false,
            owner: NO_OWNER,
            value: RawValue::Unreadable,
        };
    };
    let name = if info.name.is_null() {
        "-".to_string()
    } else {
        unsafe { CStr::from_ptr(info.name) }
            .to_string_lossy()
            .into_owned()
    };
    RefRecord {
        index,
        name,
        types: info.type_,
        writable: info.writable != 0,
        good: unsafe { XPLMIsDataRefGood(handle) } != 0,
        owner: info.owner,
        // Orphaned datarefs read as 0, which is safe and worth seeing.
        value: read_value(handle, info.type_),
    }
}

fn read_value(h: XPLMDataRef, types: i32) -> RawValue {
    let null = std::ptr::null_mut();
    unsafe {
        if types & xplmType_Double != 0 {
            RawValue::Double(XPLMGetDatad(h))
        } else if types & xplmType_Float != 0 {
            RawValue::Float(XPLMGetDataf(h))
        } else if types & xplmType_Int != 0 {
            RawValue::Int(XPLMGetDatai(h))
        } else if types & xplmType_FloatArray != 0 {
            let len = XPLMGetDatavf(h, null as *mut f32, 0, 0).max(0) as usize;
            let mut head = vec![0f32; len.min(ARRAY_HEAD)];
            let got = XPLMGetDatavf(h, head.as_mut_ptr(), 0, head.len() as i32);
            head.truncate(got.clamp(0, head.len() as i32) as usize);
            RawValue::FloatArray { len, head }
        } else if types & xplmType_IntArray != 0 {
            let len = XPLMGetDatavi(h, null as *mut i32, 0, 0).max(0) as usize;
            let mut head = vec![0i32; len.min(ARRAY_HEAD)];
            let got = XPLMGetDatavi(h, head.as_mut_ptr(), 0, head.len() as i32);
            head.truncate(got.clamp(0, head.len() as i32) as usize);
            RawValue::IntArray { len, head }
        } else if types & xplmType_Data != 0 {
            let len = XPLMGetDatab(h, null, 0, 0).max(0) as usize;
            let mut head = vec![0u8; len.min(DATA_HEAD)];
            let got = XPLMGetDatab(h, head.as_mut_ptr() as *mut c_void, 0, head.len() as i32);
            head.truncate(got.clamp(0, head.len() as i32) as usize);
            RawValue::Data { len, head }
        } else {
            RawValue::Unreadable
        }
    }
}

fn plugin_names() -> HashMap<i32, String> {
    let count = unsafe { XPLMCountPlugins() };
    (0..count)
        .filter_map(|i| {
            let id = unsafe { XPLMGetNthPlugin(i) };
            if id < 0 {
                return None;
            }
            let mut name = [0u8; 256];
            let null = std::ptr::null_mut();
            unsafe { XPLMGetPluginInfo(id, name.as_mut_ptr() as *mut c_char, null, null, null) };
            Some((id, c_buf_to_string(&name)))
        })
        .collect()
}

struct AircraftIdentity {
    file: String,
    path: String,
    ui_name: String,
    icao: String,
    descrip: String,
    author: String,
}

fn read_identity() -> AircraftIdentity {
    let (file, path) = aircraft_model();
    AircraftIdentity {
        file: or_dash(file),
        path: or_dash(path),
        ui_name: read_string_dataref("sim/aircraft/view/acf_ui_name"),
        icao: read_string_dataref("sim/aircraft/view/acf_ICAO"),
        descrip: read_string_dataref("sim/aircraft/view/acf_descrip"),
        author: read_string_dataref("sim/aircraft/view/acf_author"),
    }
}

/// The user plane's `.acf` file name and path.
fn aircraft_model() -> (String, String) {
    let mut file = [0u8; 256];
    let mut path = [0u8; 512];
    unsafe {
        XPLMGetNthAircraftModel(
            0,
            file.as_mut_ptr() as *mut c_char,
            path.as_mut_ptr() as *mut c_char,
        )
    };
    (c_buf_to_string(&file), c_buf_to_string(&path))
}

fn aircraft_file() -> String {
    aircraft_model().0
}

fn read_string_dataref(name: &str) -> String {
    let Some(h) = find_dataref(name) else {
        return "-".to_string();
    };
    let len = unsafe { XPLMGetDatab(h, std::ptr::null_mut(), 0, 0) };
    if len <= 0 {
        return "-".to_string();
    }
    let mut buf = vec![0u8; len as usize];
    let got = unsafe { XPLMGetDatab(h, buf.as_mut_ptr() as *mut c_void, 0, len) };
    buf.truncate(got.clamp(0, len) as usize);
    or_dash(c_buf_to_string(&buf).trim().to_string())
}

fn c_buf_to_string(buf: &[u8]) -> String {
    let end = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
    String::from_utf8_lossy(&buf[..end]).into_owned()
}

fn or_dash(s: String) -> String {
    if s.is_empty() { "-".to_string() } else { s }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn raw(scope: Option<&str>, schedule: Option<Vec<f64>>) -> RawDiagnostics {
        RawDiagnostics {
            dump_on_aircraft_load: None,
            dump_scope: scope.map(str::to_string),
            dump_schedule_secs: schedule,
        }
    }

    fn record(index: usize, owner: i32, good: bool) -> RefRecord {
        RefRecord {
            index,
            name: format!("test/ref{}", index),
            types: xplmType_Int,
            writable: false,
            good,
            owner,
            value: RawValue::Int(index as i32),
        }
    }

    fn owners(sim_owner: Option<i32>) -> OwnerNames {
        OwnerNames {
            names: HashMap::from([(7, "ToLiSS A321".to_string())]),
            sim_owner,
        }
    }

    // ── Config ──

    #[test]
    fn config_defaults() {
        let (config, warnings) = DiagnosticsConfig::from_raw(&RawDiagnostics::default());
        assert_eq!(config, DiagnosticsConfig::default());
        assert!(!config.dump_on_aircraft_load);
        assert_eq!(config.scope, DumpScope::Plugins);
        assert_eq!(config.schedule, DEFAULT_SCHEDULE.to_vec());
        assert!(warnings.is_empty());
    }

    #[test]
    fn config_scopes() {
        assert_eq!(
            DiagnosticsConfig::from_raw(&raw(Some("all"), None)).0.scope,
            DumpScope::All
        );
        assert_eq!(
            DiagnosticsConfig::from_raw(&raw(Some("Plugins"), None))
                .0
                .scope,
            DumpScope::Plugins
        );
    }

    #[test]
    fn invalid_scope_warns_and_falls_back_to_plugins() {
        let (config, warnings) = DiagnosticsConfig::from_raw(&raw(Some("everything"), None));
        assert_eq!(config.scope, DumpScope::Plugins);
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].contains("everything"), "{}", warnings[0]);
    }

    #[test]
    fn invalid_delays_are_dropped_with_a_warning() {
        let (config, warnings) =
            DiagnosticsConfig::from_raw(&raw(None, Some(vec![5.0, -1.0, 2.0])));
        assert_eq!(config.schedule, vec![2.0, 5.0]);
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].contains("-1"), "{}", warnings[0]);
    }

    #[test]
    fn non_finite_and_duplicate_delays_are_dropped() {
        let (config, warnings) = DiagnosticsConfig::from_raw(&raw(
            None,
            Some(vec![1.0, f64::NAN, 1.0, f64::INFINITY, 0.5]),
        ));
        assert_eq!(config.schedule, vec![0.5, 1.0]);
        assert_eq!(warnings.len(), 2);
    }

    // ── Schedule ──

    fn secs(s: f64) -> Duration {
        Duration::from_secs_f64(s)
    }

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-6
    }

    #[test]
    fn schedule_runs_delays_in_order() {
        let loaded = Instant::now();
        let first = loaded + secs(30.0);
        let mut s = Schedule::new(loaded, &DEFAULT_SCHEDULE);
        let (delay, t) = s.due(first).unwrap();
        assert_eq!(delay, 0.0);
        assert!(
            close(t.since_first_tick, 0.0) && close(t.since_load, 30.0),
            "{:?}",
            t
        );
        assert_eq!(s.due(first + secs(0.5)), None);
        let (delay, _) = s.due(first + secs(1.0)).unwrap();
        assert_eq!(delay, 1.0);
        assert!(!s.is_done());
    }

    #[test]
    fn delays_count_from_the_first_tick_not_the_message() {
        // Loading took 40 s: only T+0s is due on the first tick, even though
        // 40 s have passed since the message.
        let loaded = Instant::now();
        let first = loaded + secs(40.0);
        let mut s = Schedule::new(loaded, &[0.0, 1.0, 30.0]);
        assert_eq!(s.due(first).map(|d| d.0), Some(0.0));
        assert_eq!(s.due(first), None);
        assert_eq!(s.due(first + secs(29.0)).map(|d| d.0), Some(1.0));
        assert_eq!(s.due(first + secs(29.0)), None);
        assert_eq!(s.due(first + secs(30.0)).map(|d| d.0), Some(30.0));
    }

    #[test]
    fn schedule_without_zero_delay_starts_at_first_tick() {
        let loaded = Instant::now();
        let first = loaded + secs(20.0);
        let mut s = Schedule::new(loaded, &[5.0]);
        assert_eq!(s.due(first), None);
        assert_eq!(s.due(first + secs(4.9)), None);
        assert_eq!(s.due(first + secs(5.0)).map(|d| d.0), Some(5.0));
    }

    #[test]
    fn late_tick_reports_actual_delay() {
        let loaded = Instant::now();
        let first = loaded + secs(20.0);
        let mut s = Schedule::new(loaded, &[0.0, 1.0]);
        s.due(first).unwrap();
        let (delay, t) = s.due(first + secs(1.4)).unwrap();
        assert_eq!(delay, 1.0);
        assert!(close(t.since_first_tick, 1.4), "{:?}", t);
        assert!(close(t.since_load, 21.4), "{:?}", t);
        assert!(s.is_done());
    }

    #[test]
    fn overdue_delays_come_out_one_per_call() {
        let loaded = Instant::now();
        let mut s = Schedule::new(loaded, &[0.0, 1.0, 2.0]);
        assert_eq!(s.due(loaded).map(|d| d.0), Some(0.0));
        let late = loaded + secs(10.0);
        assert_eq!(s.due(late).map(|d| d.0), Some(1.0));
        assert_eq!(s.due(late).map(|d| d.0), Some(2.0));
        assert_eq!(s.due(late), None);
        assert!(s.is_done());
    }

    #[test]
    fn delay_labels() {
        assert_eq!(delay_label(0.0), "T+0s");
        assert_eq!(delay_label(5.0), "T+5s");
        assert_eq!(delay_label(0.5), "T+0.5s");
    }

    // ── Values ──

    #[test]
    fn scalar_values() {
        assert_eq!(format_value(&RawValue::Int(-3)), "-3");
        assert_eq!(format_value(&RawValue::Float(1.5)), "1.5");
        assert_eq!(format_value(&RawValue::Double(2.25)), "2.25");
        assert_eq!(format_value(&RawValue::Unreadable), "-");
    }

    #[test]
    fn array_shows_length_and_head() {
        let head: Vec<f32> = (0..8).map(|i| i as f32).collect();
        assert_eq!(
            format_value(&RawValue::FloatArray { len: 16, head }),
            "len=16 [0, 1, 2, 3, 4, 5, 6, 7, ...]"
        );
        assert_eq!(
            format_value(&RawValue::IntArray {
                len: 2,
                head: vec![4, 5]
            }),
            "len=2 [4, 5]"
        );
    }

    #[test]
    fn byte_data_is_escaped_and_padding_trimmed() {
        let mut head = b"A321\tneo\n\\\x01".to_vec();
        head.extend([0, 0, 0]);
        assert_eq!(
            format_value(&RawValue::Data { len: 260, head }),
            "len=260 \"A321\\tneo\\n\\\\\\x01\""
        );
    }

    #[test]
    fn text_fields_are_escaped() {
        assert_eq!(escape_text("a\tb\nc\\d\u{7}é"), "a\\tb\\nc\\\\d\\x07é");
    }

    #[test]
    fn type_names() {
        assert_eq!(types_text(xplmType_Float | xplmType_Double), "float|double");
        assert_eq!(types_text(xplmType_Data), "data");
        assert_eq!(types_text(0), "-");
    }

    // ── Diff ──

    #[test]
    fn first_dump_diffs_against_empty_baseline() {
        assert_eq!(
            diff(&[], &[true, false, true]),
            DumpDiff {
                new: 3,
                orphaned: 0,
                revived: 0
            }
        );
    }

    #[test]
    fn diff_counts_new_orphaned_and_revived() {
        let previous = [true, true, false, true];
        let current = [true, false, true, true, true, true];
        assert_eq!(
            diff(&previous, &current),
            DumpDiff {
                new: 2,
                orphaned: 1,
                revived: 1
            }
        );
    }

    // ── Scope, TSV and names ──

    #[test]
    fn plugins_scope_leaves_out_sim_datarefs() {
        let sim = record(0, 0, true);
        let plugin = record(1, 7, true);
        assert!(!in_scope(&sim, DumpScope::Plugins, Some(0)));
        assert!(in_scope(&plugin, DumpScope::Plugins, Some(0)));
        assert!(in_scope(&sim, DumpScope::All, Some(0)));
    }

    #[test]
    fn plugins_scope_lists_everything_when_sim_owner_unknown() {
        assert!(in_scope(&record(0, 0, true), DumpScope::Plugins, None));
    }

    #[test]
    fn tsv_has_header_and_one_row_per_record() {
        let a = record(0, 0, true);
        let mut b = record(1, 7, false);
        b.name = "weird\tname".to_string();
        b.writable = true;
        let mut out = Vec::new();
        write_tsv(&mut out, &[&a, &b], &owners(Some(0))).unwrap();
        let text = String::from_utf8(out).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines[0], TSV_HEADER);
        assert_eq!(lines[1], "0\ttest/ref0\tint\t0\t1\t0\tX-Plane\t0");
        assert_eq!(lines[2], "1\tweird\\tname\tint\t1\t0\t7\tToLiSS A321\t1");
        assert_eq!(lines.len(), 3);
        assert!(lines.iter().all(|l| l.split('\t').count() == 8));
    }

    #[test]
    fn unknown_owner_is_dashed() {
        assert_eq!(owners(Some(0)).label(42), "-");
    }

    #[test]
    fn owner_counts_group_by_label() {
        let records = [record(0, 0, true), record(1, 7, true), record(2, 7, false)];
        let listed: Vec<&RefRecord> = records.iter().collect();
        let counts = owner_counts(&listed, &owners(Some(0)));
        assert_eq!(counts.get("X-Plane"), Some(&1));
        assert_eq!(counts.get("ToLiSS A321"), Some(&2));
    }

    #[test]
    fn file_names() {
        assert_eq!(
            dump_file_name("2026-12-03T10-00-00.000Z", acf_stem("a321.acf"), "T+5s"),
            "2026-12-03T10-00-00.000Z_a321_T+5s.tsv"
        );
        assert_eq!(
            dump_file_name("ts", acf_stem("E175 XCrafts.acf"), "msg"),
            "ts_E175_XCrafts_msg.tsv"
        );
        assert_eq!(
            dump_file_name("ts", "A3 21:neo", "manual"),
            "ts_A3_21_neo_manual.tsv"
        );
        assert_eq!(dump_file_name("ts", "", "manual"), "ts_unknown_manual.tsv");
    }

    #[test]
    fn summary_mentions_counts_and_timing() {
        let counts = BTreeMap::from([("ToLiSS A321".to_string(), 2)]);
        let line = summary_line(
            "T+1s",
            Path::new("dumps/x.tsv"),
            2,
            &counts,
            &DumpDiff {
                new: 5,
                orphaned: 3,
                revived: 1,
            },
            12,
            Some(DumpTiming {
                since_first_tick: 1.4,
                since_load: 31.25,
            }),
        );
        for part in [
            "'T+1s'",
            "1.40s after the first frame",
            "31.25s after aircraft load",
            "2 datarefs",
            "5 new",
            "3 good->orphaned",
            "1 orphaned->good",
            "ToLiSS A321=2",
            "12 ms",
        ] {
            assert!(line.contains(part), "missing {}: {}", part, line);
        }
    }
}
