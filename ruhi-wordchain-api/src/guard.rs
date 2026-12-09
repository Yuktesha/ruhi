use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::Deserialize;

#[derive(Debug)]
pub struct CostGuard {
    max_rpm: usize,
    degraded: AtomicBool,
    admin_token: Option<String>,
    buckets: Mutex<HashMap<String, VecDeque<Instant>>>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BudgetAlertPayload {
    #[serde(default)]
    pub cost_amount: f64,
    #[serde(default)]
    pub budget_amount: f64,
    #[serde(default)]
    pub budget_display_name: Option<String>,
    #[serde(default)]
    pub currency_code: Option<String>,
}

impl CostGuard {
    pub fn new(max_rpm: usize, initial_degraded: bool, admin_token: Option<String>) -> Self {
        let cleaned_token = admin_token
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        Self {
            max_rpm,
            degraded: AtomicBool::new(initial_degraded),
            admin_token: cleaned_token,
            buckets: Mutex::new(HashMap::new()),
        }
    }

    pub fn from_env() -> Self {
        let max_rpm = std::env::var("RATE_LIMIT_RPM")
            .ok()
            .and_then(|s| s.trim().parse::<usize>().ok())
            .unwrap_or(60);
        let initial_degraded = std::env::var("DEGRADED_MODE")
            .map(|s| matches!(s.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes"))
            .unwrap_or(false);
        let admin_token = std::env::var("ADMIN_BUDGET_TOKEN").ok();
        Self::new(max_rpm, initial_degraded, admin_token)
    }

    pub fn max_rpm(&self) -> usize {
        self.max_rpm
    }

    pub fn is_degraded(&self) -> bool {
        self.degraded.load(Ordering::Relaxed)
    }

    pub fn set_degraded(&self, val: bool) {
        self.degraded.store(val, Ordering::Relaxed);
    }

    pub fn verify_admin_token(&self, provided: Option<&str>) -> bool {
        let expected = match &self.admin_token {
            Some(t) if !t.is_empty() => t.as_bytes(),
            _ => return false,
        };
        let actual = match provided {
            Some(p) => p.trim().as_bytes(),
            None => return false,
        };
        if expected.len() != actual.len() {
            return false;
        }
        let mut diff = 0u8;
        for (&a, &b) in expected.iter().zip(actual.iter()) {
            diff |= a ^ b;
        }
        diff == 0
    }

    /// Sliding-window 60-second per-IP rate limiter. Returns `Ok(())` if allowed,
    /// or `Err(retry_after_secs)` if limit is exceeded.
    pub fn check_rate_limit(&self, client_ip: &str) -> Result<(), u64> {
        if self.max_rpm == 0 {
            return Ok(());
        }
        let now = Instant::now();
        let window = Duration::from_secs(60);
        let mut map = self.buckets.lock().unwrap_or_else(|e| e.into_inner());

        // Periodic pruning so long-lived instances never leak IP keys
        if map.len() > 2048 {
            map.retain(|_, q| {
                while let Some(&front) = q.front() {
                    if now.duration_since(front) > window {
                        q.pop_front();
                    } else {
                        break;
                    }
                }
                !q.is_empty()
            });
        }

        let queue = map.entry(client_ip.to_string()).or_default();
        while let Some(&front) = queue.front() {
            if now.duration_since(front) > window {
                queue.pop_front();
            } else {
                break;
            }
        }

        if queue.len() >= self.max_rpm {
            let retry_after = queue
                .front()
                .map(|&oldest| {
                    let elapsed = now.duration_since(oldest);
                    60u64.saturating_sub(elapsed.as_secs()).max(1)
                })
                .unwrap_or(60);
            return Err(retry_after);
        }

        queue.push_back(now);
        Ok(())
    }

    pub fn evaluate_budget_alert(&self, alert: &BudgetAlertPayload) -> bool {
        if alert.budget_amount > 0.0 && alert.cost_amount >= alert.budget_amount {
            self.set_degraded(true);
            true
        } else {
            false
        }
    }
}

pub fn decode_base64_str(input: &str) -> Result<Vec<u8>, &'static str> {
    let mut out = Vec::with_capacity((input.len() * 3) / 4);
    let mut buf = 0u32;
    let mut bits = 0u8;

    for b in input.bytes() {
        if b.is_ascii_whitespace() {
            continue;
        }
        if b == b'=' {
            break;
        }
        let val = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            _ => return Err("invalid base64 character"),
        };
        buf = (buf << 6) | (val as u32);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((buf >> bits) & 0xff) as u8);
        }
    }
    Ok(out)
}
