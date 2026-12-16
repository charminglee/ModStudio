//! 统一 UI 动效引擎：沿用原版 `motion.css`、`motion-presence.tsx`、`use-mod-list-motion.ts`
//! 与 `nav-selection-highlight.tsx` 的时长、延迟卸载、错峰入场与减少动态效果规则。

use gpui::{App, Context, Window};
use std::collections::HashMap;
use std::time::{Duration, Instant};

pub(crate) trait InteractionHost: Sized + 'static {
    fn interactions(&mut self) -> &mut InteractionMotionBank;

    /// 生成标准的悬停事件处理器，驱动 `InteractionMotionBank` 的 140ms/240ms 平滑过渡。
    fn bind_hover(
        cx: &mut Context<Self>,
        key: impl Into<String>,
    ) -> impl Fn(&bool, &mut Window, &mut App) + 'static {
        let key = key.into();
        cx.listener(move |this, &hovered: &bool, _, cx| {
            this.interactions()
                .set_hover(key.clone(), hovered, Instant::now(), cx.reduce_motion());
            cx.notify();
        })
    }

    /// 生成标准的鼠标按下事件处理器，驱动 70ms `scale: 0.975` 按压反馈。
    fn bind_press_down(
        cx: &mut Context<Self>,
        key: impl Into<String>,
    ) -> impl Fn(&gpui::MouseDownEvent, &mut Window, &mut App) + 'static {
        let key = key.into();
        cx.listener(move |this, _: &gpui::MouseDownEvent, _, cx| {
            this.interactions()
                .set_press(key.clone(), true, Instant::now(), cx.reduce_motion());
            cx.notify();
        })
    }

    /// 生成标准的鼠标抬起事件处理器，驱动 140ms 按压弹回。
    fn bind_press_up(
        cx: &mut Context<Self>,
        key: impl Into<String>,
    ) -> impl Fn(&gpui::MouseUpEvent, &mut Window, &mut App) + 'static {
        let key = key.into();
        cx.listener(move |this, _: &gpui::MouseUpEvent, _, cx| {
            this.interactions()
                .set_press(key.clone(), false, Instant::now(), cx.reduce_motion());
            cx.notify();
        })
    }
}

/// 短促响应时长（`--motion-fast: 140ms`）。
pub const MOTION_FAST: Duration = Duration::from_millis(140);
/// 标准过渡时长（`--motion-normal: 240ms`）。
pub const MOTION_NORMAL: Duration = Duration::from_millis(240);
/// 柔和落定时长（`--motion-slow: 360ms`）。
pub const MOTION_SLOW: Duration = Duration::from_millis(360);
/// 模态弹窗入场时长（`--animate-dialog-in: 280ms`）。
pub const MOTION_DIALOG_IN: Duration = Duration::from_millis(280);
/// 弹窗遮罩淡入时长（`.dialog-overlay: 180ms`）。
pub const MOTION_DIALOG_OVERLAY: Duration = Duration::from_millis(180);
/// 通用面板退场时长（`--animate-dialog-out` / `MotionPresence`: 160ms）。
pub const MOTION_EXIT: Duration = Duration::from_millis(160);
/// 抽屉滑入时长（`.app-drawer[data-state='open']: 180ms`）。
pub const MOTION_DRAWER_IN: Duration = Duration::from_millis(180);
/// 抽屉滑出时长（`.app-drawer[data-state='closed']: 150ms`）。
pub const MOTION_DRAWER_OUT: Duration = Duration::from_millis(150);
/// 弹出菜单入场时长（`200ms`）。
pub const MOTION_POPOVER_IN: Duration = Duration::from_millis(200);
/// 弹出菜单退场时长（`120ms`）。
pub const MOTION_POPOVER_OUT: Duration = Duration::from_millis(120);
/// 模组列表／设置项错峰入场时长（`300ms`）。
pub const MOTION_STAGGER_ITEM: Duration = Duration::from_millis(300);
/// 模组列表同分类筛选／排序位移动画时长（`use-mod-list-motion.ts: 260ms`）。
pub const MOTION_LIST_FLIP: Duration = Duration::from_millis(260);
/// 底部批量操作栏入场时长（`.batch-bar-enter: 300ms`）。
pub const MOTION_BATCH_BAR_IN: Duration = Duration::from_millis(300);
/// Toast 进出场时长（`[data-sonner-toast]: 360ms`）。
pub const MOTION_TOAST: Duration = Duration::from_millis(360);
/// Toast 图标弹入时长（`.toast-surface > svg: 280ms`）。
pub const MOTION_TOAST_ICON: Duration = Duration::from_millis(280);
/// 按下反馈时长（`button:active { scale: 0.975; transition-duration: 70ms }`）。
pub const MOTION_PRESS: Duration = Duration::from_millis(70);
/// 社区卡片悬停过渡时长（`.gamebanana-mod-card: 160ms ease`）。
pub const MOTION_CARD_HOVER: Duration = Duration::from_millis(160);
/// 社区截图悬停放大时长（`.gamebanana-screenshots img: 180ms ease`）。
pub const MOTION_SHOT_HOVER: Duration = Duration::from_millis(180);
/// 下载进度条宽度过渡时长（`.gamebanana-progress-track span: 180ms ease-out`）。
pub const MOTION_DOWNLOAD_BAR: Duration = Duration::from_millis(180);
/// 悬浮提示入场时长（`[role='tooltip']: 140ms --motion-out`）。
pub const MOTION_TOOLTIP_IN: Duration = Duration::from_millis(140);
/// 悬浮提示退场时长（`[role='tooltip'][data-state='closed']: 100ms ease-in`）。
pub const MOTION_TOOLTIP_OUT: Duration = Duration::from_millis(100);

/// 错峰入场最大延迟（第 4 项及之后统一为 72ms）。
pub const MAX_STAGGER_DELAY: Duration = Duration::from_millis(72);
/// 列表错峰最多作用前 6 项（对齐 `:nth-child(-n + 6)`）。
pub const MAX_STAGGER_ITEMS: usize = 6;
/// 模组列表 FLIP 单行最大位移（`±32px`）。
pub const LIST_FLIP_MAX_TRAVEL: f32 = 32.0;

