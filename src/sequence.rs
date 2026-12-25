//! Batch action sequences executed sequentially via [`Device::play`].

use std::time::{Duration, Instant};

use crate::error::MsdkResult;
use crate::keys::Vk;
use crate::Device;

/// Single macro action mapping directly to a [`Device`] method.
#[derive(Debug, Clone)]
pub enum Action {
    /// Press a key `n` times (`M_KeyPress2`).
    KeyPress {
        /// Target virtual key.
        vk: Vk,
        /// Repeat count.
        n: u32,
    },
    /// Press and hold a key (`M_KeyDown2`).
    KeyDown(Vk),
    /// Release a key (`M_KeyUp2`).
    KeyUp(Vk),
    /// Press left mouse button.
    LeftDown,
    /// Release left mouse button.
    LeftUp,
    /// Click left mouse button `n` times.
    LeftClick(u32),
    /// Press right mouse button.
    RightDown,
    /// Release right mouse button.
    RightUp,
    /// Click right mouse button `n` times.
    RightClick(u32),
    /// Press middle mouse button.
    MiddleDown,
    /// Release middle mouse button.
    MiddleUp,
    /// Click middle mouse button `n` times.
    MiddleClick(u32),
    /// Double-click left mouse button `n` times.
    LeftDoubleClick(u32),
    /// Relative mouse movement (`M_MoveR`).
    MoveR {
        /// Horizontal delta.
        dx: i32,
        /// Vertical delta.
        dy: i32,
    },
    /// Absolute mouse movement (`M_MoveTo3_D`).
    MoveTo3 {
        /// Target X coordinate.
        x: i32,
        /// Target Y coordinate.
        y: i32,
    },
    /// Scroll wheel delta (positive up, negative down).
    Wheel(i32),
    /// Type an ASCII string (CapsLock-aware).
    TypeAscii(String),
    /// Sleep for `ms` milliseconds (negative treated as 0).
    DelayMs(i32),
    /// Sleep for a random duration in `[min, max]` milliseconds.
    DelayRand {
        /// Minimum milliseconds.
        min: i32,
        /// Maximum milliseconds.
        max: i32,
    },
}

/// Immutable compiled list of [`Action`] items.
#[derive(Debug, Clone, Default)]
pub struct Sequence {
    name: String,
    actions: Vec<Action>,
}
impl Sequence {
    /// Optional sequence name.
    pub fn name(&self) -> &str {
        &self.name
    }
    /// Number of actions.
    pub fn len(&self) -> usize {
        self.actions.len()
    }
    /// Returns `true` when empty.
    pub fn is_empty(&self) -> bool {
        self.actions.is_empty()
    }
    /// Read-only slice of actions.
    pub fn actions(&self) -> &[Action] {
        &self.actions
    }
}

/// Reusable incremental builder for [`Sequence`].
#[derive(Debug, Clone, Default)]
pub struct SequenceBuilder {
    name: String,
    actions: Vec<Action>,
}

macro_rules! builder_push {
    ($fn_name:ident($($arg:ident: $ty:ty),*) => $expr:expr) => {
        #[doc = "Appends an action to the sequence."]
        pub fn $fn_name(&mut self, $($arg: $ty),*) -> &mut Self { self.actions.push($expr); self }
    };
}

