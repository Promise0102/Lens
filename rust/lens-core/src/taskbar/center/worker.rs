//! A worker generation owns the pending write/read state. All device I/O
//! remains on its original COM worker. No credentials cross this boundary.
use super::*;
use std::collections::BTreeSet;

#[repr(i32)]
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Operation {
    Wifi,
    Bluetooth,
    Airplane,
    Volume,
    Mute,
    Output,
    Brightness,
    Scan,
    Disconnect,
    Connect,
    Connected,
    Forget,
    Pair,
    Pending,
}
#[repr(i32)]
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Query {
    System,
    Networks,
    Devices,
}
#[repr(C)]
pub struct Devices {
    ctx: Ptr,
    perform: extern "C" fn(Ptr, Operation, Str, i32) -> i32,
    read: extern "C" fn(Ptr, Query, Str, bool, Sink) -> bool,
    now: extern "C" fn() -> u64,
}
impl Devices {
    fn call(&self, op: Operation, text: &str, n: i32) -> i32 {
        (self.perform)(self.ctx, op, Str::new(text), n)
    }
    fn query(&self, what: Query, display: &str, rescan: bool) -> Option<Value> {
        let raw = Sink::receive(|out| (self.read)(self.ctx, what, Str::new(display), rescan, out))?;
        serde_json::from_str::<Value>(&raw)
            .ok()
            .filter(Value::is_object)
    }
}