/// 原版 `motion.css` 缓动曲线枚举。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MotionCurve {
    Linear,
    Ease,
    EaseIn,
    EaseOut,
    EaseInOut,
    /// `--motion-out: cubic-bezier(0.25, 0.7, 0.35, 1)`
    MotionOut,
    /// `--motion-settle: cubic-bezier(0.32, 0.76, 0.41, 1.08)`（允许轻微过冲回弹）
    MotionSettle,
    /// `.app-drawer[data-state='open']: cubic-bezier(0.22, 0.61, 0.36, 1)`
    DrawerIn,
    /// `.app-drawer[data-state='closed']: cubic-bezier(0.4, 0, 0.75, 0.65)`
    DrawerOut,
}

impl MotionCurve {
    /// 对归一化时间 `t ∈ [0, 1]` 采样缓动值。
    #[inline]
    pub fn sample(self, t: f32) -> f32 {
        let t = t.clamp(0.0, 1.0);
        if t <= 0.0 {
            return 0.0;
        }
        if t >= 1.0 {
            return 1.0;
        }
        match self {
            Self::Linear => t,
            Self::Ease => solve_cubic_bezier(0.25, 0.1, 0.25, 1.0, t),
            Self::EaseIn => solve_cubic_bezier(0.42, 0.0, 1.0, 1.0, t),
            Self::EaseOut => solve_cubic_bezier(0.0, 0.0, 0.58, 1.0, t),
            Self::EaseInOut => solve_cubic_bezier(0.42, 0.0, 0.58, 1.0, t),
            Self::MotionOut => solve_cubic_bezier(0.25, 0.7, 0.35, 1.0, t),
            Self::MotionSettle => solve_cubic_bezier(0.32, 0.76, 0.41, 1.08, t),
            Self::DrawerIn => solve_cubic_bezier(0.22, 0.61, 0.36, 1.0, t),
            Self::DrawerOut => solve_cubic_bezier(0.4, 0.0, 0.75, 0.65, t),
        }
    }
}

/// 精确求解 CSS `cubic-bezier(x1, y1, x2, y2)`，保留 `y` 超出 `0..=1` 的弹性回弹效果。
pub fn solve_cubic_bezier(x1: f32, y1: f32, x2: f32, y2: f32, x: f32) -> f32 {
    let cx = 3.0 * x1;
    let bx = 3.0 * (x2 - x1) - cx;
    let ax = 1.0 - cx - bx;

    let cy = 3.0 * y1;
    let by = 3.0 * (y2 - y1) - cy;
    let ay = 1.0 - cy - by;

    let sample_x = |s: f32| ((ax * s + bx) * s + cx) * s;
    let sample_y = |s: f32| ((ay * s + by) * s + cy) * s;
    let slope_x = |s: f32| (3.0 * ax * s + 2.0 * bx) * s + cx;

    let mut s = x;
    for _ in 0..8 {
        let err = sample_x(s) - x;
        if err.abs() < 1e-5 {
            return sample_y(s);
        }
        let slope = slope_x(s);
        if slope.abs() < 1e-6 {
            break;
        }
        s = (s - err / slope).clamp(0.0, 1.0);
    }

    let (mut lo, mut hi) = (0.0_f32, 1.0_f32);
    s = x;
    for _ in 0..24 {
        let cur = sample_x(s);
        if (cur - x).abs() < 1e-5 {
            break;
        }
        if cur < x {
            lo = s;
        } else {
            hi = s;
        }
        s = 0.5 * (lo + hi);
    }
    sample_y(s)
}

/// 原版错峰入场延迟（索引 0..6 -> `0 / 24 / 48 / 72 / 72 / 72ms`，第 7 项起无入场动画）。
#[inline]
pub fn stagger_delay(index: usize) -> Option<Duration> {
    if index >= MAX_STAGGER_ITEMS {
        return None;
    }
    let ms = match index {
        0 => 0,
        1 => 24,
        2 => 48,
        _ => 72,
    };
    Some(Duration::from_millis(ms))
}

/// 限制不透明度在 `0.0..=1.0`。
#[inline]
pub fn clamp_opacity(v: f32) -> f32 {
    v.clamp(0.0, 1.0)
}

/// 原版 `motion-content-in` 垂直入场偏移（`8px -> 0px`）。
#[inline]
pub fn content_in_offset_y(progress: f32) -> f32 {
    (1.0 - progress) * 8.0
}

/// 原版 `motion-sidebar-in` 水平入场偏移（`-8px -> 0px`）。
#[inline]
pub fn sidebar_in_offset_x(progress: f32) -> f32 {
    -(1.0 - progress) * 8.0
}

/// 一次性入场过渡（支持错峰延迟）。
#[derive(Debug, Clone, Copy)]
pub struct OneShotTransition {
    started_at: Instant,
    duration: Duration,
    curve: MotionCurve,
    max_delay: Duration,
    finished: bool,
}

impl OneShotTransition {
    pub fn start(now: Instant, duration: Duration, curve: MotionCurve) -> Self {
        Self {
            started_at: now,
            duration,
            curve,
            max_delay: Duration::ZERO,
            finished: duration.is_zero(),
        }
    }

    pub fn start_staggered(
        now: Instant,
        duration: Duration,
        curve: MotionCurve,
        max_delay: Duration,
    ) -> Self {
        Self {
            started_at: now,
            duration,
            curve,
            max_delay,
            finished: duration.is_zero() && max_delay.is_zero(),
        }
    }

    pub fn settled() -> Self {
        Self {
            started_at: Instant::now(),
            duration: Duration::ZERO,
            curve: MotionCurve::Linear,
            max_delay: Duration::ZERO,
            finished: true,
        }
    }

    /// 按可选延迟采样当前缓动值。返回 `(eased, is_still_running)`。
    pub fn sample(&self, now: Instant, delay: Duration, reduced_motion: bool) -> (f32, bool) {
        if reduced_motion || self.finished || self.duration.is_zero() {
            return (1.0, false);
        }
        let elapsed = now.saturating_duration_since(self.started_at);
        if elapsed < delay {
            return (0.0, true);
        }
        let active_elapsed = elapsed - delay;
        if active_elapsed >= self.duration {
            (1.0, false)
        } else {
            let t = active_elapsed.as_secs_f32() / self.duration.as_secs_f32();
            (self.curve.sample(t), true)
        }
    }

