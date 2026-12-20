use serde_json::{json, Value as V};
use std::cell::RefCell;

fn text(v: &V) -> &str {
    v.as_str().unwrap_or_default()
}
fn rows(v: &V) -> impl Iterator<Item = &V> {
    v.as_array().into_iter().flatten()
}
fn cursor(v: &V) -> String {
    if v["pagination"]["has_more"] == true {
        text(&v["pagination"]["next_cursor"]).into()
    } else {
        String::new()
    }
}
fn wallet(s: &str) -> bool {
    s.len() == 42 && s.starts_with("0x") && s[2..].bytes().all(|b| b.is_ascii_hexdigit())
}
fn users(data: &V) -> V {
    let mut result = vec![];
    for x in rows(data) {
        let addr = text(&x["proxyWallet"]);
        let addr = if addr.is_empty() {
            text(&x["user_id"])
        } else {
            addr
        };
        if wallet(addr) {
            let name = ["user_name", "name", "pseudonym"]
                .iter()
                .map(|k| text(&x[*k]))
                .find(|s| !s.is_empty());
            result.push(json!([addr, name, x["pnl"]]));
        }
    }
    V::Array(result)
}
#[derive(Default)]
struct Scan {
    wins: u64,
    losses: u64,
    count: u64,
    dep: i64,
    out: i64,
    first: Option<(u64, f64)>,
    next: String,
}
impl Scan {
    fn append(&mut self, r: &V, funds: bool) -> V {
        for x in rows(&r["data"]) {
            self.count += 1;
            if funds {
                let Some(amount) = x["usdc_size"].as_f64() else {
                    continue;
                };
                // Use integer micro-USDC so summation does not accumulate rounding error.
                let micros = (amount * 1e6).round() as i64;
                match text(&x["type"]) {
                    "DEPOSIT" => {
                        self.dep += micros;
                        if let Some(t) = x["timestamp"].as_u64() {
                            if self.first.is_none_or(|(old, _)| old > t) {
                                self.first = Some((t, amount));
                            }
                        }
                    }
                    "WITHDRAWAL" => self.out += micros,
                    _ => (),
                }
            } else if let Some(p) = x["realized_pnl"].as_f64() {
                if p > 0. {
                    self.wins += 1
                } else if p < 0. {
                    self.losses += 1
                }
            }
        }
        self.next = cursor(r);
        let total = self.wins + self.losses;
        let rate = if !self.next.is_empty() {
            "Scanning…".into()
        } else if total == 0 {
            "—".into()
        } else {
            format!("{:.1}%", 100. * self.wins as f64 / total as f64)
        };
        json!({"wins":self.wins,"losses":self.losses,"count":self.count,"rate":rate,"cursor":self.next,
 "dep":self.dep as f64/1e6,"out":self.out as f64/1e6,"first":self.first.map(|(t,a)|json!({"timestamp":t,"usdc_size":a}))})
    }
}
#[derive(Default)]
struct Grid {
    items: Vec<V>,
    next: String,
    start: usize,
}
impl Grid {
    fn page(&mut self, n: usize, delta: i64) -> V {
        let n = n.max(1);
        self.start = self.start / n * n;
        if delta < 0 {
            self.start = self.start.saturating_sub(n)
        } else if delta > 0 {
            self.start += n
        }
        let len = self.items.len();
        if self.start + n > len && !self.next.is_empty() {
            return json!({"load":true});
        }
        if self.start >= len {
            self.start = len.saturating_sub(1) / n * n
        }
        let end = (self.start + n).min(len);
        let mut label = if len == 0 {
            "No records".into()
        } else {
            format!("{}–{}", self.start + 1, end)
        };
        if len > 0 && self.next.is_empty() {
            label += &format!(" of {len}")
        }
        json!({"part":self.items[self.start..end],"label":label,"back":self.start>0,"next":end<len||!self.next.is_empty()})
    }
}
fn normalize(mut x: V, i: usize) -> V {
    let title = ["title", "type"]
        .iter()
        .map(|k| text(&x[*k]))
        .find(|s| !s.is_empty())
        .unwrap_or("Position")
        .to_owned();
    let outcome = text(&x["outcome"]).to_owned();
    let mut sub = vec![];
    if i == 2 {
        sub.push(
            ["type", "side"]
                .iter()
                .map(|k| text(&x[*k]))
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join(" "),
        );
        sub.push(outcome);
        x["amount"] = x[if x["type"] == "TIP" {
            "size"
        } else {
            "usdc_size"
        }]
        .clone();
    } else {
        sub.push(outcome);
        if x["redeemable"] == true {
            sub.push("Redeemable".into())
        }
        let size = &x[if i == 1 { "total_size" } else { "current_size" }];
        if let Some(n) = size.as_f64() {
            sub.push(format!("{n} shares"))
        }
        x["gain"] = x[if i == 1 { "realized_pnl" } else { "total_pnl" }].clone();
    }
    x["sub"] = json!(sub
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" · "));
    x["title"] = json!(title);
    x
}
#[derive(Default)]
struct Engine {
    grids: [Grid; 3],
    scans: [Scan; 2],
    history: Vec<(u64, f64)>,
}
impl Engine {
    fn run(&mut self, q: V) -> V {
        let i = q["index"].as_u64().unwrap_or_default().min(2) as usize;
        let data = &q["data"];
        match text(&q["op"]) {
            "reset" => {
                *self = Self::default();
                V::Null
            }
            "users" => users(data),
            "scan" => self.scans[i.min(1)].append(data, i == 1),
            "filter" => {
                self.grids[i] = Grid::default();
                V::Null
            }
            "request" => {
                let scan = q["scan"] == true;
                let mut params = json!({"user":q["user"],"limit":if scan{500}else{50}});
                let next = if scan {
                    &self.scans[i.min(1)].next
                } else {
                    &self.grids[i].next
                };
                if !next.is_empty() {
                    params["cursor"] = json!(next)
                }
                let path = if (scan && i == 1) || i == 2 {
                    params["exclude_deposits_withdrawals"] = json!(false);
                    if scan {
                        params["sort_direction"] = json!("ASC");
                        params["type"] = json!("DEPOSIT,WITHDRAWAL")
                    } else {
                        params["type"] = q["filter"].clone()
                    }
                    "activity"
                } else {
                    params["status"] = json!(if scan || i == 1 { "CLOSED" } else { "OPEN" });
                    "positions"
                };
                json!([path, params])
            }
            "append" => {
                let grid = &mut self.grids[i];
                grid.items.extend(
                    rows(&data["data"])
                        .filter(|v| v.is_object())
                        .cloned()
                        .map(|x| normalize(x, i)),
                );
                grid.next = cursor(data);
                V::Null
            }
            "page" => self.grids[i].page(
                q["size"].as_u64().unwrap_or(1) as usize,
                q["delta"].as_i64().unwrap_or(0),
            ),
            "history" => {
                self.history = rows(data)
                    .filter_map(|p| Some((p["timestamp"].as_u64()?, p["economic_pnl"].as_f64()?)))
                    .collect();
                self.history.sort_by_key(|p| p.0);
                json!(self.history.len())
            }
            "plot" => {
                let days = q["days"].as_u64().unwrap_or_default();
                let Some(&(end, _)) = self.history.last() else {
                    return V::Null;
                };
                let start = if days == 0 {
                    0
                } else {
                    end.saturating_sub((days - 1) * 86400)
                };
                let pts = &self.history[self.history.partition_point(|p| p.0 < start)..];
                let vals: Vec<_> = pts.iter().map(|p| p.1).collect();
                let lo = vals.iter().copied().fold(f64::INFINITY, f64::min);
                let hi = vals.iter().copied().fold(f64::NEG_INFINITY, f64::max);
                json!({"pts":pts.iter().map(|p|json!({"timestamp":p.0})).collect::<Vec<_>>(),"vals":vals,"lo":lo,"hi":hi,"up":vals.last()>=vals.first()})
            }
            _ => V::Null,
        }
    }
}

