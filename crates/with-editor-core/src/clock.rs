//! 時刻と待ち時間の時計。チャットのメッセージの時刻（`docs/spec/chat.md` の「メッセージ」）と、イベントの流れの
//! `: ping` の間隔（「接続の保ち方」）と、未保存の変更の控えを書くまでの待ち（`docs/spec/files.md` の「書く時点」）に使う。
//!
//! アプリは [`SystemClock`]（ローカルの時差付きの今の時刻と tokio の時間）を使い、テストは [`ManualClock`] に
//! 差し替えて、実時間を待たずに時刻を決め、時間を進める。

use std::{
    fmt,
    future::Future,
    pin::Pin,
    sync::{Arc, Mutex, MutexGuard},
    time::Duration,
};

use chrono::{DateTime, FixedOffset, Local, SecondsFormat};
use tokio::sync::oneshot;

/// 待つための future。
pub type Sleep = Pin<Box<dyn Future<Output = ()> + Send>>;

/// 今の時刻と、時間を待つ方法。
pub trait Clock: Send + Sync + fmt::Debug {
    /// 今の時刻（ローカルの時差付き）。
    fn now(&self) -> DateTime<FixedOffset>;

    /// `duration` たったら終わる future。呼んだ時点から数える（初めて poll した時点ではない）。
    fn sleep(&self, duration: Duration) -> Sleep;

    /// 時刻 `deadline` になったら終わる future。過ぎていればすぐ終わる。
    fn sleep_until(&self, deadline: DateTime<FixedOffset>) -> Sleep {
        self.sleep((deadline - self.now()).to_std().unwrap_or_default())
    }
}

/// 時刻を RFC 3339 の時差付き・秒までの形（例 `2026-11-29T10:15:30+09:00`）にする。
pub fn rfc3339(time: &DateTime<FixedOffset>) -> String {
    time.to_rfc3339_opts(SecondsFormat::Secs, false)
}

/// OS の時計（ローカルの時差）と tokio の時間。
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> DateTime<FixedOffset> {
        Local::now().fixed_offset()
    }

    fn sleep(&self, duration: Duration) -> Sleep {
        Box::pin(tokio::time::sleep(duration))
    }
}

/// 手で進める時計（テスト用）。[`ManualClock::advance`]・[`ManualClock::set`] で進めたときだけ時刻が変わり、
/// 待っている future のうち時刻が来たものが終わる。複製しても同じ時計を指す。
#[derive(Debug, Clone)]
pub struct ManualClock {
    inner: Arc<Mutex<Manual>>,
}

#[derive(Debug)]
struct Manual {
    now: DateTime<FixedOffset>,
    waiters: Vec<(DateTime<FixedOffset>, oneshot::Sender<()>)>,
}

impl ManualClock {
    /// `now` から始まる時計。
    pub fn new(now: DateTime<FixedOffset>) -> Self {
        Self {
            inner: Arc::new(Mutex::new(Manual {
                now,
                waiters: Vec::new(),
            })),
        }
    }

    /// RFC 3339 の時刻（例 `2026-11-29T10:15:30+09:00`）から始まる時計。読めなければ panic する。
    pub fn at(rfc3339: &str) -> Self {
        Self::new(DateTime::parse_from_rfc3339(rfc3339).expect("RFC 3339 の時刻"))
    }

    fn lock(&self) -> MutexGuard<'_, Manual> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// 時刻を `now` にし、時刻が来た待ちを終える。
    pub fn set(&self, now: DateTime<FixedOffset>) {
        let mut manual = self.lock();
        manual.now = now;
        let (due, waiting) = std::mem::take(&mut manual.waiters)
            .into_iter()
            .partition(|(deadline, _)| *deadline <= now);
        manual.waiters = waiting;
        drop(manual);
        for (_, waiter) in due {
            let _ = waiter.send(());
        }
    }

    /// 時刻を RFC 3339 の時刻にする。読めなければ panic する。
    pub fn set_rfc3339(&self, rfc3339: &str) {
        self.set(DateTime::parse_from_rfc3339(rfc3339).expect("RFC 3339 の時刻"));
    }

    /// 時刻を `duration` 進める。
    pub fn advance(&self, duration: Duration) {
        let now = self.lock().now + duration;
        self.set(now);
    }