    /// 推进并检查整组动画是否仍在运行。
    pub fn advance(&mut self, now: Instant, reduced_motion: bool) -> bool {
        if reduced_motion || self.finished {
            self.finished = true;
            return false;
        }
        if now.saturating_duration_since(self.started_at) >= self.duration + self.max_delay {
            self.finished = true;
            false
        } else {
            true
        }
    }

    pub fn is_active(&self, now: Instant, reduced_motion: bool) -> bool {
        if reduced_motion || self.finished {
            return false;
        }
        now.saturating_duration_since(self.started_at) < self.duration + self.max_delay
    }
}

/// 标量平滑过渡（支持中断反向过渡，无突变闪烁）。
#[derive(Debug, Clone, Copy)]
pub struct ScalarTransition {
    from: f32,
    target: f32,
    started_at: Instant,
    duration: Duration,
    curve: MotionCurve,
    active: bool,
}

impl ScalarTransition {
    pub fn new(initial: f32) -> Self {
        Self {
            from: initial,
            target: initial,
            started_at: Instant::now(),
            duration: Duration::ZERO,
            curve: MotionCurve::Linear,
            active: false,
        }
    }

    pub fn target(&self) -> f32 {
        self.target
    }

    pub fn snap(&mut self, value: f32) {
        self.from = value;
        self.target = value;
        self.duration = Duration::ZERO;
        self.active = false;
    }

    pub fn set_target(
        &mut self,
        next: f32,
        duration: Duration,
        curve: MotionCurve,
        now: Instant,
        reduced_motion: bool,
    ) {
        if (self.target - next).abs() < 1e-4 && (!self.active || reduced_motion) {
            self.snap(next);
            return;
        }
        if reduced_motion || duration.is_zero() {
            self.snap(next);
            return;
        }
        let current = self.value(now, false);
        if (current - next).abs() < 1e-4 {
            self.snap(next);
            return;
        }
        self.from = current;
        self.target = next;
        self.started_at = now;
        self.duration = duration;
        self.curve = curve;
        self.active = true;
    }

    pub fn value(&self, now: Instant, reduced_motion: bool) -> f32 {
        if reduced_motion || !self.active || self.duration.is_zero() {
            return self.target;
        }
        let elapsed = now.saturating_duration_since(self.started_at);
        if elapsed >= self.duration {
            return self.target;
        }
        let t = elapsed.as_secs_f32() / self.duration.as_secs_f32();
        let eased = self.curve.sample(t);
        self.from + (self.target - self.from) * eased
    }

    pub fn advance(&mut self, now: Instant, reduced_motion: bool) -> bool {
        if reduced_motion || !self.active {
            self.from = self.target;
            self.active = false;
            return false;
        }
        if now.saturating_duration_since(self.started_at) >= self.duration {
            self.from = self.target;
            self.active = false;
            false
        } else {
            true
        }
    }

    pub fn is_active(&self, now: Instant, reduced_motion: bool) -> bool {
        if reduced_motion || !self.active {
            return false;
        }
        now.saturating_duration_since(self.started_at) < self.duration
    }
}

/// 延迟卸载与可中断进退场状态机（1:1 复刻原版 `MotionPresence` + Radix 抽屉／弹层过渡）。
#[derive(Debug, Clone)]
pub struct PresenceTransition<T> {
    enter_duration: Duration,
    enter_curve: MotionCurve,
    exit_duration: Duration,
    exit_curve: MotionCurve,
    state: PresenceInner<T>,
}

#[derive(Debug, Clone)]
enum PresenceInner<T> {
    Absent,
    Entering {
        value: T,
        from: f32,
        started_at: Instant,
        duration: Duration,
    },
    Present(T),
    Exiting {
        value: T,
        from: f32,
        started_at: Instant,
        duration: Duration,
    },
}

/// `PresenceTransition` 当前帧采样结果。
#[derive(Debug, Clone, Copy)]
pub struct PresenceFrame<'a, T> {
    pub value: &'a T,
    /// `0.0` 表示完全退出，`1.0` 表示完全呈现（使用 `MotionSettle` 时可能略大于 1.0）。
    pub progress: f32,
    pub entering: bool,
    pub exiting: bool,
}

impl<T> PresenceTransition<T> {
    pub fn new(
        enter_duration: Duration,
        enter_curve: MotionCurve,
        exit_duration: Duration,
        exit_curve: MotionCurve,
    ) -> Self {
        Self {
            enter_duration,
            enter_curve,
            exit_duration,
            exit_curve,
            state: PresenceInner::Absent,
        }
    }

    /// 当前是否处于逻辑打开状态（`Entering` 或 `Present`）。
    pub fn is_open(&self) -> bool {
        matches!(
            self.state,
            PresenceInner::Entering { .. } | PresenceInner::Present(_)
        )
    }

    /// 当前是否需要渲染（含正在退场的快照）。
    pub fn is_mounted(&self) -> bool {
        !matches!(self.state, PresenceInner::Absent)
    }

    pub fn value(&self) -> Option<&T> {
        match &self.state {
            PresenceInner::Absent => None,
            PresenceInner::Entering { value, .. }
            | PresenceInner::Present(value)
            | PresenceInner::Exiting { value, .. } => Some(value),
        }
    }

    pub fn value_mut(&mut self) -> Option<&mut T> {
        match &mut self.state {
            PresenceInner::Absent => None,
            PresenceInner::Entering { value, .. }
            | PresenceInner::Present(value)
            | PresenceInner::Exiting { value, .. } => Some(value),
        }
    }

    /// 仅在逻辑打开态返回可变引用（避免在退场阶段误修改已关闭的业务状态）。
    pub fn active_mut(&mut self) -> Option<&mut T> {
        match &mut self.state {
            PresenceInner::Entering { value, .. } | PresenceInner::Present(value) => Some(value),
            PresenceInner::Absent | PresenceInner::Exiting { .. } => None,
        }
    }

    /// 打开或更新内容；若当前正处于退场，直接从当前进度无缝反向弹回。
    pub fn open(&mut self, value: T, now: Instant, reduced_motion: bool) {
        if reduced_motion || self.enter_duration.is_zero() {
            self.state = PresenceInner::Present(value);
            return;
        }
        let current = self.raw_progress(now, false);
        match &self.state {
            PresenceInner::Present(_) => {
                self.state = PresenceInner::Present(value);
            }
            PresenceInner::Entering {
                from,
                started_at,
                duration,
                ..
            } => {
                self.state = PresenceInner::Entering {
                    value,
                    from: *from,
                    started_at: *started_at,
                    duration: *duration,
                };
            }
            PresenceInner::Absent | PresenceInner::Exiting { .. } => {
                let remaining_ratio = (1.0 - current).clamp(0.15, 1.0);
                let duration = self.enter_duration.mul_f32(remaining_ratio);
                self.state = PresenceInner::Entering {
                    value,
                    from: current,
                    started_at: now,
                    duration,
                };
            }
        }
    }