impl SequenceBuilder {
    /// Creates an empty builder.
    pub fn new() -> Self {
        Self::default()
    }
    /// Sets the sequence name.
    pub fn with_name(&mut self, name: impl Into<String>) -> &mut Self {
        self.name = name.into();
        self
    }
    builder_push!(key_press(vk: Vk, n: u32) => Action::KeyPress { vk, n });
    builder_push!(key_down(vk: Vk) => Action::KeyDown(vk));
    builder_push!(key_up(vk: Vk) => Action::KeyUp(vk));
    builder_push!(left_click(n: u32) => Action::LeftClick(n));
    builder_push!(left_double_click(n: u32) => Action::LeftDoubleClick(n));
    builder_push!(right_click(n: u32) => Action::RightClick(n));
    builder_push!(middle_click(n: u32) => Action::MiddleClick(n));
    builder_push!(left_down() => Action::LeftDown);
    builder_push!(left_up() => Action::LeftUp);
    builder_push!(right_down() => Action::RightDown);
    builder_push!(right_up() => Action::RightUp);
    builder_push!(middle_down() => Action::MiddleDown);
    builder_push!(middle_up() => Action::MiddleUp);
    builder_push!(move_r(dx: i32, dy: i32) => Action::MoveR { dx, dy });
    builder_push!(move_to3(x: i32, y: i32) => Action::MoveTo3 { x, y });
    builder_push!(wheel(delta: i32) => Action::Wheel(delta));
    builder_push!(delay_ms(ms: i32) => Action::DelayMs(ms));
    builder_push!(delay_rand(min: i32, max: i32) => Action::DelayRand { min, max });
    /// Appends an ASCII typing action.
    pub fn type_ascii(&mut self, s: impl Into<String>) -> &mut Self {
        self.actions.push(Action::TypeAscii(s.into()));
        self
    }
    /// Clones accumulated actions into an immutable [`Sequence`].
    pub fn build(&mut self) -> Sequence {
        Sequence {
            name: self.name.clone(),
            actions: self.actions.clone(),
        }
    }
}

/// Summary of a [`Device::play`] execution.
#[derive(Debug, Clone)]
pub struct SequenceReport {
    /// Sequence name.
    pub sequence_name: String,
    /// Total action count.
    pub actions: u32,
    /// Number of actions completed before stopping.
    pub succeeded: u32,
    /// Zero-based index of the first failing action, or `None` if all succeeded.
    pub failed_at: Option<u32>,
    /// Total elapsed time.
    pub elapsed: Duration,
}

impl Device {
    /// Executes all actions in `seq` sequentially, stopping at the first error.
    pub fn play(&self, seq: &Sequence) -> MsdkResult<SequenceReport> {
        let (started, actions) = (Instant::now(), seq.actions());
        let failed_at = actions
            .iter()
            .position(|a| self.exec_action(a).is_err())
            .map(|i| i as u32);
        let succeeded = failed_at.unwrap_or(actions.len() as u32);
        Ok(SequenceReport {
            sequence_name: seq.name().to_owned(),
            actions: actions.len() as u32,
            succeeded,
            failed_at,
            elapsed: started.elapsed(),
        })
    }

    fn exec_action(&self, a: &Action) -> MsdkResult<()> {
        match a {
            Action::KeyPress { vk, n } => self.key_press(*vk, *n),
            Action::KeyDown(vk) => self.key_down(*vk),
            Action::KeyUp(vk) => self.key_up(*vk),
            Action::LeftDown => self.left_down(),
            Action::LeftUp => self.left_up(),
            Action::LeftClick(n) => self.left_click(*n),
            Action::RightDown => self.right_down(),
            Action::RightUp => self.right_up(),
            Action::RightClick(n) => self.right_click(*n),
            Action::MiddleDown => self.middle_down(),
            Action::MiddleUp => self.middle_up(),
            Action::MiddleClick(n) => self.middle_click(*n),
            Action::LeftDoubleClick(n) => self.left_double_click(*n),
            Action::MoveR { dx, dy } => self.move_r(*dx, *dy),
            Action::MoveTo3 { x, y } => self.move_to3_d(*x, *y),
            Action::Wheel(d) => self.mouse_wheel(*d),
            Action::TypeAscii(s) => self.key_input_string_ascii(s),
            Action::DelayMs(ms) => self.delay(*ms),
            Action::DelayRand { min, max } => self.delay_random(*min, *max),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keys::Key;

    #[test]
    fn builder_and_play() {
        let mut b = SequenceBuilder::new();
        b.with_name("s")
            .key_press(Vk::from(Key::A), 1)
            .left_click(1)
            .delay_ms(0);
        assert_eq!((b.build().len(), Sequence::default().is_empty()), (3, true));
        #[cfg(feature = "mock")]
        {
            let dev = Device::from_transport(
                std::sync::Arc::new(crate::mock::MockTransport::new()),
                crate::OpenOptions::default(),
            )
            .unwrap();
            let r = dev.play(&b.build()).unwrap();
            assert_eq!((r.actions, r.succeeded, r.failed_at), (3, 3, None));
        }
    }
}
