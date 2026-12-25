//! The roles `GattClient` and `LeCentral`: LE devices are looked for,
//! connected, secured, and their GATT services listed, read and written.
//! Nothing of LE Audio is read from them yet.
//!
//! A connect goes step by step on the caller's thread; what the stack tells
//! of the devices comes on its own ([`Devices`]).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

use bt_api::{
    GattClient, LE_CONNECT_BUSY, LE_CONNECT_TIMED_OUT, LE_LINK_DOWN, LE_NO_ANSWER, LE_NO_LINK, LE_PAIRING_NOT_ASKED,
    LE_PAIRING_REFUSED, LE_SECURING_CUT, LeAddr, LeCentral, LeDeviceId, LeDeviceInfo, LeGattChar, LeGattService,
    LeScanResult, NearbyLe,
};
use bt_stack::{
    BdAddr, ConnectionParams, GattAnswer, LeConnectFailure, LeError, LeEvent, Operation, PairFailure, ScanTiming,
    Service, property, status,
};
use le_audio::defs::UUID_SERVICE_ASCS;

use crate::StackHost;
use crate::adverts;
use crate::bonds::Bonds;
use crate::state::lock;

/// Half the time on air
const SCAN: ScanTiming = ScanTiming { interval: 0x60, window: 0x30 };
/// All the time, for a scan of its own
const FULL_SCAN: ScanTiming = ScanTiming { interval: 0x30, window: 0x30 };
/// 20 ms every 200 ms: a stream plays on
const QUIET_SCAN: ScanTiming = ScanTiming { interval: 0x140, window: 0x20 };
/// The shared radio's: 10 ms every 160 ms leave the radio to classic audio
const SHARED_SCAN: ScanTiming = ScanTiming { interval: 0x100, window: 0x10 };
/// 10 to 30 ms, supervision timeout 5 s
const LINK: ConnectionParams = ConnectionParams { interval_min: 8, interval_max: 24, latency: 0, timeout: 500 };

const POLL: Duration = Duration::from_millis(100);
/// How long [`LeCentral::le_find_any_avoiding`] keeps away from an address
const AVOID_FOR: Duration = Duration::from_secs(2);
const DISCONNECT_TIMEOUT: Duration = Duration::from_secs(3);
/// Reads, writes and changes of a link
const CALL_TIMEOUT: Duration = Duration::from_secs(3);
/// A private address lives 15 minutes; one heard this long ago may be gone
const HEARD_FOR: Duration = Duration::from_secs(300);
/// A link that fails to be established is common, and gone at the next try
const LINK_RETRIES: u32 = 2;
/// SMP: Pairing Not Supported, Repeated Attempts. Another try gives the same.
const FINAL_REASONS: [u8; 2] = [0x05, 0x09];
/// ATT: Attribute Not Found
const NOT_FOUND: u8 = 0x0A;

struct Device {
    /// Its identity once known, else the address it was connected with
    addr: LeAddr,
    peer: LeAddr,
    name: String,
    handle: Option<u16>,
    ready: bool,
    last_error: u8,
    interval: u16,
    services: Vec<LeGattService>,
    watches: Vec<(u16, Sender<Vec<u8>>)>,
}

#[derive(Default)]
struct State {
    results: Vec<LeScanResult>,
    /// Every advertiser is listed here instead ([`StackHost::survey`])
    survey: Option<Vec<NearbyLe>>,
    scanning: bool,
    /// Addresses of bonded devices heard: the address, whose it is, when
    heard: Vec<(LeAddr, LeAddr, Instant)>,
    /// The place in it is the id
    devices: Vec<Device>,
    /// The device being set up
    connecting: Option<usize>,
}

/// What is known of LE devices, by the stack's thread and the calls
#[derive(Default)]
pub struct Devices {
    state: Mutex<State>,
    down: Condvar,
}

impl Devices {
    fn update<R>(&self, f: impl FnOnce(&mut State) -> R) -> R {
        f(&mut lock(&self.state))
    }