    /// 强制重新播放入场动画（例如连续切换不同模组详情或新 Toast 到达）。
    pub fn reopen(&mut self, value: T, now: Instant, reduced_motion: bool) {
        if reduced_motion || self.enter_duration.is_zero() {
            self.state = PresenceInner::Present(value);
            return;
        }
        self.state = PresenceInner::Entering {
            value,
            from: 0.0,
            started_at: now,
            duration: self.enter_duration,
        };
    }

    /// 关闭并保留当前内容播放退场动画；开启减少动态效果时立即卸载。
    pub fn close(&mut self, now: Instant, reduced_motion: bool) {
        if reduced_motion || self.exit_duration.is_zero() {
            self.state = PresenceInner::Absent;
            return;
        }
        let current = self.raw_progress(now, false);
        let prev = std::mem::replace(&mut self.state, PresenceInner::Absent);
        match prev {
            PresenceInner::Absent => {}
            PresenceInner::Exiting {
                value,
                from,
                started_at,
                duration,
            } => {
                self.state = PresenceInner::Exiting {
                    value,
                    from,
                    started_at,
                    duration,
                };
            }
            PresenceInner::Present(value) | PresenceInner::Entering { value, .. } => {
                let remaining_ratio = current.clamp(0.15, 1.0);
                let duration = self.exit_duration.mul_f32(remaining_ratio);
                self.state = PresenceInner::Exiting {
                    value,
                    from: current,
                    started_at: now,
                    duration,
                };
            }
        }
    }

    /// 以非动画方式直接设为打开状态（用于初始化默认可见元素）。
    pub fn snap_present(&mut self, value: T) {
        self.state = PresenceInner::Present(value);
    }

    /// 推进过渡并在完成时切换为稳态（释放已退场快照）。返回是否仍在动画中。
    pub fn advance(&mut self, now: Instant, reduced_motion: bool) -> bool {
        if reduced_motion {
            match std::mem::replace(&mut self.state, PresenceInner::Absent) {
                PresenceInner::Entering { value, .. } | PresenceInner::Present(value) => {
                    self.state = PresenceInner::Present(value);
                }
                PresenceInner::Absent | PresenceInner::Exiting { .. } => {
                    self.state = PresenceInner::Absent;
                }
            }
            return false;
        }
        match &self.state {
            PresenceInner::Absent | PresenceInner::Present(_) => false,
            PresenceInner::Entering {
                started_at,
                duration,
                ..
            } => {
                if now.saturating_duration_since(*started_at) >= *duration {
                    if let PresenceInner::Entering { value, .. } =
                        std::mem::replace(&mut self.state, PresenceInner::Absent)
                    {
                        self.state = PresenceInner::Present(value);
                    }
                    false
                } else {
                    true
                }
            }
            PresenceInner::Exiting {
                started_at,
                duration,
                ..
            } => {
                if now.saturating_duration_since(*started_at) >= *duration {
                    self.state = PresenceInner::Absent;
                    false
                } else {
                    true
                }
            }
        }
    }

    pub fn is_animating(&self, now: Instant, reduced_motion: bool) -> bool {
        if reduced_motion {
            return false;
        }
        match &self.state {
            PresenceInner::Absent | PresenceInner::Present(_) => false,
            PresenceInner::Entering {
                started_at,
                duration,
                ..
            }
            | PresenceInner::Exiting {
                started_at,
                duration,
                ..
            } => now.saturating_duration_since(*started_at) < *duration,
        }
    }

    pub fn sample(&self, now: Instant, reduced_motion: bool) -> Option<PresenceFrame<'_, T>> {
        match &self.state {
            PresenceInner::Absent => None,
            PresenceInner::Present(value) => Some(PresenceFrame {
                value,
                progress: 1.0,
                entering: false,
                exiting: false,
            }),
            PresenceInner::Entering {
                value,
                from,
                started_at,
                duration,
            } => {
                if reduced_motion || duration.is_zero() {
                    return Some(PresenceFrame {
                        value,
                        progress: 1.0,
                        entering: false,
                        exiting: false,
                    });
                }
                let t = (now.saturating_duration_since(*started_at).as_secs_f32()
                    / duration.as_secs_f32())
                .clamp(0.0, 1.0);
                let eased = self.enter_curve.sample(t);
                let progress = from + (1.0 - from) * eased;
                Some(PresenceFrame {
                    value,
                    progress,
                    entering: t < 1.0,
                    exiting: false,
                })
            }
            PresenceInner::Exiting {
                value,
                from,
                started_at,
                duration,
            } => {
                if reduced_motion || duration.is_zero() {
                    return None;
                }
                let t = (now.saturating_duration_since(*started_at).as_secs_f32()
                    / duration.as_secs_f32())
                .clamp(0.0, 1.0);
                if t >= 1.0 {
                    return None;
                }
                let eased = self.exit_curve.sample(t);
                let progress = (from * (1.0 - eased)).max(0.0);
                Some(PresenceFrame {
                    value,
                    progress,
                    entering: false,
                    exiting: true,
                })
            }
        }
    }

    fn raw_progress(&self, now: Instant, reduced_motion: bool) -> f32 {
        self.sample(now, reduced_motion)
            .map(|f| f.progress.clamp(0.0, 1.0))
            .unwrap_or(0.0)
    }
}

/// 模组列表同分类筛选／排序位移追踪器（1:1 复刻 `use-mod-list-motion.ts`）。
#[derive(Debug, Default)]
pub struct ModListFlipTracker {
    last_category: String,
    last_positions: HashMap<String, f32>,
    active_offsets: HashMap<String, (f32, Instant)>,
}

