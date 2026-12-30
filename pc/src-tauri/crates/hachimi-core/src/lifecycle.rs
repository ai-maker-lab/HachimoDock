//! Pure lifecycle rules, with no desktop shell or hardware dependencies.
#[derive(Default, Debug, Clone, Copy)]
pub struct Activity {
    pub unsaved: bool,
    pub transfer: bool,
    pub recording: bool,
    pub playback: bool,
    pub updating: bool,
}
impl Activity {
    pub fn can_interrupt(self) -> bool {
        !(self.unsaved || self.transfer || self.recording || self.playback || self.updating)
    }
}
#[derive(Default, Debug, Clone, Copy)]
pub struct Shell {
    pub hidden: bool,
    pub tray: bool,
    pub device_needs_ui: bool,
    pub activity: Activity,
}
impl Shell {
    pub fn releasable(self) -> bool {
        self.hidden && self.tray && !self.device_needs_ui && self.activity.can_interrupt()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn never_drop_a_live_or_unrecoverable_view() {
        let idle = Shell {
            hidden: true,
            tray: true,
            ..Default::default()
        };
        assert!(idle.releasable());
        assert!(!Shell {
            hidden: false,
            ..idle
        }
        .releasable());
        assert!(!Shell {
            tray: false,
            ..idle
        }
        .releasable());
        assert!(!Shell {
            device_needs_ui: true,
            ..idle
        }
        .releasable());
        for activity in [
            Activity {
                unsaved: true,
                ..Default::default()
            },
            Activity {
                transfer: true,
                ..Default::default()
            },
            Activity {
                recording: true,
                ..Default::default()
            },
            Activity {
                playback: true,
                ..Default::default()
            },
            Activity {
                updating: true,
                ..Default::default()
            },
        ] {
            assert!(!Shell { activity, ..idle }.releasable());
        }
    }
}
