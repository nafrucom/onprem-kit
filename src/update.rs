//! Switching versions, and going back when the new one is not healthy.

use std::sync::Arc;

use crate::Result;
use crate::layout::{Layout, Pending, remove_file};
use crate::messages::{Msg, Ui};

/// What the update needs from the machine; systemd in production, a fake in tests.
pub(crate) trait Host {
    fn stop(&self) -> Result<()>;
    /// Writes the units of the version `current` points to.
    fn units(&self) -> Result<()>;
    fn start(&self) -> Result<()>;
    fn wait_healthy(&self) -> Result<()>;

    /// Brings up the version `current` points to and waits until it is healthy.
    fn bring_up(&self) -> Result<()> {
        self.units()?;
        self.start()?;
        self.wait_healthy()
    }
}

/// Moves from the running version to `to`, whose release is already unpacked.
pub(crate) fn apply(layout: &Layout, host: &dyn Host, ui: &Ui, from: &str, to: &str) -> Result<()> {
    hold_signals();
    let pending = Pending {
        from: from.into(),
        to: to.into(),
        back: false,
    };
    layout.set_pending(&pending)?;
    match go_forward(layout, host, ui, to) {
        Ok(()) => finish(layout, ui, &pending),
        Err(e) => {
            ui.error(&e);
            roll_back(layout, host, ui, pending)
        }
    }
}

/// Settles an update that lost power half way: the new version stays when it is healthy.
pub(crate) fn recover(layout: &Layout, host: &dyn Host, ui: &Ui) -> Result<()> {
    let Some(pending) = layout.pending() else {
        // Either there is none, or it cannot be read and says nothing.
        return remove_file(&layout.pending);
    };
    hold_signals();
    ui.say(&Msg::Interrupted {
        from: pending.from.clone(),
        to: pending.to.clone(),
    });

    let may_stay = !pending.back && layout.version().as_deref() == Some(&pending.to);
    if may_stay && host.bring_up().is_ok() {
        return finish(layout, ui, &pending);
    }
    match roll_back(layout, host, ui, pending) {
        // Back on a working version, so the update that was asked for can go ahead.
        Err(Msg::RolledBack(_)) => Ok(()),
        other => other,
    }
}

fn go_forward(layout: &Layout, host: &dyn Host, ui: &Ui, to: &str) -> Result<()> {
    ui.say(&Msg::Stopping);
    host.stop()?;
    ui.say(&Msg::Snapshot);
    layout.take_snapshot()?;
    ui.say(&Msg::Switching(to.into()));
    layout.switch(to)?;
    ui.say(&Msg::Starting);
    host.bring_up()
}

fn finish(layout: &Layout, ui: &Ui, pending: &Pending) -> Result<()> {
    // First: from here on the new version owns the data and must never be rolled back.
    remove_file(&layout.pending)?;
    layout.drop_snapshot()?;
    layout.drop_old_releases([&pending.from, &pending.to]);
    ui.say(&Msg::Updated {
        from: pending.from.clone(),
        to: pending.to.clone(),
    });
    Ok(())
}

/// Goes back and reports it. Always an error, because the update did not happen:
/// either [`Msg::RolledBack`] or [`Msg::RollbackFailed`].
fn roll_back(layout: &Layout, host: &dyn Host, ui: &Ui, pending: Pending) -> Result<()> {
    let from = pending.from.clone();
    ui.say(&Msg::RollingBack(from.clone()));
    match go_back(layout, host, ui, pending) {
        Ok(()) => Err(Msg::RolledBack(from)),
        Err(e) => {
            ui.error(&e);
            Err(Msg::RollbackFailed {
                app: layout.app.clone(),
                state: layout.state.display().to_string(),
            })
        }
    }
}

fn go_back(layout: &Layout, host: &dyn Host, ui: &Ui, mut pending: Pending) -> Result<()> {
    let new_version_ran = pending.back || layout.version().as_deref() == Some(&pending.to);
    if new_version_ran {
        pending.back = true;
        layout.set_pending(&pending)?;
        host.stop()?;
        // Before the data: a reboot in between must not start the failed version on it.
        layout.switch(&pending.from)?;
        if layout.restore_snapshot()? {
            ui.say(&Msg::FailedDataKept(layout.failed.display().to_string()));
        }
    } else {
        // The live data is the good copy.
        layout.drop_snapshot()?;
    }
    host.bring_up()?;
    remove_file(&layout.pending)
}