impl ModListFlipTracker {
    /// 提交新一批可见模组的 `(mod_name, estimated_top_px)`，并在同分类内生成 FLIP 位移补间。
    pub fn sync_positions(
        &mut self,
        category: &str,
        positions: Vec<(String, f32)>,
        now: Instant,
        reduced_motion: bool,
    ) {
        if reduced_motion {
            self.last_category = category.to_string();
            self.last_positions = positions.into_iter().collect();
            self.active_offsets.clear();
            return;
        }

        let same_category = self.last_category == category;
        let mut next_positions = HashMap::with_capacity(positions.len());
        let mut next_offsets = HashMap::new();

        for (name, top) in positions {
            if same_category && let Some(&old_top) = self.last_positions.get(&name) {
                let current_visual_top =
                    if let Some(&(prev_travel, started)) = self.active_offsets.get(&name) {
                        let t = (now.saturating_duration_since(started).as_secs_f32()
                            / MOTION_LIST_FLIP.as_secs_f32())
                        .clamp(0.0, 1.0);
                        let remain = prev_travel * (1.0 - MotionCurve::MotionOut.sample(t));
                        old_top + remain
                    } else {
                        old_top
                    };
                let delta = current_visual_top - top;
                if delta.abs() >= 1.0 {
                    let travel = delta.clamp(-LIST_FLIP_MAX_TRAVEL, LIST_FLIP_MAX_TRAVEL);
                    next_offsets.insert(name.clone(), (travel, now));
                }
            }
            next_positions.insert(name, top);
        }

        self.last_category = category.to_string();
        self.last_positions = next_positions;
        self.active_offsets = next_offsets;
    }

    pub fn clear_animations(&mut self) {
        self.active_offsets.clear();
    }

    /// 采样指定模组行的当前 `(translate_y_px, opacity)` 补间值。
    pub fn sample(&self, mod_name: &str, now: Instant, reduced_motion: bool) -> Option<(f32, f32)> {
        if reduced_motion {
            return None;
        }
        let &(travel, started) = self.active_offsets.get(mod_name)?;
        let elapsed = now.saturating_duration_since(started);
        if elapsed >= MOTION_LIST_FLIP {
            return None;
        }
        let t = elapsed.as_secs_f32() / MOTION_LIST_FLIP.as_secs_f32();
        let eased = MotionCurve::MotionOut.sample(t);
        let offset_y = travel * (1.0 - eased);
        let opacity = 0.72 + 0.28 * eased;
        Some((offset_y, clamp_opacity(opacity)))
    }

    pub fn is_active(&self, now: Instant, reduced_motion: bool) -> bool {
        if reduced_motion {
            return false;
        }
        self.active_offsets
            .values()
            .any(|(_, started)| now.saturating_duration_since(*started) < MOTION_LIST_FLIP)
    }

    pub fn advance(&mut self, now: Instant, reduced_motion: bool) -> bool {
        if reduced_motion {
            self.active_offsets.clear();
            return false;
        }
        self.active_offsets
            .retain(|_, (_, started)| now.saturating_duration_since(*started) < MOTION_LIST_FLIP);
        !self.active_offsets.is_empty()
    }
}

/// 顶栏／侧栏选中高亮滑块状态（对齐 `nav-selection-highlight.tsx` 的 `240ms --motion-out` 位移与宽度过渡）。
#[derive(Debug, Clone)]
pub struct NavHighlightState {
    active_key: Option<String>,
    x: ScalarTransition,
    y: ScalarTransition,
    w: ScalarTransition,
    h: ScalarTransition,
    initialized: bool,
}

impl Default for NavHighlightState {
    fn default() -> Self {
        Self::new()
    }
}

impl NavHighlightState {
    pub fn new() -> Self {
        Self {
            active_key: None,
            x: ScalarTransition::new(0.0),
            y: ScalarTransition::new(0.0),
            w: ScalarTransition::new(0.0),
            h: ScalarTransition::new(0.0),
            initialized: false,
        }
    }

    /// 更新当前选中项的目标矩形 `(x, y, w, h)`；首次出现立即吸附，切换目标时以 240ms 滑动。
    pub fn sync_target(
        &mut self,
        key: Option<&str>,
        rect: Option<(f32, f32, f32, f32)>,
        now: Instant,
        reduced_motion: bool,
    ) {
        let (Some(key), Some((tx, ty, tw, th))) = (key, rect) else {
            self.active_key = None;
            self.initialized = false;
            return;
        };

        let switched = self.active_key.as_deref() != Some(key);
        if !self.initialized || reduced_motion {
            self.x.snap(tx);
            self.y.snap(ty);
            self.w.snap(tw);
            self.h.snap(th);
            self.initialized = true;
            self.active_key = Some(key.to_string());
        } else if switched {
            self.x
                .set_target(tx, MOTION_NORMAL, MotionCurve::MotionOut, now, false);
            self.y
                .set_target(ty, MOTION_NORMAL, MotionCurve::MotionOut, now, false);
            self.w
                .set_target(tw, MOTION_NORMAL, MotionCurve::MotionOut, now, false);
            self.h
                .set_target(th, MOTION_NORMAL, MotionCurve::MotionOut, now, false);
            self.active_key = Some(key.to_string());
        } else if !self.is_active(now, false) {
            // 仅尺寸或滚动同步时直接对齐，不产生多余动画
            self.x.snap(tx);
            self.y.snap(ty);
            self.w.snap(tw);
            self.h.snap(th);
        }
    }

    pub fn sample(&self, now: Instant, reduced_motion: bool) -> Option<(f32, f32, f32, f32)> {
        if !self.initialized {
            return None;
        }
        Some((
            self.x.value(now, reduced_motion),
            self.y.value(now, reduced_motion),
            self.w.value(now, reduced_motion),
            self.h.value(now, reduced_motion),
        ))
    }

    pub fn advance(&mut self, now: Instant, reduced_motion: bool) -> bool {
        let a = self.x.advance(now, reduced_motion);
        let b = self.y.advance(now, reduced_motion);
        let c = self.w.advance(now, reduced_motion);
        let d = self.h.advance(now, reduced_motion);
        a || b || c || d
    }

    pub fn is_active(&self, now: Instant, reduced_motion: bool) -> bool {
        self.x.is_active(now, reduced_motion)
            || self.y.is_active(now, reduced_motion)
            || self.w.is_active(now, reduced_motion)
            || self.h.is_active(now, reduced_motion)
    }
}