// Synchronous browser bridge. The output remains valid until the next call.
thread_local! {
 static ENGINE:RefCell<Engine>=RefCell::new(Engine::default());
 static BUFFER:RefCell<Vec<u8>>=const{RefCell::new(Vec::new())};
}
#[no_mangle]
pub extern "C" fn reserve(n: usize) -> *mut u8 {
    BUFFER.with_borrow_mut(|b| {
        b.resize(n, 0);
        b.as_mut_ptr()
    })
}
#[no_mangle]
pub extern "C" fn execute() -> *const u8 {
    BUFFER.with_borrow_mut(|b| {
        let q = serde_json::from_slice(b).unwrap_or(V::Null);
        let answer = ENGINE.with_borrow_mut(|e| e.run(q));
        b.clear();
        serde_json::to_writer(&mut *b, &answer).unwrap();
        b.as_ptr()
    })
}
#[no_mangle]
pub extern "C" fn length() -> usize {
    BUFFER.with_borrow(Vec::len)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn complete_rate_ignores_break_even() {
        let mut s = Scan::default();
        assert_eq!(s.append(&json!({"data":[{"realized_pnl":2}],"pagination":{"has_more":true,"next_cursor":"x"}}),false)["rate"],"Scanning…");
        assert_eq!(
            s.append(
                &json!({"data":[{"realized_pnl":0},{"realized_pnl":-1}]}),
                false
            )["rate"],
            "50.0%"
        );
    }
    #[test]
    fn transfers() {
        let r=Scan::default().append(&json!({"data":[{"type":"DEPOSIT","timestamp":4,"usdc_size":0.1},{"type":"DEPOSIT","timestamp":1,"usdc_size":0.2},{"type":"WITHDRAWAL","usdc_size":0.05}]}),true);
        assert_eq!(r["dep"], 0.3);
        assert_eq!(r["first"]["timestamp"], 1);
        assert_eq!(r["out"], 0.05);
    }
    #[test]
    fn paged_records() {
        let mut g = Grid {
            items: vec![json!(1), json!(2)],
            next: "x".into(),
            start: 0,
        };
        assert_eq!(g.page(2, 1)["load"], true);
        g.items.push(json!(3));
        g.next.clear();
        assert_eq!(g.page(2, 0)["part"], json!([3]));
        assert_eq!(g.page(2, -1)["part"], json!([1, 2]));
    }
    #[test]
    fn range() {
        let mut e = Engine::default();
        e.run(json!({"op":"history","data":[{"timestamp":900000,"economic_pnl":9},{"timestamp":1,"economic_pnl":1}]}));
        assert_eq!(e.run(json!({"op":"plot","days":7}))["vals"], json!([9.0]));
    }
}