#[derive(Default)]
pub struct Worker {
    generation: u64,
    display: String,
    rescan: bool,
    failed: BTreeSet<String>,
    topology: u64,
    wifi_page: bool,
    joining: String,
    status: &'static str,
    deadline: u64,
    next_devices: u64,
    pair: Value,
}
impl Worker {
    fn bind(&mut self, generation: u64) {
        if self.generation != generation {
            // Retain only the user's selected monitor between panel openings.
            *self = Self {
                generation,
                display: std::mem::take(&mut self.display),
                ..Self::default()
            };
        }
    }
    fn bluetooth(&mut self, port: &Devices, key: &str, value: &Value) -> Option<Value> {
        match key {
            "refresh" if (port.now)() >= self.next_devices => {}
            "retry-devices" => {}
            "pair" => {
                let target = value.as_str().filter(|s| !s.is_empty())?;
                self.pair = json!({"id":target,"success":port.call(Operation::Pair,target,0)==1});
            }
            _ => return None,
        }
        let mut data = port.query(Query::Devices, "", false)?;
        self.next_devices =
            (port.now)().saturating_add(if flag(&data, "bluetoothListIncomplete") {
                15_000
            } else {
                4_000
            });
        if !self.pair.is_null() {
            data["pair"] = self.pair.clone();
        }
        Some(data)
    }
    fn execute(&mut self, port: &Devices, key: &str, v: &Value) -> Option<Value> {
        use Operation::*;
        let bool_op = |op| Some(port.call(op, "", i32::from(v.as_bool()?)));
        let percent = |v: &Value| {
            v.as_i64()
                .filter(|n| (0..=100).contains(n))
                .map(|n| n as i32)
        };
        match key {
            "refresh" => self.rescan |= v == true,
            "brightness-rescan" => {
                if let Some(tag) = v.as_u64() {
                    self.topology = tag;
                }
                self.rescan = true;
                self.failed.clear();
            }
            "wifi" => {
                bool_op(Wifi)?;
            }
            "bluetooth" => {
                bool_op(Bluetooth)?;
            }
            "airplane" => {
                bool_op(Airplane)?;
            }
            "volume" => {
                port.call(Volume, "", percent(v)?);
            }
            "mute" => {
                bool_op(Mute)?;
            }
            "output" => {
                port.call(Output, v.as_str()?, 0);
            }
            "display" => self.display = v.as_str()?.to_owned(),
            "brightness" => {
                let target = v["id"].as_str().filter(|s| !s.is_empty())?;
                if port.call(Brightness, target, percent(&v["level"])?) == 1 {
                    let recovered = self.failed.remove(target);
                    // The client already painted this drag. Avoid a full device
                    // enumeration per pixel unless a failed monitor recovered.
                    if !self.rescan && !recovered {
                        return None;
                    }
                } else {
                    self.failed.insert(target.to_owned());
                    self.rescan = true;
                }
            }
            "view" => {
                self.wifi_page = v.as_str()? == "wifi";
                if self.wifi_page {
                    port.call(Scan, "", 0);
                }
            }
            "scan" => {
                port.call(Scan, "", 0);
            }
            "disconnect" => {
                port.call(Disconnect, "", 0);
            }
            "connect" => {
                let ssid = v.as_str().filter(|s| !s.is_empty())?;
                if self.status == "started" && self.joining != ssid {
                    port.call(Forget, &self.joining, 0);
                }
                self.joining = ssid.to_owned();
                self.status = match port.call(Connect, ssid, 0) {
                    0 => "started",
                    1 => "needs-password",
                    2 => "unsupported",
                    _ => "failed",
                };
                self.deadline = (port.now)().saturating_add(15_000);
            }
            _ => return None,
        }
        if port.call(Pending, "", 0) != 0 {
            return None;
        }
        let mut data = port.query(Query::System, &self.display, self.rescan)?;
        self.rescan = false;
        if !data["brightness"].is_object() {
            return None;
        }
        self.failed
            .retain(|target| screens(&data).iter().any(|s| id(s) == target));
        data["brightnessTopology"] = json!(self.topology);
        data["brightness"]["failed"] = json!(self.failed);
        if self.status == "started" {
            if port.call(Connected, &self.joining, 0) == 1 {
                self.status = "connected";
            } else if (port.now)() > self.deadline {
                port.call(Forget, &self.joining, 0);
                self.status = "failed";
            }
        }
        if !self.joining.is_empty() {
            data["join"] = json!({"ssid":self.joining,"status":self.status});
        }
        if self.wifi_page {
            let wifi = &data["wifi"];
            if flag(wifi, "on") || (!flag(wifi, "available") && flag(&data, "wifiAdapter")) {
                let mut network = port.query(Query::Networks, "", false)?;
                data["networks"] = network["networks"].take();
                if let Some(error) = network.get("wifiListError") {
                    data["wifiListError"] = error.clone();
                }
            } else {
                data["networks"] = json!([]);
            }
        }
        Some(data)
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_center_worker_new() -> *mut Worker {
    Box::into_raw(Box::<Worker>::default())
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lens_center_worker_free(w: *mut Worker) {
    // SAFETY: unique owner lives until the serial queue exits.
    if !w.is_null() {
        drop(unsafe { Box::from_raw(w) })
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_center_job(
    w: &mut Worker,
    p: &Devices,
    generation: u64,
    bluetooth: bool,
    key: Str,
    raw: Str,
    out: Sink,
) -> bool {
    w.bind(generation);
    let Some(key) = key.get() else { return false };
    let Some(v) = raw.get().and_then(|s| serde_json::from_str(s).ok()) else {
        return false;
    };
    let result = if bluetooth {
        w.bluetooth(p, key, &v)
    } else {
        w.execute(p, key, &v)
    };
    result.is_some_and(|v| out.send(&v.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[derive(Default)]
    struct Fake {
        writes: Vec<(Operation, String, i32)>,
        queries: Vec<(Query, bool)>,
        fail: bool,
    }
    extern "C" fn op(ptr: Ptr, op: Operation, target: Str, n: i32) -> i32 {
        // SAFETY: fixture is scoped to each synchronous test.
        let f = unsafe { &mut *ptr.cast::<Fake>() };
        f.writes.push((op, target.owned().unwrap(), n));
        i32::from(!f.fail && matches!(op, Operation::Brightness | Operation::Pair))
    }
    extern "C" fn read(ptr: Ptr, q: Query, _: Str, rescan: bool, sink: Sink) -> bool {
        // SAFETY: fixture is scoped to each synchronous test.
        let f = unsafe { &mut *ptr.cast::<Fake>() };
        f.queries.push((q, rescan));
        let data = match q {
            Query::System => json!({"brightness":{"displays":[{"id":"B"}]},"wifi":{"on":true}}),
            Query::Networks => json!({"networks":[],"wifiListError":5}),
            Query::Devices => json!({"devices":[],"bluetoothListIncomplete":true}),
        };
        sink.send(&data.to_string())
    }
    extern "C" fn now() -> u64 {
        1000
    }
    fn port(f: &mut Fake) -> Devices {
        Devices {
            ctx: (f as *mut Fake).cast(),
            perform: op,
            read,
            now,
        }
    }
    #[test]
    fn monitor_writes_use_captured_identity_and_recover_only_after_ack() {
        let mut fake = Fake::default();
        let p = port(&mut fake);
        let mut w = Worker::default();
        let job = json!({"id":"B","level":76});
        assert!(w.execute(&p, "brightness", &job).is_none());
        assert!(fake.queries.is_empty());
        assert_eq!(fake.writes[0], (Operation::Brightness, "B".to_string(), 76));
        fake.fail = true;
        assert_eq!(
            w.execute(&p, "brightness", &job).unwrap()["brightness"]["failed"],
            json!(["B"])
        );
        fake.fail = false;
        assert_eq!(
            w.execute(&p, "brightness", &job).unwrap()["brightness"]["failed"],
            json!([])
        );
        assert_eq!(
            fake.queries,
            [(Query::System, true), (Query::System, false)]
        );
        assert!(
            w.execute(&p, "brightness", &json!({"id":"B","level":101}))
                .is_none()
        );
    }
    #[test]
    fn generation_resets_throttle_and_clears_old_pair_and_network_results() {
        let mut fake = Fake::default();
        let p = port(&mut fake);
        let mut w = Worker::default();
        w.bind(1);
        let result = w.bluetooth(&p, "pair", &json!("demo")).unwrap();
        assert_eq!(result["pair"]["success"], true);
        assert!(w.bluetooth(&p, "refresh", &Value::Null).is_none());
        assert!(w.bluetooth(&p, "retry-devices", &Value::Null).is_some());
        let network = w.execute(&p, "view", &json!("wifi")).unwrap();
        assert_eq!(network["wifiListError"], 5);
        w.bind(2);
        assert!(w.bluetooth(&p, "refresh", &Value::Null).unwrap()["pair"].is_null());
        assert!(w.execute(&p, "refresh", &json!(false)).unwrap()["networks"].is_null());
    }
}