/// 单个交互控件的瞬态动画采样结果（所有通道均在静止后自动落定，零空转开销）。
#[derive(Debug, Clone, Copy, Default)]
pub struct InteractionSample {
    /// 短促悬停过渡（默认 `140ms ease-out`，用于颜色／阴影／复选框渐显）。
    pub hover_fast: f32,
    /// 标准悬停过渡（默认 `240ms --motion-out`，用于侧栏文字右移、模组行底色、包图标上浮）。
    pub hover_normal: f32,
    /// 按压反馈进度（按下 `70ms ease-out -> 1.0`，松开 `140ms ease-out -> 0.0`）。
    pub press: f32,
}

impl InteractionSample {
    /// 按原版 `scale: 0.975` 计算按下时的图标缩放比例（减少动态效果时固定为 `1.0`）。
    #[inline]
    pub fn press_scale(self, reduced_motion: bool) -> f32 {
        if reduced_motion {
            1.0
        } else {
            1.0 - 0.025 * self.press.clamp(0.0, 1.0)
        }
    }

    /// 计算按下时按钮内缩视觉边距（约 `0.0..=1.1px`，不改变外层布局占位，零连锁抖动）。
    #[inline]
    pub fn press_inset(self, reduced_motion: bool) -> f32 {
        if reduced_motion {
            0.0
        } else {
            1.1 * self.press.clamp(0.0, 1.0)
        }
    }
}

#[derive(Debug, Clone)]
struct InteractionSlot {
    hovered: bool,
    pressed: bool,
    hover_fast: ScalarTransition,
    hover_normal: ScalarTransition,
    press: ScalarTransition,
}

impl InteractionSlot {
    fn new() -> Self {
        Self {
            hovered: false,
            pressed: false,
            hover_fast: ScalarTransition::new(0.0),
            hover_normal: ScalarTransition::new(0.0),
            press: ScalarTransition::new(0.0),
        }
    }

    fn is_idle_zero(&self, now: Instant, reduced_motion: bool) -> bool {
        !self.hovered
            && !self.pressed
            && !self.hover_fast.is_active(now, reduced_motion)
            && !self.hover_normal.is_active(now, reduced_motion)
            && !self.press.is_active(now, reduced_motion)
            && self.hover_fast.target().abs() < 1e-4
            && self.hover_normal.target().abs() < 1e-4
            && self.press.target().abs() < 1e-4
    }
}

/// 全站按钮／侧栏／模组行／卡片／输入框统一交互动效仓库（按需启动、落定即清、闲时零开销）。
#[derive(Debug, Default)]
pub struct InteractionMotionBank {
    slots: HashMap<String, InteractionSlot>,
}

impl InteractionMotionBank {
    /// 设置元素的悬停状态，使用原版标准三通道曲线（`140ms ease-out` / `240ms --motion-out` / `240ms --motion-settle`）。
    pub fn set_hover(
        &mut self,
        key: impl Into<String>,
        hovered: bool,
        now: Instant,
        reduced_motion: bool,
    ) {
        self.set_hover_custom(
            key,
            hovered,
            MOTION_FAST,
            MotionCurve::EaseOut,
            MOTION_NORMAL,
            MotionCurve::MotionOut,
            now,
            reduced_motion,
        );
    }

    /// 设置元素的悬停状态并指定自定义时长与曲线（例如 GameBanana 卡片 `160ms ease`、截图 `180ms ease`）。
    #[allow(clippy::too_many_arguments)]
    pub fn set_hover_custom(
        &mut self,
        key: impl Into<String>,
        hovered: bool,
        fast_dur: Duration,
        fast_curve: MotionCurve,
        normal_dur: Duration,
        normal_curve: MotionCurve,
        now: Instant,
        reduced_motion: bool,
    ) {
        let key = key.into();
        if !hovered && !self.slots.contains_key(&key) {
            return;
        }
        let slot = self.slots.entry(key).or_insert_with(InteractionSlot::new);
        if slot.hovered == hovered {
            return;
        }
        slot.hovered = hovered;
        let target = if hovered { 1.0 } else { 0.0 };
        slot.hover_fast
            .set_target(target, fast_dur, fast_curve, now, reduced_motion);
        slot.hover_normal
            .set_target(target, normal_dur, normal_curve, now, reduced_motion);
    }

    /// 设置元素按压状态（按下 `70ms ease-out`，松开 `140ms ease-out` 柔和弹回）。
    pub fn set_press(
        &mut self,
        key: impl Into<String>,
        pressed: bool,
        now: Instant,
        reduced_motion: bool,
    ) {
        let key = key.into();
        if !pressed && !self.slots.contains_key(&key) {
            return;
        }
        let slot = self.slots.entry(key).or_insert_with(InteractionSlot::new);
        if slot.pressed == pressed {
            return;
        }
        slot.pressed = pressed;
        let (target, dur) = if pressed {
            (1.0, MOTION_PRESS)
        } else {
            (0.0, MOTION_FAST)
        };
        slot.press
            .set_target(target, dur, MotionCurve::EaseOut, now, reduced_motion);
    }

    /// 窗口级鼠标抬起兜底，释放所有仍处于按下态的按钮（防止拖出元素后松手卡住）。
    pub fn release_all_press(&mut self, now: Instant, reduced_motion: bool) -> bool {
        let mut changed = false;
        for slot in self.slots.values_mut() {
            if slot.pressed {
                slot.pressed = false;
                slot.press
                    .set_target(0.0, MOTION_FAST, MotionCurve::EaseOut, now, reduced_motion);
                changed = true;
            }
        }
        changed
    }

    /// 设置输入框聚焦高亮状态（`140ms ease-out` 过渡边框高亮，复用 `hover_fast` 通道）。
    pub fn set_focus(
        &mut self,
        key: impl Into<String>,
        focused: bool,
        now: Instant,
        reduced_motion: bool,
    ) {
        let key = key.into();
        if !focused && !self.slots.contains_key(&key) {
            return;
        }
        let slot = self.slots.entry(key).or_insert_with(InteractionSlot::new);
        if slot.hovered == focused {
            return;
        }
        slot.hovered = focused;
        let target = if focused { 1.0 } else { 0.0 };
        slot.hover_fast.set_target(
            target,
            MOTION_FAST,
            MotionCurve::EaseOut,
            now,
            reduced_motion,
        );
    }