    /// On the stack's thread
    pub fn on_event(&self, event: &LeEvent, bonds: &Bonds) {
        match event {
            LeEvent::Report(r) => self.on_report(r, bonds),
            LeEvent::ScanFailed(status) => tracing::warn!("LE Audio: the scan failed (0x{status:02x})"),
            LeEvent::Connected { handle, interval, .. } => self.update(|s| {
                let Some(d) = s.connecting.and_then(|i| s.devices.get_mut(i)) else { return };
                (d.handle, d.interval, d.last_error) = (Some(*handle), *interval, 0);
            }),
            LeEvent::Disconnected { handle, reason } => {
                self.update(|s| {
                    let Some(i) = s.devices.iter().position(|d| d.handle == Some(*handle)) else { return };
                    let d = &mut s.devices[i];
                    (d.handle, d.ready, d.last_error) = (None, false, *reason);
                    d.services.clear();
                    d.watches.clear();
                    tracing::info!("LE Audio: device {i} disconnected (0x{reason:02x})");
                });
                self.down.notify_all();
            }
            LeEvent::Interval { handle, status: status::SUCCESS, interval } => self.update(|s| {
                if let Some(d) = s.devices.iter_mut().find(|d| d.handle == Some(*handle)) {
                    d.interval = *interval;
                }
            }),
            LeEvent::Value { handle, value, data } => self.update(|s| {
                if let Some(d) = s.devices.iter_mut().find(|d| d.handle == Some(*handle)) {
                    d.watches.retain(|(v, to)| v != value || to.send(data.clone()).is_ok());
                }
            }),
            // The calls that wait for them are told
            _ => {}
        }
    }

    fn on_report(&self, r: &bt_stack::AdvReport, bonds: &Bonds) {
        self.update(|s| {
            if !s.scanning {
                return;
            }
            if let Some(found) = &mut s.survey {
                return adverts::survey(found, r);
            }
            let addr = adverts::address(r);
            let found = adverts::list(&mut s.results, r, |a| bonds.resolve(a));
            let identity = s.results.iter().find(|e| e.addr == addr).and_then(|e| e.identity);
            if let Some(identity) = identity.or((!addr.is_rpa()).then_some(addr)) {
                s.heard.retain(|h| h.0 != addr && h.2.elapsed() < HEARD_FOR);
                s.heard.push((addr, identity, Instant::now()));
            }
            if let Some(i) = found {
                log_found(&s.results[i]);
            }
        });
    }

    /// Of a device, while its link is up
    fn handle(&self, id: LeDeviceId) -> Option<u16> {
        self.device(id, |d| d.handle)
    }

    fn device<R>(&self, id: LeDeviceId, f: impl FnOnce(&mut Device) -> Option<R>) -> Option<R> {
        self.update(|s| s.devices.get_mut(id.0 as usize).and_then(f))
    }

    /// The link of a device is down, or `within` is over
    fn wait_down(&self, id: usize, within: Duration) {
        let up = |s: &mut State| s.devices.get(id).is_some_and(|d| d.handle.is_some());
        drop(self.down.wait_timeout_while(lock(&self.state), within, up));
    }

    pub fn end(&self) {
        self.update(|s| {
            for d in &mut s.devices {
                (d.handle, d.ready) = (None, false);
                d.services.clear();
                d.watches.clear();
            }
        });
        self.down.notify_all();
    }
}

fn log_found(e: &LeScanResult) {
    let mut line = format!(
        "LE Audio: found {} ({}, type {}) RSSI {}",
        if e.name.is_empty() { "?" } else { &e.name },
        e.addr,
        e.addr.addr_type,
        e.rssi
    );
    if let Some(identity) = e.identity {
        line += &format!(", identity {identity}");
    }
    if e.rsi.is_some() {
        line += ", set member (RSI)";
    }
    if !e.note.is_empty() {
        line += &format!(", {}", e.note);
    }
    tracing::info!("{line}");
}

fn uuids(uuid: &bt_stack::Uuid) -> (u16, [u8; 16]) {
    (uuid.short().unwrap_or(0), uuid.0)
}

fn service(s: &Service) -> LeGattService {
    let (uuid16, uuid128) = uuids(&s.uuid);
    LeGattService {
        uuid16,
        uuid128,
        start_handle: s.start,
        end_handle: s.end,
        primary: s.included_by.is_none(),
        included_by: s.included_by.unwrap_or(0),
        chars: s
            .characteristics
            .iter()
            .map(|c| {
                let (uuid16, uuid128) = uuids(&c.uuid);
                LeGattChar {
                    uuid16,
                    uuid128,
                    start_handle: c.declaration,
                    value_handle: c.value,
                    end_handle: c.end,
                    properties: c.properties.into(),
                }
            })
            .collect(),
    }
}

fn list_of(services: &[LeGattService]) -> String {
    let one = |s: &LeGattService| {
        let uuid = match s.uuid16 {
            0 => bt_store::le_gatt_cache::uuid_string(0, &s.uuid128),
            short => format!("0x{short:04X}"),
        };
        uuid + if s.primary { "" } else { " secondary" }
    };
    services.iter().map(one).collect::<Vec<_>>().join(", ")
}