    /// 終わっていない待ちの数。
    pub fn waiting(&self) -> usize {
        self.lock()
            .waiters
            .iter()
            .filter(|(_, waiter)| !waiter.is_closed())
            .count()
    }
}

impl Clock for ManualClock {
    fn now(&self) -> DateTime<FixedOffset> {
        self.lock().now
    }

    fn sleep(&self, duration: Duration) -> Sleep {
        if duration.is_zero() {
            return Box::pin(std::future::ready(()));
        }
        let now = self.lock().now;
        self.wait_until(now + duration)
    }

    fn sleep_until(&self, deadline: DateTime<FixedOffset>) -> Sleep {
        self.wait_until(deadline)
    }
}

impl ManualClock {
    /// 時刻 `deadline` まで待つ。今の時刻を読むのと待ちを足すのを同じロックの中で行い、間に進めた時間を取りこぼさない。
    fn wait_until(&self, deadline: DateTime<FixedOffset>) -> Sleep {
        let (sender, receiver) = oneshot::channel();
        {
            let mut manual = self.lock();
            if deadline <= manual.now {
                return Box::pin(std::future::ready(()));
            }
            manual.waiters.retain(|(_, waiter)| !waiter.is_closed());
            manual.waiters.push((deadline, sender));
        }
        Box::pin(async move {
            // 時計が捨てられたら、いつまでも終わらない。
            if receiver.await.is_err() {
                std::future::pending::<()>().await;
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rfc3339_has_offset_and_seconds() {
        let clock = ManualClock::at("2026-11-29T10:15:30.789+09:00");
        assert_eq!(rfc3339(&clock.now()), "2026-11-29T10:15:30+09:00");
        let utc = ManualClock::at("2026-11-29T01:15:30Z");
        assert_eq!(rfc3339(&utc.now()), "2026-11-29T01:15:30+00:00");
    }

    #[test]
    fn system_clock_formats_with_an_offset() {
        let text = rfc3339(&SystemClock.now());
        assert!(DateTime::parse_from_rfc3339(&text).is_ok(), "{text}");
        assert!(!text.ends_with('Z'), "{text}");
    }

    #[tokio::test]
    async fn manual_sleep_ends_only_when_advanced_past_the_deadline() {
        let clock = ManualClock::at("2026-11-29T10:00:00+09:00");
        let mut sleep = clock.sleep(Duration::from_secs(15));
        assert_eq!(clock.waiting(), 1);

        clock.advance(Duration::from_secs(14));
        assert!(
            tokio::time::timeout(Duration::from_millis(20), &mut sleep)
                .await
                .is_err()
        );

        clock.advance(Duration::from_secs(1));
        tokio::time::timeout(Duration::from_secs(1), sleep)
            .await
            .expect("15 秒たったら終わる");
        assert_eq!(clock.waiting(), 0);
        assert_eq!(rfc3339(&clock.now()), "2026-11-29T10:00:15+09:00");
    }

    #[tokio::test]
    async fn manual_sleep_until_ends_at_the_time_and_is_ready_if_past() {
        let clock = ManualClock::at("2026-11-29T10:00:00+09:00");
        let deadline = DateTime::parse_from_rfc3339("2026-11-29T10:00:01+09:00").unwrap();
        let mut sleep = clock.sleep_until(deadline);
        clock.advance(Duration::from_millis(999));
        assert!(
            tokio::time::timeout(Duration::from_millis(20), &mut sleep)
                .await
                .is_err()
        );
        clock.advance(Duration::from_millis(1));
        tokio::time::timeout(Duration::from_secs(1), sleep)
            .await
            .expect("時刻が来たら終わる");
        tokio::time::timeout(Duration::from_millis(100), clock.sleep_until(deadline))
            .await
            .expect("過ぎていればすぐ終わる");
        assert_eq!(clock.waiting(), 0);
    }

    #[tokio::test]
    async fn zero_sleep_is_ready() {
        let clock = ManualClock::at("2026-11-29T10:00:00+09:00");
        tokio::time::timeout(Duration::from_millis(100), clock.sleep(Duration::ZERO))
            .await
            .expect("すぐ終わる");
    }

    #[test]
    fn dropped_sleeps_are_not_counted() {
        let clock = ManualClock::at("2026-11-29T10:00:00+09:00");
        drop(clock.sleep(Duration::from_secs(1)));
        assert_eq!(clock.waiting(), 0);
    }
}