    /// 采样指定元素的交互动画进度（未命中时零分配返回全 0）。
    pub fn sample(&self, key: &str, now: Instant, reduced_motion: bool) -> InteractionSample {
        let Some(slot) = self.slots.get(key) else {
            return InteractionSample::default();
        };
        InteractionSample {
            hover_fast: slot.hover_fast.value(now, reduced_motion).clamp(0.0, 1.0),
            hover_normal: slot.hover_normal.value(now, reduced_motion).clamp(0.0, 1.0),
            press: slot.press.value(now, reduced_motion).clamp(0.0, 1.0),
        }
    }

    /// 推进所有活跃交互过渡，并自动清理已归零的闲置槽位。
    pub fn advance(&mut self, now: Instant, reduced_motion: bool) -> bool {
        let mut active = false;
        self.slots.retain(|_, slot| {
            let mut running = false;
            running |= slot.hover_fast.advance(now, reduced_motion);
            running |= slot.hover_normal.advance(now, reduced_motion);
            running |= slot.press.advance(now, reduced_motion);
            if running {
                active = true;
                true
            } else {
                !slot.is_idle_zero(now, reduced_motion)
            }
        });
        active
    }

    pub fn is_active(&self, now: Instant, reduced_motion: bool) -> bool {
        self.slots.values().any(|slot| {
            slot.hover_fast.is_active(now, reduced_motion)
                || slot.hover_normal.is_active(now, reduced_motion)
                || slot.press.is_active(now, reduced_motion)
        })
    }
}

/// 模组安装／失效状态标签枚举（用于 `.mod-status` 变更时的 240ms 淡入与 140ms 色彩平滑过渡）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModStatusKind {
    Uninstalled,
    Installed,
    Invalid,
}

impl ModStatusKind {
    pub const fn from_flags(installed: bool, invalid: bool) -> Self {
        if invalid {
            Self::Invalid
        } else if installed {
            Self::Installed
        } else {
            Self::Uninstalled
        }
    }
}

/// 追踪每个模组的状态变化并播放原版 `.mod-status` 淡入与颜色平滑过渡。
#[derive(Debug, Default)]
pub struct ModStatusTransitionTracker {
    last_states: HashMap<String, ModStatusKind>,
    active_fades: HashMap<String, (ModStatusKind, Instant)>,
}

impl ModStatusTransitionTracker {
    pub fn sync_mods(
        &mut self,
        mods: impl IntoIterator<Item = (String, ModStatusKind)>,
        now: Instant,
        reduced_motion: bool,
    ) {
        let mut next_states = HashMap::new();
        for (name, kind) in mods {
            if !reduced_motion
                && let Some(&prev) = self.last_states.get(&name)
                && prev != kind
            {
                self.active_fades.insert(name.clone(), (prev, now));
            }
            next_states.insert(name, kind);
        }
        self.last_states = next_states;
        if reduced_motion {
            self.active_fades.clear();
        }
    }

    /// 采样指定模组的状态过渡：返回 `(previous_kind, color_t_140ms, fade_alpha_240ms)`。
    pub fn sample(
        &self,
        mod_name: &str,
        now: Instant,
        reduced_motion: bool,
    ) -> Option<(ModStatusKind, f32, f32)> {
        if reduced_motion {
            return None;
        }
        let &(prev_kind, started) = self.active_fades.get(mod_name)?;
        let elapsed = now.saturating_duration_since(started);
        if elapsed >= MOTION_NORMAL {
            return None;
        }
        let color_t =
            MotionCurve::EaseOut.sample(elapsed.as_secs_f32() / MOTION_FAST.as_secs_f32());
        let fade_t =
            MotionCurve::EaseOut.sample(elapsed.as_secs_f32() / MOTION_NORMAL.as_secs_f32());
        let alpha = clamp_opacity(0.25 + 0.75 * fade_t);
        Some((prev_kind, color_t.clamp(0.0, 1.0), alpha))
    }

    pub fn advance(&mut self, now: Instant, reduced_motion: bool) -> bool {
        if reduced_motion {
            self.active_fades.clear();
            return false;
        }
        self.active_fades
            .retain(|_, (_, started)| now.saturating_duration_since(*started) < MOTION_NORMAL);
        !self.active_fades.is_empty()
    }