/// How a device is connected
#[derive(Clone, Copy, PartialEq, Eq)]
enum How {
    /// Paired if it has no key, or takes the one stored no more
    Paired,
    /// Encrypted with the stored key, else not at all
    StoredKeys,
    Open,
}

/// Why a step of the setup ended it
enum Stop {
    /// The link went down (HCI reason)
    Down(u8),
    Why(String),
}

/// One LE device being set up; the next may be when this is dropped
struct Setup<'a> {
    host: &'a StackHost,
    id: usize,
    deadline: Instant,
}

impl Drop for Setup<'_> {
    fn drop(&mut self) {
        self.host.devices.update(|s| s.connecting = None);
    }
}

impl Setup<'_> {
    fn left(&self) -> Duration {
        self.deadline.saturating_duration_since(Instant::now())
    }

    fn device<R>(&self, f: impl FnOnce(&mut Device) -> R) -> R {
        self.host.devices.update(|s| f(&mut s.devices[self.id]))
    }

    /// Why the link ended. A call that came after its end was not told.
    fn end_reason(&self, told: u8) -> u8 {
        self.device(|d| if d.handle.is_none() { d.last_error } else { told })
    }

    fn run(&mut self, target: LeAddr, link: Duration, how: How) -> Result<(), String> {
        let link_until = Instant::now() + link;
        let short = link < self.left();
        for n in 1.. {
            let within = link_until.saturating_duration_since(Instant::now()).min(self.left());
            let peer = bt_stack::LeAddr { random: target.addr_type != LeAddr::PUBLIC, addr: BdAddr(target.addr) };
            let reason = match self.host.stack.le_connect(peer, SCAN, LINK, within) {
                Ok((handle, interval)) => match self.on_link(handle, interval, how) {
                    Ok(()) => return Ok(()),
                    Err(Stop::Why(why)) => return Err(why),
                    Err(Stop::Down(reason)) => reason,
                },
                Err(LeConnectFailure::Status(status::FAILED_TO_BE_ESTABLISHED)) => status::FAILED_TO_BE_ESTABLISHED,
                Err(LeConnectFailure::Status(s)) => return Err(format!("LE connection failed (0x{s:02x})")),
                Err(LeConnectFailure::Timeout) => {
                    return Err(if short { LE_NO_LINK } else { LE_CONNECT_TIMED_OUT }.into());
                }
                Err(LeConnectFailure::Cancelled) => return Err("cancelled".into()),
                Err(LeConnectFailure::Busy) => return Err(LE_CONNECT_BUSY.into()),
            };
            if reason != status::FAILED_TO_BE_ESTABLISHED || n > LINK_RETRIES {
                return Err(format!("{LE_LINK_DOWN} (0x{reason:02x})"));
            }
            tracing::info!(
                "LE Audio: device {}: the link failed to be established, connecting again ({n} of {LINK_RETRIES})",
                self.id
            );
        }
        unreachable!("the retries are counted")
    }

    /// The link is up: secured, then its services are listed
    fn on_link(&mut self, handle: u16, interval: u16, how: How) -> Result<(), Stop> {
        // Another link's end may have been told between the two
        if self.device(|d| d.handle) != Some(handle) {
            return Err(Stop::Down(self.end_reason(0)));
        }
        let ms = f32::from(interval) * 1.25;
        let shown = format!("LE Audio: LE link to device {} up (handle 0x{handle:04x}, interval {ms} ms)", self.id);
        if how == How::Open {
            tracing::info!("{shown}");
            tracing::info!("LE Audio: device {}: not secured (asked so), discovering the services", self.id);
            self.host.stack.le_refuse_security(handle);
        } else {
            self.secure(handle, how, &shown)?;
        }
        self.discover(handle)
    }

    fn secure(&mut self, handle: u16, how: How, shown: &str) -> Result<(), Stop> {
        let (addr, peer) = self.device(|d| (d.addr, d.peer));
        let bonds = &self.host.bonds;
        let bond = bonds.key_for(&addr).or_else(|| bonds.key_for(&peer));
        let by = if bond.is_some() { "with the stored keys" } else { "by pairing" };
        tracing::info!("{shown}, securing it {by}");
        if let Some(b) = bond {
            let result = self.host.stack.le_encrypt(handle, b.ltk, b.ediv, b.rand);
            let status = match result {
                Ok(()) => status::SUCCESS,
                Err(LeError::Status(s)) => s,
                Err(LeError::LinkDown(reason)) => {
                    let reason = self.end_reason(reason);
                    return Err(match reason {
                        status::FAILED_TO_BE_ESTABLISHED => Stop::Down(reason),
                        _ => Stop::Why(format!("{LE_SECURING_CUT} (0x{reason:02x})")),
                    });
                }
            };
            let on = if result.is_ok() { "on" } else { "off" };
            tracing::info!("LE Audio: device {} encryption {on} (0x{status:02x})", self.id);
            match status {
                status::SUCCESS => return Ok(()),
                status::PIN_OR_KEY_MISSING | status::AUTHENTICATION_FAILURE if how == How::StoredKeys => {
                    tracing::info!(
                        "LE Audio: the device did not take the stored key (0x{status:02x}), not paired anew"
                    );
                    return Err(Stop::Why(format!("{LE_PAIRING_NOT_ASKED} (0x{status:02x})")));
                }
                status::PIN_OR_KEY_MISSING => {
                    // The device has forgotten it
                    bonds.delete(&b.identity_addr);
                }
                status::AUTHENTICATION_FAILURE => {}
                _ => return Err(Stop::Why(format!("{LE_SECURING_CUT} (0x{status:02x})"))),
            }
        } else if how == How::StoredKeys {
            return Err(Stop::Why(LE_PAIRING_NOT_ASKED.into()));
        }
        self.pair(handle)
    }

    fn pair(&mut self, handle: u16) -> Result<(), Stop> {
        tracing::info!("LE Audio: device {}: pairing (Just Works)", self.id);
        let mut again = true;
        let bond = loop {
            let (status, reason) = match self.host.stack.le_pair(handle) {
                Ok(bond) => break bond,
                Err(PairFailure::LinkDown(reason)) => return Err(Stop::Down(self.end_reason(reason))),
                Err(PairFailure::Timeout) => return Err(Stop::Why("pairing failed (no answer)".into())),
                Err(PairFailure::Refused(reason) | PairFailure::Rejected(reason)) => {
                    (status::AUTHENTICATION_FAILURE, reason)
                }
                Err(PairFailure::Encryption(status)) => (status, 0),
            };
            if !std::mem::replace(&mut again, false) || FINAL_REASONS.contains(&reason) {
                return Err(Stop::Why(if reason == FINAL_REASONS[0] {
                    format!("{LE_PAIRING_REFUSED} (reason 0x{reason:02x})")
                } else {
                    format!("pairing failed (0x{status:02x}, reason 0x{reason:02x})")
                }));
            }
            tracing::info!(
                "LE Audio: device {}: pairing failed (0x{status:02x}, reason 0x{reason:02x}), trying again",
                self.id
            );
        };
        let peer = self.device(|d| d.peer);
        let (identity, count) = self.host.bonds.store_pairing(peer, &bond, &self.host.keys);
        tracing::info!("LE Audio: device {} encryption on (0x00)", self.id);
        tracing::info!(
            "LE Audio: device {} paired and bonded ({}, {count} bond(s) stored)",
            self.id,
            if bond.irk.is_some() { "identity key received" } else { "no identity key" }
        );
        self.on_identity(identity);
        Ok(())
    }

    /// A device known before under its identity keeps its id
    fn on_identity(&mut self, identity: LeAddr) {
        self.id = self.host.devices.update(|s| {
            let known = s.devices.iter().position(|d| d.addr == identity).filter(|&i| i != self.id);
            let Some(known) = known.filter(|&i| s.devices[i].handle.is_none()) else {
                s.devices[self.id].addr = identity;
                return self.id;
            };
            let new = &mut s.devices[self.id];
            let (peer, handle, interval) = (new.peer, new.handle.take(), new.interval);
            let old = &mut s.devices[known];
            (old.peer, old.handle, old.interval, old.last_error) = (peer, handle, interval, 0);
            s.connecting = Some(known);
            known
        });
    }

    fn discover(&mut self, handle: u16) -> Result<(), Stop> {
        let result = self.host.stack.le_gatt(handle, Operation::Discover, self.left());
        let services: Vec<_> = match result {
            Ok(GattAnswer::Services(list)) => list.iter().map(service).collect(),
            Ok(_) => Vec::new(),
            Err(code) => {
                return Err(match self.device(|d| (d.handle, d.last_error)) {
                    (None, reason) => Stop::Down(reason),
                    _ => Stop::Why(format!("GATT discovery failed (0x{code:02x})")),
                });
            }
        };
        tracing::info!(
            "LE Audio: device {}: {} services, {} characteristics ({})",
            self.id,
            services.len(),
            services.iter().map(|s| s.chars.len()).sum::<usize>(),
            list_of(&services)
        );
        self.device(|d| {
            d.services = services;
            d.ready = d.handle.is_some();
            d.ready.then_some(()).ok_or(Stop::Down(d.last_error))
        })
    }
}

