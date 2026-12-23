//! 플로팅 타이머 창의 자리 계산(6-1). 창 없이 시험할 수 있게 숫자만 다룬다. 좌표는 가상 화면의 물리 픽셀.
//!
//! - 크기는 창이 알려 주는 값을 쓰지 않고 모니터 배율로 계산한다. Slint는 창을 띄운 직후 크기와 배율을 100% 기준으로
//!   알려 줘서 200% 화면에서 창이 밖으로 걸칠 수 있다(04 문서 5절).
//! - 저장한 자리의 모니터가 그대로면 그 자리에 둔다. 모니터가 바뀌었으면 가까운 모니터에서 같은 구석 쪽에 둔다.
//! - 창 전체가 어느 모니터 안에도 들지 않으면 모니터 안으로 끌어들인다. 작업 표시줄 위에 놓는 것은 막지 않는다.

use takt_platform::floating::{Monitor, Rect};

/// 창 크기(논리 px). `ui/main.slint`의 FloatWindow와 같아야 한다(시험이 실제 창 크기로 확인한다).
pub const WIDTH: i32 = 128;
pub const HEIGHT: i32 = 48;
/// 처음 띄울 때 작업 영역 오른쪽 아래에서 띄우는 거리(논리 px).
pub const MARGIN: i32 = 24;

/// 저장하는 자리: 왼쪽 위 좌표와 그때 있던 모니터.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FloatPlace {
    pub x: i32,
    pub y: i32,
    pub monitor: Rect,
}

impl FloatPlace {
    /// 지금 창 자리 → 저장할 값. 모니터는 창 가운데에서 가장 가까운 것.
    pub fn of(window: Rect, monitors: &[Monitor]) -> Option<FloatPlace> {
        let m = nearest(center(window), monitors)?;
        Some(FloatPlace { x: window.left, y: window.top, monitor: m.bounds })
    }

    pub fn to_setting(self) -> String {
        let m = self.monitor;
        [self.x, self.y, m.left, m.top, m.right, m.bottom].map(|v| v.to_string()).join(",")
    }

    pub fn parse(s: &str) -> Option<FloatPlace> {
        let v: Vec<i32> = s.split(',').map(|p| p.trim().parse().ok()).collect::<Option<_>>()?;
        let [x, y, l, t, r, b] = v[..] else { return None };
        (r > l && b > t).then(|| FloatPlace { x, y, monitor: Rect::new(l, t, r, b) })
    }
}

/// 모니터 배율에서의 창 크기(물리 px).
pub fn size_at(dpi: u32) -> (i32, i32) {
    (scale(WIDTH, dpi), scale(HEIGHT, dpi))
}

fn scale(v: i32, dpi: u32) -> i32 {
    ((v as i64 * dpi.max(48) as i64 + 48) / 96) as i32
}

fn center(r: Rect) -> (i32, i32) {
    (r.left + r.width() / 2, r.top + r.height() / 2)
}

fn nearest((x, y): (i32, i32), monitors: &[Monitor]) -> Option<&Monitor> {
    monitors.iter().min_by_key(|m| {
        let b = m.bounds;
        let dx = (b.left - x).max(x - (b.right - 1)).max(0) as i64;
        let dy = (b.top - y).max(y - (b.bottom - 1)).max(0) as i64;
        dx * dx + dy * dy
    })
}

/// 창 전체가 모니터들 안에 있는지(두 모니터에 걸친 것은 괜찮다).
fn fully_visible(r: Rect, monitors: &[Monitor]) -> bool {
    let area = r.width() as i64 * r.height() as i64;
    let seen: i64 = monitors
        .iter()
        .map(|m| {
            let w = (r.right.min(m.bounds.right) - r.left.max(m.bounds.left)).max(0) as i64;
            let h = (r.bottom.min(m.bounds.bottom) - r.top.max(m.bounds.top)).max(0) as i64;
            w * h
        })
        .sum();
    seen >= area
}

/// 창이 화면 밖으로 나갔으면 가장 가까운 모니터 안의 자리. 그대로 두어도 되면 같은 자리.
pub fn pull_in(window: Rect, monitors: &[Monitor]) -> (i32, i32) {
    let here = (window.left, window.top);
    if fully_visible(window, monitors) {
        return here;
    }
    let Some(m) = nearest(center(window), monitors) else { return here };
    let b = m.bounds;
    let fit = |v: i32, lo: i32, hi: i32| v.min(hi).max(lo);
    (fit(here.0, b.left, b.right - window.width()), fit(here.1, b.top, b.bottom - window.height()))
}

/// 창을 띄울 자리.
pub fn place(saved: Option<FloatPlace>, monitors: &[Monitor]) -> Option<(i32, i32)> {
    let Some(s) = saved else {
        let m = monitors.iter().find(|m| m.primary).or(monitors.first())?;
        let (w, h) = size_at(m.dpi);
        let gap = scale(MARGIN, m.dpi);
        return Some(pull_in(Rect::at(m.work.right - w - gap, m.work.bottom - h - gap, w, h), monitors));
    };
    if let Some(m) = monitors.iter().find(|m| m.bounds == s.monitor) {
        let (w, h) = size_at(m.dpi);
        return Some(pull_in(Rect::at(s.x, s.y, w, h), monitors));
    }
    // 그때의 모니터가 없다(뽑았거나 해상도가 바뀜): 가까운 모니터에서 같은 구석까지의 거리를 지킨다.
    let m = nearest((s.x, s.y), monitors)?;
    let (w, h) = size_at(m.dpi);
    let axis = |v: i32, len: i32, old: (i32, i32), new: (i32, i32)| {
        let (near, far) = (v - old.0, old.1 - (v + len));
        if near <= far {
            new.0 + near
        } else {
            new.1 - far - len
        }
    };
    let (o, b) = (s.monitor, m.bounds);
    let x = axis(s.x, w, (o.left, o.right), (b.left, b.right));
    let y = axis(s.y, h, (o.top, o.bottom), (b.top, b.bottom));
    let r = Rect::at(x, y, w, h);
    // 옮겨 계산한 자리는 반드시 이 모니터 안에 둔다.
    Some(pull_in(r, std::slice::from_ref(m)))
}