    pub fn is_active(&self, now: Instant, reduced_motion: bool) -> bool {
        if reduced_motion {
            return false;
        }
        self.active_fades
            .values()
            .any(|(_, started)| now.saturating_duration_since(*started) < MOTION_NORMAL)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn motion_curves_respect_endpoints_and_settle_overshoot() {
        assert_eq!(MotionCurve::MotionOut.sample(0.0), 0.0);
        assert_eq!(MotionCurve::MotionOut.sample(1.0), 1.0);
        let mid_out = MotionCurve::MotionOut.sample(0.35);
        assert!(mid_out > 0.75 && mid_out < 1.0, "mid_out={mid_out}");

        for curve in [MotionCurve::MotionOut, MotionCurve::MotionSettle] {
            assert!((0.5..0.7).contains(&curve.sample(0.25)));
            assert!(curve.sample(0.5) < 0.95);
        }

        let peak_settle = (1..100)
            .map(|i| MotionCurve::MotionSettle.sample(i as f32 / 100.0))
            .fold(0.0_f32, f32::max);
        assert!(
            peak_settle > 1.005 && peak_settle < 1.02,
            "peak_settle={peak_settle}"
        );
    }

    #[test]
    fn scalar_and_nav_highlight_transitions_respect_reduced_motion() {
        let t0 = Instant::now();
        let mut s = ScalarTransition::new(0.0);
        s.set_target(1.0, MOTION_NORMAL, MotionCurve::MotionOut, t0, false);
        assert!(s.is_active(t0 + Duration::from_millis(60), false));
        let mid = s.value(t0 + Duration::from_millis(60), false);
        assert!(mid > 0.3 && mid < 1.0, "mid={mid}");

        // 减少动态效果时立刻落定目标值且不保持活跃
        assert!(!s.advance(t0 + Duration::from_millis(60), true));
        assert_eq!(s.value(t0 + Duration::from_millis(60), true), 1.0);

        // NavHighlightState 首次直接吸附，切换目标才滑动
        let mut nav = NavHighlightState::new();
        nav.sync_target(Some("mods"), Some((0.0, 0.0, 100.0, 40.0)), t0, false);
        assert!(!nav.is_active(t0, false));
        nav.sync_target(
            Some("settings"),
            Some((200.0, 0.0, 90.0, 40.0)),
            t0 + Duration::from_millis(10),
            false,
        );
        assert!(nav.is_active(t0 + Duration::from_millis(50), false));
        let (x, _, w, _) = nav.sample(t0 + Duration::from_millis(50), false).unwrap();
        assert!(x > 0.0 && x < 200.0, "x={x}");
        assert!(w < 100.0 && w > 90.0, "w={w}");
    }

    #[test]
    fn presence_transition_supports_exit_and_interrupted_reopen() {
        let t0 = Instant::now();
        let mut p = PresenceTransition::new(
            Duration::from_millis(200),
            MotionCurve::MotionOut,
            Duration::from_millis(160),
            MotionCurve::EaseIn,
        );

        p.open("panel", t0, false);
        assert!(p.is_open());
        let f_mid = p.sample(t0 + Duration::from_millis(100), false).unwrap();
        assert!(f_mid.entering && f_mid.progress > 0.5 && f_mid.progress < 1.0);

        // 进场完成转为稳态
        assert!(!p.advance(t0 + Duration::from_millis(210), false));
        let f_done = p.sample(t0 + Duration::from_millis(210), false).unwrap();
        assert!(!f_done.entering && !f_done.exiting && (f_done.progress - 1.0).abs() < 1e-4);

        // 退场期间保留快照
        let t_close = t0 + Duration::from_millis(250);
        p.close(t_close, false);
        assert!(!p.is_open());
        assert!(p.is_mounted());
        let f_exit = p
            .sample(t_close + Duration::from_millis(80), false)
            .unwrap();
        assert!(f_exit.exiting && f_exit.progress > 0.0 && f_exit.progress < 1.0);
        let exit_progress = f_exit.progress;

        // 退场中途重新打开应从当前进度无缝反向弹回，而不是归零闪烁
        let t_reopen = t_close + Duration::from_millis(80);
        p.open("panel", t_reopen, false);
        let f_reopen = p.sample(t_reopen, false).unwrap();
        assert!(f_reopen.entering);
        assert!((f_reopen.progress - exit_progress).abs() < 0.02);

        // 开启减少动态效果时关闭应立即卸载
        p.close(t_reopen + Duration::from_millis(10), true);
        assert!(!p.is_mounted());
    }

    #[test]
    fn mod_list_flip_clamps_travel_and_resets_across_categories() {
        let t0 = Instant::now();
        let mut flip = ModListFlipTracker::default();

        flip.sync_positions(
            "娜娜莉",
            vec![("a".into(), 0.0), ("b".into(), 120.0)],
            t0,
            false,
        );
        // 同分类内 b 从 120 上移至 20，位移差 +100 应被限幅到 +32px
        let t1 = t0 + Duration::from_millis(20);
        flip.sync_positions("娜娜莉", vec![("b".into(), 20.0)], t1, false);
        let (dy, op) = flip.sample("b", t1, false).expect("b should animate");
        assert!((dy - 32.0).abs() < 0.01);
        assert!((op - 0.72).abs() < 0.01);

        // 动画结束后自动清理
        assert!(!flip.advance(t1 + MOTION_LIST_FLIP + Duration::from_millis(1), false));
        assert!(flip.sample("b", t1 + MOTION_LIST_FLIP, false).is_none());

        // 跨分类切换不应触发 FLIP
        let t2 = t1 + Duration::from_millis(400);
        flip.sync_positions("薄荷", vec![("b".into(), 200.0)], t2, false);
        assert!(flip.sample("b", t2, false).is_none());
    }

    #[test]
    fn stagger_delay_matches_original_css_nth_child_rules() {
        assert_eq!(stagger_delay(0), Some(Duration::from_millis(0)));
        assert_eq!(stagger_delay(1), Some(Duration::from_millis(24)));
        assert_eq!(stagger_delay(2), Some(Duration::from_millis(48)));
        assert_eq!(stagger_delay(3), Some(Duration::from_millis(72)));
        assert_eq!(stagger_delay(5), Some(Duration::from_millis(72)));
        assert_eq!(stagger_delay(6), None);
    }

    #[test]
    fn interaction_bank_transitions_and_prunes_idle_slots() {
        let t0 = Instant::now();
        let mut bank = InteractionMotionBank::default();

        bank.set_hover("btn-a", true, t0, false);
        bank.set_press("btn-a", true, t0, false);
        assert!(bank.is_active(t0 + Duration::from_millis(35), false));
        let mid = bank.sample("btn-a", t0 + Duration::from_millis(35), false);
        assert!(mid.hover_fast > 0.1 && mid.hover_fast < 1.0);
        assert!(mid.press > 0.3 && mid.press <= 1.0);
        assert!(mid.press_scale(false) < 1.0 && mid.press_scale(false) >= 0.975);
        assert_eq!(mid.press_scale(true), 1.0);

        let t1 = t0 + Duration::from_millis(300);
        assert!(!bank.advance(t1, false));
        // 离开并释放按压后，等待过渡完成应自动清理槽位
        bank.set_hover("btn-a", false, t1, false);
        bank.release_all_press(t1, false);
        assert!(bank.is_active(t1 + Duration::from_millis(50), false));
        let t2 = t1 + Duration::from_millis(300);
        assert!(!bank.advance(t2, false));
        assert!(bank.slots.is_empty());
    }

    #[test]
    fn mod_status_tracker_triggers_only_on_status_change() {
        let t0 = Instant::now();
        let mut tracker = ModStatusTransitionTracker::default();
        tracker.sync_mods(vec![("m1".into(), ModStatusKind::Uninstalled)], t0, false);
        assert!(tracker.sample("m1", t0, false).is_none());

        let t1 = t0 + Duration::from_millis(50);
        tracker.sync_mods(vec![("m1".into(), ModStatusKind::Installed)], t1, false);
        let (prev, color_t, alpha) = tracker
            .sample("m1", t1 + Duration::from_millis(70), false)
            .expect("status change should animate");
        assert_eq!(prev, ModStatusKind::Uninstalled);
        assert!(color_t > 0.3 && color_t < 1.0);
        assert!(alpha > 0.4 && alpha < 1.0);

        assert!(!tracker.advance(t1 + MOTION_NORMAL + Duration::from_millis(1), false));
        assert!(tracker.sample("m1", t1 + MOTION_NORMAL, false).is_none());
    }
}