impl StackHost {
    /// The shared radio: Windows' scans see what this one hears (the broker
    /// passes on the listed peripherals' advertisements)
    pub(crate) fn scan_for_windows(&self) {
        self.stack.le_scan(true, SHARED_SCAN);
        tracing::info!("shared radio: observing LE advertisements during classic audio");
    }

    fn le_works(&self) -> bool {
        self.le_audio && self.shared.update(|s| s.ready && !s.stalled)
    }

    fn scan_starts(&self, active: bool, timing: ScanTiming, survey: bool) {
        self.devices.update(|s| {
            s.results.clear();
            s.survey = survey.then(Vec::new);
            s.scanning = true;
        });
        self.stack.le_scan(active, timing);
    }

    fn scan_ends(&self) -> Vec<LeScanResult> {
        self.stack.le_stop_scan();
        let list = self.devices.update(|s| {
            s.scanning = false;
            s.results.clone()
        });
        let audio = list.iter().filter(|e| e.le_audio).count();
        tracing::debug!("LE Audio: scan stop, {} advertiser(s), {audio} LE Audio", list.len());
        list
    }

    /// Sleeps in small steps until `end` says so, `for_` at most
    fn le_wait<R>(&self, for_: Duration, mut end: impl FnMut() -> Option<R>) -> Option<R> {
        let until = Instant::now() + for_;
        loop {
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return None;
            }
            std::thread::sleep(POLL.min(left));
            if let Some(r) = end() {
                return Some(r);
            }
        }
    }

    fn best_of(&self, addrs: &[[u8; 6]], avoid: &[[u8; 6]]) -> Option<(usize, LeScanResult)> {
        // Outside the lock: the bonds have their own
        let resolved: Vec<_> =
            addrs.iter().map(|&addr| self.bonds.resolve(&LeAddr { addr, addr_type: LeAddr::RANDOM })).collect();
        self.devices.update(|s| {
            let find = |(i, addr)| Some((i, adverts::find(&s.results, addr, resolved[i], avoid)?));
            addrs.iter().enumerate().find_map(find)
        })
    }

    fn find_any(
        &self,
        addrs: &[[u8; 6]],
        avoid: &[[u8; 6]],
        timing: ScanTiming,
        timeout: Duration,
    ) -> Option<(usize, LeScanResult)> {
        if !self.le_works() || addrs.is_empty() {
            return None;
        }
        self.canceller.clear();
        tracing::debug!("LE Audio: find {} device(s) for {} ms", addrs.len(), timeout.as_millis());
        self.scan_starts(true, timing, false);
        let started = Instant::now();
        let found = self
            .le_wait(timeout, || {
                if self.canceller.is_cancelled() {
                    return Some(None);
                }
                let avoid = if started.elapsed() < AVOID_FOR { avoid } else { &[] };
                self.best_of(addrs, avoid).map(Some)
            })
            .flatten();
        self.scan_ends();
        match &found {
            Some((i, r)) => tracing::debug!(
                "LE Audio: find: device {i} of the list{}, advert {}",
                if r.addr.addr == addrs[*i] { "" } else { ", at another address now" },
                r.advert_kind()
            ),
            None => tracing::debug!("LE Audio: find: not found"),
        }
        found
    }

    pub(crate) fn survey(&self, seconds: u32) -> Option<Vec<NearbyLe>> {
        if self.shared.update(|s| s.stalled) || self.devices.update(|s| s.scanning) {
            return None;
        }
        if self.shares_radio {
            // The shared radio's scan runs already, and goes on
            self.devices.update(|s| (s.survey, s.scanning) = (Some(Vec::new()), true));
        } else {
            self.scan_starts(true, FULL_SCAN, true);
        }
        self.le_wait(Duration::from_secs(seconds.clamp(2, 30).into()), || self.scan_stopped_le().then_some(()));
        if !self.shares_radio {
            self.stack.le_stop_scan();
        }
        let mut found = self.devices.update(|s| {
            s.scanning = false;
            s.survey.take().unwrap_or_default()
        });
        found.sort_by_key(|e| std::cmp::Reverse(e.rssi));
        Some(found)
    }

    fn scan_stopped_le(&self) -> bool {
        self.shared.update(|s| s.stalled)
    }

    /// Where a device answers now: a private address it was heard with a
    /// moment ago, unless it used its identity since
    fn target_of(&self, given: LeAddr, identity: LeAddr) -> LeAddr {
        self.devices.update(|s| {
            let of = |h: &&(LeAddr, LeAddr, Instant)| h.1.addr == identity.addr && h.2.elapsed() < HEARD_FOR;
            s.heard.iter().filter(of).max_by_key(|h| h.2).map_or(given, |h| h.0)
        })
    }

    fn connect_as(
        &self,
        addr: LeAddr,
        name: &str,
        link: Duration,
        timeout: Duration,
        how: How,
    ) -> Result<LeDeviceId, String> {
        if !self.le_works() {
            return Err("Bluetooth LE is not running".into());
        }
        let deadline = Instant::now() + timeout;
        let identity = self.bonds.resolve(&addr).unwrap_or(addr);
        let target = self.target_of(addr, identity);
        let (id, done) = self.devices.update(|s| {
            let is = |d: &Device| d.addr.addr == identity.addr || d.peer == addr || d.peer == target;
            let i = s.devices.iter().position(is).unwrap_or_else(|| {
                s.devices.push(Device {
                    addr: identity,
                    peer: target,
                    name: String::new(),
                    handle: None,
                    ready: false,
                    last_error: 0,
                    interval: 0,
                    services: Vec::new(),
                    watches: Vec::new(),
                });
                s.devices.len() - 1
            });
            let d = &mut s.devices[i];
            if !name.is_empty() {
                d.name = name.into();
            }
            if d.handle.is_some() && d.ready {
                return (i, Some(Ok(LeDeviceId(i as u32))));
            }
            if s.connecting.is_some() {
                return (i, Some(Err(LE_CONNECT_BUSY.to_owned())));
            }
            s.devices[i].peer = target;
            s.connecting = Some(i);
            (i, None)
        });
        tracing::info!("LE Audio: connecting to device {id} (address type {})", target.addr_type);
        if let Some(result) = done {
            if let Err(e) = &result {
                tracing::warn!("LE Audio: connecting to device {id} failed: {e}");
            }
            return result;
        }
        let mut setup = Setup { host: self, id, deadline };
        let result = self.guarded(deadline, || setup.run(target, link.min(timeout), how));
        let id = setup.id;
        if let Err(e) = &result {
            tracing::warn!("LE Audio: connecting to device {id} failed: {e}");
            self.end_le_link(id);
        } else {
            tracing::info!("LE Audio: device {id} ready");
        }
        result.map(|()| LeDeviceId(id as u32))
    }

    /// Runs a setup, whose steps have long limits of their own: at the
    /// deadline or a cancel its link is taken down, which ends any step
    fn guarded(&self, deadline: Instant, setup: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
        let done = AtomicBool::new(false);
        let stopped = Mutex::new(None);
        let result = std::thread::scope(|scope| {
            scope.spawn(|| {
                while !done.load(Ordering::Acquire) {
                    std::thread::park_timeout(POLL);
                    let why = if self.canceller.is_cancelled() {
                        "cancelled"
                    } else if Instant::now() >= deadline {
                        LE_CONNECT_TIMED_OUT
                    } else {
                        continue;
                    };
                    let handle = self.devices.update(|s| s.connecting.and_then(|i| s.devices[i].handle));
                    // Without a link the connect ends by itself
                    if let Some(handle) = handle
                        && !done.load(Ordering::Acquire)
                    {
                        lock(&stopped).get_or_insert(why);
                        self.stack.le_disconnect(handle, DISCONNECT_TIMEOUT);
                    }
                }
            });
            let result = setup();
            done.store(true, Ordering::Release);
            result
        });
        // A setup that was done in time counts, if its link is still there
        match *lock(&stopped) {
            Some(why) => Err(why.into()),
            None => result,
        }
    }

    fn end_le_link(&self, id: usize) {
        if let Some(handle) = self.devices.handle(LeDeviceId(id as u32)) {
            let down = self.stack.le_disconnect(handle, DISCONNECT_TIMEOUT);
            if down {
                self.devices.wait_down(id, DISCONNECT_TIMEOUT);
            }
            tracing::debug!("LE Audio: disconnect device {id}: {}", if down { "done" } else { "timed out" });
        }
    }

    fn gatt(&self, device: LeDeviceId, operation: Operation) -> Result<GattAnswer, u8> {
        let handle = self.devices.handle(device).ok_or(LE_NO_ANSWER)?;
        let no_answer = |e| if e == bt_stack::NO_ANSWER { LE_NO_ANSWER } else { e };
        self.stack.le_gatt(handle, operation, CALL_TIMEOUT).map_err(no_answer)
    }

    fn watch(&self, device: LeDeviceId, value: u16, indications: bool) -> Result<Receiver<Vec<u8>>, u8> {
        let find = |d: &mut Device| {
            d.handle?;
            let c = d.services.iter().flat_map(|s| &s.chars).find(|c| c.value_handle == value);
            Some(c.map(|c| (c.end_handle, c.properties)))
        };
        let (end, properties) = self.devices.device(device, find).ok_or(LE_NO_ANSWER)?.ok_or(NOT_FOUND)?;
        let has = |p: u8| properties & u16::from(p) != 0;
        let indicate = indications && has(property::INDICATE) && !has(property::NOTIFY);
        // Before the device is asked: its first value may come at once
        let (tx, rx) = mpsc::channel();
        self.devices.device(device, |d| {
            d.watches.push((value, tx));
            Some(())
        });
        self.gatt(device, Operation::Subscribe { value, end, indicate }).map(|_| rx)
    }
}