/// From the first change on, a dropped SSH connection or Ctrl+C must not leave the services stopped.
/// Stopping half way is what a power cut does, and `recover` is for that.
fn hold_signals() {
    use signal_hook::consts::{SIGHUP, SIGINT, SIGTERM};
    for signal in [SIGHUP, SIGINT, SIGTERM] {
        // A handler that only sets a flag nobody reads: the signal is received and has no effect.
        let _ = signal_hook::flag::register(signal, Arc::default());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::fs;

    /// Runs "versions" that write to the data directory when started, like a migration would.
    struct Fake<'a> {
        layout: &'a Layout,
        fail: &'static str,
        calls: RefCell<Vec<String>>,
    }

    impl Fake<'_> {
        /// `fail` is "<step>@<version>".
        fn step(&self, name: &str) -> Result<()> {
            let step = format!("{name}@{}", self.layout.version().unwrap());
            self.calls.borrow_mut().push(step.clone());
            if step == self.fail {
                Err(Msg::ServiceDown(step))
            } else {
                Ok(())
            }
        }
    }

    impl Host for Fake<'_> {
        fn stop(&self) -> Result<()> {
            self.step("stop")
        }
        fn units(&self) -> Result<()> {
            self.step("units")
        }
        fn start(&self) -> Result<()> {
            fs::write(self.layout.data.join("db"), self.layout.version().unwrap()).unwrap();
            self.step("start")
        }
        fn wait_healthy(&self) -> Result<()> {
            self.step("wait")
        }
    }

    fn installed() -> (tempfile::TempDir, Layout) {
        let dir = tempfile::tempdir().unwrap();
        let layout = Layout::new(dir.path(), "acme");
        for v in ["0.9.0", "1.0.0", "2.0.0"] {
            fs::create_dir_all(layout.releases.join(v)).unwrap();
        }
        fs::create_dir_all(&layout.data).unwrap();
        fs::write(layout.data.join("db"), "1.0.0").unwrap();
        layout.switch("1.0.0").unwrap();
        (dir, layout)
    }

    fn fake<'a>(layout: &'a Layout, fail: &'static str) -> Fake<'a> {
        Fake {
            layout,
            fail,
            calls: RefCell::default(),
        }
    }

    fn pending(back: bool) -> Pending {
        Pending {
            from: "1.0.0".into(),
            to: "2.0.0".into(),
            back,
        }
    }

    fn db(layout: &Layout) -> String {
        fs::read_to_string(layout.data.join("db")).unwrap()
    }

    fn settled(layout: &Layout) -> bool {
        !layout.pending.exists()
            && !layout.snapshot.exists()
            && !layout.state.join("snapshot.partial").exists()
    }

    #[test]
    fn a_healthy_update_stays_and_cleans_up() {
        let (_dir, layout) = installed();
        let host = fake(&layout, "");
        apply(&layout, &host, &Ui::new(), "1.0.0", "2.0.0").unwrap();
        assert_eq!(
            (layout.version().as_deref(), db(&layout).as_str()),
            (Some("2.0.0"), "2.0.0")
        );
        assert!(settled(&layout));
        assert!(layout.releases.join("1.0.0").exists() && !layout.releases.join("0.9.0").exists());
        assert_eq!(
            *host.calls.borrow(),
            ["stop@1.0.0", "units@2.0.0", "start@2.0.0", "wait@2.0.0"]
        );
    }

    #[test]
    fn a_failure_at_any_step_brings_back_the_old_version_and_its_data() {
        for fail in ["stop@1.0.0", "units@2.0.0", "start@2.0.0", "wait@2.0.0"] {
            let (_dir, layout) = installed();
            let result = apply(&layout, &fake(&layout, fail), &Ui::new(), "1.0.0", "2.0.0");
            assert_eq!(result, Err(Msg::RolledBack("1.0.0".into())), "{fail}");
            assert_eq!(
                (layout.version().as_deref(), db(&layout).as_str()),
                (Some("1.0.0"), "1.0.0"),
                "{fail}"
            );
            assert!(settled(&layout), "{fail}");
        }
    }

    #[test]
    fn data_written_by_the_failed_version_is_kept() {
        let (_dir, layout) = installed();
        apply(
            &layout,
            &fake(&layout, "wait@2.0.0"),
            &Ui::new(),
            "1.0.0",
            "2.0.0",
        )
        .unwrap_err();
        assert_eq!(
            fs::read_to_string(layout.failed.join("db")).unwrap(),
            "2.0.0"
        );
    }

    #[test]
    fn a_failed_rollback_is_reported_and_can_be_finished_later() {
        let (_dir, layout) = installed();
        layout.set_pending(&pending(false)).unwrap();
        layout.take_snapshot().unwrap();
        layout.switch("2.0.0").unwrap();
        fs::write(layout.data.join("db"), "2.0.0").unwrap();
        // The new version cannot even be stopped.
        let result = roll_back(
            &layout,
            &fake(&layout, "stop@2.0.0"),
            &Ui::new(),
            pending(false),
        );
        assert!(matches!(result, Err(Msg::RollbackFailed { .. })));
        assert!(layout.pending.exists() && layout.snapshot.exists());

        recover(&layout, &fake(&layout, "wait@2.0.0"), &Ui::new()).unwrap();
        assert_eq!(
            (layout.version().as_deref(), db(&layout).as_str()),
            (Some("1.0.0"), "1.0.0")
        );
        assert!(settled(&layout));
    }

    #[test]
    fn power_loss_before_the_switch_keeps_the_live_data() {
        let (_dir, layout) = installed();
        layout.set_pending(&pending(false)).unwrap();
        layout.take_snapshot().unwrap();
        // The old version came back at boot and took new writes.
        fs::write(layout.data.join("orders"), "new").unwrap();
        recover(&layout, &fake(&layout, ""), &Ui::new()).unwrap();
        assert_eq!(layout.version().as_deref(), Some("1.0.0"));
        assert_eq!(
            fs::read_to_string(layout.data.join("orders")).unwrap(),
            "new"
        );
        assert!(settled(&layout));
    }

    #[test]
    fn power_loss_after_the_switch_keeps_a_healthy_new_version() {
        let (_dir, layout) = installed();
        layout.set_pending(&pending(false)).unwrap();
        layout.take_snapshot().unwrap();
        layout.switch("2.0.0").unwrap();
        fs::write(layout.data.join("orders"), "new").unwrap();
        recover(&layout, &fake(&layout, ""), &Ui::new()).unwrap();
        assert_eq!(layout.version().as_deref(), Some("2.0.0"));
        assert!(layout.data.join("orders").exists() && settled(&layout));
    }

    /// Every point between the file changes of a rollback, as a power cut would leave it.
    #[test]
    fn power_loss_during_a_rollback_never_starts_the_failed_version_again() {
        for done in 0..=3 {
            let (_dir, layout) = installed();
            layout.set_pending(&pending(false)).unwrap();
            layout.take_snapshot().unwrap();
            fs::write(layout.data.join("orders"), "from 2.0.0").unwrap();
            layout.switch("2.0.0").unwrap();
            layout.set_pending(&pending(true)).unwrap();
            if done >= 1 {
                layout.switch("1.0.0").unwrap();
            }
            if done == 2 {
                fs::rename(&layout.data, &layout.failed).unwrap();
            }
            if done == 3 {
                layout.restore_snapshot().unwrap();
            }

            let host = fake(&layout, "");
            recover(&layout, &host, &Ui::new()).unwrap();
            assert!(
                !host.calls.borrow().iter().any(|c| c == "start@2.0.0"),
                "{done}"
            );
            assert_eq!(layout.version().as_deref(), Some("1.0.0"), "{done}");
            assert!(
                layout.data.join("db").exists() && !layout.data.join("orders").exists(),
                "{done}"
            );
            assert!(
                layout.failed.join("orders").exists() && settled(&layout),
                "{done}"
            );
        }
    }
}