impl GattClient for StackHost {
    fn gatt_ready(&self) -> bool {
        self.le_works()
    }

    fn le_radio_taken(&self) -> bool {
        false
    }

    fn le_scan(&self, duration: Duration) -> Vec<LeScanResult> {
        if !self.le_works() {
            return Vec::new();
        }
        self.canceller.clear();
        tracing::info!("LE Audio: scanning for {} ms", duration.as_millis());
        self.scan_starts(true, FULL_SCAN, false);
        self.le_wait(duration, || self.canceller.is_cancelled().then_some(()));
        self.scan_ends()
    }

    fn le_scan_start(&self) -> bool {
        let works = self.le_works();
        if works {
            tracing::info!("LE Audio: scanning beside the classic scan");
            self.scan_starts(true, SCAN, false);
        }
        works
    }

    fn le_scan_start_quietly(&self) -> bool {
        let works = self.le_works();
        if works {
            tracing::info!("LE Audio: quiet scan beside the stream");
            self.scan_starts(true, QUIET_SCAN, false);
        }
        works
    }

    fn le_scan_results(&self) -> Vec<LeScanResult> {
        self.devices.update(|s| s.results.clone())
    }

    fn le_scan_stop(&self) -> Vec<LeScanResult> {
        if self.devices.update(|s| s.scanning) { self.scan_ends() } else { self.le_scan_results() }
    }

    fn le_devices(&self) -> Vec<LeDeviceInfo> {
        self.devices.update(|s| {
            let info = |(i, d): (usize, &Device)| LeDeviceInfo {
                id: LeDeviceId(i as u32),
                addr: d.addr,
                name: d.name.clone(),
                connected: d.handle.is_some(),
                ready: d.ready,
                last_error: d.last_error,
                sink_locations: 0,
                sink_ases: 0,
                has_ascs: d.services.iter().any(|s| s.uuid16 == UUID_SERVICE_ASCS),
                pacs: String::new(),
                source_locations: 0,
                source_ases: 0,
                source_pacs: String::new(),
                roles: String::new(),
            };
            s.devices.iter().enumerate().map(info).collect()
        })
    }

    fn le_connect_unsecured(&self, addr: LeAddr, name: &str, timeout: Duration) -> Result<LeDeviceId, String> {
        self.connect_as(addr, name, timeout, timeout, How::Open)
    }

    fn le_connected(&self, device: LeDeviceId) -> bool {
        self.devices.handle(device).is_some()
    }

    fn le_disconnect(&self, device: LeDeviceId) {
        self.end_le_link(device.0 as usize);
    }

    fn le_services(&self, device: LeDeviceId) -> Vec<LeGattService> {
        self.devices.device(device, |d| Some(d.services.clone())).unwrap_or_default()
    }

    fn le_write(&self, device: LeDeviceId, value_handle: u16, value: Vec<u8>) -> Result<(), u8> {
        self.gatt(device, Operation::Write { value: value_handle, data: value }).map(|_| ())
    }

    fn le_write_command(&self, device: LeDeviceId, value_handle: u16, value: Vec<u8>) -> Result<(), u8> {
        self.gatt(device, Operation::WriteCommand { value: value_handle, data: value }).map(|_| ())
    }

    fn le_watch(&self, device: LeDeviceId, value_handle: u16) -> Result<Receiver<Vec<u8>>, u8> {
        self.watch(device, value_handle, false)
    }

    fn le_watch_any(&self, device: LeDeviceId, value_handle: u16) -> Result<Receiver<Vec<u8>>, u8> {
        self.watch(device, value_handle, true)
    }

    fn le_read(&self, device: LeDeviceId, value_handle: u16) -> Result<Vec<u8>, u8> {
        match self.gatt(device, Operation::Read { value: value_handle })? {
            GattAnswer::Value(v) => Ok(v),
            _ => Err(LE_NO_ANSWER),
        }
    }
}

impl LeCentral for StackHost {
    fn le_ready(&self) -> bool {
        self.le_works()
    }

    fn le_find(&self, addr: [u8; 6], timeout: Duration) -> Option<LeScanResult> {
        self.le_find_any(&[addr], timeout).map(|f| f.1)
    }

    fn le_find_any(&self, addrs: &[[u8; 6]], timeout: Duration) -> Option<(usize, LeScanResult)> {
        self.find_any(addrs, &[], FULL_SCAN, timeout)
    }

    fn le_find_any_avoiding(
        &self,
        addrs: &[[u8; 6]],
        avoid: &[[u8; 6]],
        timeout: Duration,
    ) -> Option<(usize, LeScanResult)> {
        self.find_any(addrs, avoid, FULL_SCAN, timeout)
    }

    fn le_find_any_quietly(&self, addrs: &[[u8; 6]], timeout: Duration) -> Option<(usize, LeScanResult)> {
        self.find_any(addrs, &[], QUIET_SCAN, timeout)
    }

    fn le_watch_returning(
        &self,
        addrs: &[[u8; 6]],
        timeout: Duration,
        stop: &dyn Fn() -> bool,
    ) -> Option<(usize, LeScanResult)> {
        if !self.le_works() || addrs.is_empty() {
            return None;
        }
        self.scan_starts(true, QUIET_SCAN, false);
        let asks = || self.best_of(addrs, &[]).filter(|f| f.1.asks_to_connect());
        let found = self.le_wait(timeout, || if stop() { Some(None) } else { asks().map(Some) }).flatten();
        self.scan_ends();
        if let Some((i, r)) = &found {
            tracing::info!("LE Audio: device {i} of the list asks to connect again, advert {}", r.advert_kind());
        }
        found
    }

    fn le_connect(&self, addr: LeAddr, name: &str, timeout: Duration) -> Result<LeDeviceId, String> {
        self.connect_as(addr, name, timeout, timeout, How::Paired)
    }

    fn le_connect_within(
        &self,
        addr: LeAddr,
        name: &str,
        link: Duration,
        timeout: Duration,
    ) -> Result<LeDeviceId, String> {
        self.connect_as(addr, name, link, timeout, How::Paired)
    }

    /// The same as [`LeCentral::le_connect`]: no profile reads a device yet
    fn le_connect_bare(&self, addr: LeAddr, name: &str, timeout: Duration) -> Result<LeDeviceId, String> {
        self.connect_as(addr, name, timeout, timeout, How::Paired)
    }

    fn le_connect_with_keys(&self, addr: LeAddr, timeout: Duration) -> Result<LeDeviceId, String> {
        self.connect_as(addr, "", timeout, timeout, How::StoredKeys)
    }

    fn le_disconnect_all(&self) {
        let count = self.devices.update(|s| s.devices.len());
        (0..count).for_each(|i| self.end_le_link(i));
    }

    fn le_cancelled(&self) -> bool {
        self.canceller.is_cancelled()
    }

    fn le_set_link_interval(&self, device: LeDeviceId, interval: u16, timeout: u16) -> Result<(), u8> {
        let handle = self.devices.handle(device).ok_or(status::UNKNOWN_CONNECTION)?;
        let params = ConnectionParams { interval_min: interval, interval_max: interval, latency: 0, timeout };
        self.stack.le_update(handle, params, CALL_TIMEOUT).map(|_| ()).map_err(|e| match e {
            LeError::Status(s) => s,
            LeError::LinkDown(_) => status::UNKNOWN_CONNECTION,
        })
    }

    fn le_down_reason(&self, device: LeDeviceId) -> Option<u8> {
        self.devices.device(device, |d| d.handle.is_none().then_some(d.last_error))
    }

    fn le_link_interval(&self, device: LeDeviceId) -> Option<u16> {
        self.devices.device(device, |d| d.handle.map(|_| d.interval))
    }

    /// None: a device's set is not read
    fn le_known_sets(&self) -> Vec<(u32, Vec<[u8; 6]>)> {
        Vec::new()
    }

    fn le_remote_volume(&self) -> Option<u8> {
        None
    }

    fn le_request_volume(&self, _level: u8) -> bool {
        false
    }
}
