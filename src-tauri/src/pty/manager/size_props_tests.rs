//! The size the host tells its clients is the size the terminal has. With another one a phone and a
//! desktop draw the same program at different widths, and its lines break in the wrong places.

use proptest::prelude::*;
use proptest::test_runner::TestCaseError;

use super::*;
use crate::pty::session_protocol::gate_test_support::adopted_with;

type Size = (u16, u16);

/// The system's side of a real terminal, which refuses a width above the limit.
struct Narrow {
    real: Box<dyn MasterPty + Send>,
    limit: u16,
}

impl MasterPty for Narrow {
    fn resize(&self, size: PtySize) -> anyhow::Result<()> {
        anyhow::ensure!(size.cols <= self.limit, "refused");
        self.real.resize(size)
    }

    fn get_size(&self) -> anyhow::Result<PtySize> {
        self.real.get_size()
    }

    fn try_clone_reader(&self) -> anyhow::Result<Box<dyn Read + Send>> {
        self.real.try_clone_reader()
    }

    fn take_writer(&self) -> anyhow::Result<Box<dyn Write + Send>> {
        self.real.take_writer()
    }

    fn process_group_leader(&self) -> Option<libc::pid_t> {
        self.real.process_group_leader()
    }

    fn as_raw_fd(&self) -> Option<std::os::fd::RawFd> {
        self.real.as_raw_fd()
    }

    fn tty_name(&self) -> Option<std::path::PathBuf> {
        self.real.tty_name()
    }
}

/// What a client that attaches now is told.
fn told(manager: &PtyManager, id: &str) -> Size {
    let instance = manager.get(id).expect("tracked");
    let attached = manager.build_attach_result(&instance, &instance.subscribe_from(0, None));
    (attached.cols, attached.rows)
}

async fn follows(sizes: &[Size], limit: u16) -> Result<(), TestCaseError> {
    let manager = crate::web::test_pty_manager();
    let options = SpawnOptions {
        program: Some("sleep".to_string()),
        args: Some(vec!["300".to_string()]),
        cols: Some(90),
        rows: Some(30),
        ..Default::default()
    };
    let local = manager.spawn(options, None).await.expect("spawn").info.id;
    let instance = manager.get(&local).expect("tracked");
    let real = instance.master.lock().await.take().expect("a local terminal");
    *instance.master.lock().await = Some(Box::new(Narrow { real, limit }));
    let far = Arc::new(Mutex::new((90, 30)));
    let taken = Arc::clone(&far);
    let resizer: ExternalResizer = Arc::new(move |cols, rows| {
        if cols > limit {
            return Err("refused".to_string());
        }
        *taken.lock().unwrap() = (cols, rows);
        Ok(())
    });
    let (remote, pipe) = adopted_with(&manager, resizer, (90, 30)).await;
    let mut last = (90, 30);
    for &(cols, rows) in sizes {
        for id in [&local, &remote.info.id] {
            prop_assert_eq!(manager.resize(id, cols, rows).await.is_ok(), cols <= limit);
        }
        if cols <= limit {
            last = (cols, rows);
        }
        let real = instance.master.lock().await.as_ref().expect("still there").get_size().expect("a size");
        prop_assert_eq!((real.cols, real.rows), last);
        prop_assert_eq!(*far.lock().unwrap(), last);
        prop_assert_eq!(told(&manager, &local), last);
        prop_assert_eq!(told(&manager, &remote.info.id), last);
    }
    drop(pipe);
    manager.kill_all().await;
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn the_told_size_is_the_last_one_the_system_took(
        sizes in prop::collection::vec((1..300u16, 1..100u16), 1..12),
        limit in 50..300u16,
    ) {
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        runtime.block_on(follows(&sizes, limit))?;
    }
}

/// A phone resizes while the other side still takes the desktop's size. Whichever comes last, the
/// host tells that one.
#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn two_clients_that_resize_at_once_are_told_the_size_it_got() {
    let manager = crate::web::test_pty_manager();
    let far = Arc::new(Mutex::new((90, 30)));
    let (entered, desktop_waits) = std::sync::mpsc::channel();
    let (go_on, phone_is_done) = std::sync::mpsc::channel::<()>();
    let (taken, phone_is_done) = (Arc::clone(&far), Mutex::new(phone_is_done));
    let resizer: ExternalResizer = Arc::new(move |cols, rows| {
        *taken.lock().unwrap() = (cols, rows);
        if cols == 200 {
            let _ = entered.send(());
            // Not for ever: the phone may have to wait for the desktop.
            let _ = phone_is_done.lock().unwrap().recv_timeout(Duration::from_millis(500));
        }
        Ok(())
    });
    let (terminal, pipe) = adopted_with(&manager, resizer, (90, 30)).await;
    let resize = |cols, rows| {
        let (manager, id) = (Arc::clone(&manager), terminal.info.id.clone());
        tokio::spawn(async move { manager.resize(&id, cols, rows).await })
    };
    let desktop = resize(200, 50);
    desktop_waits.recv_timeout(Duration::from_secs(10)).expect("the desktop resizes");
    resize(40, 20).await.unwrap().expect("the phone resizes");
    let _ = go_on.send(());
    desktop.await.unwrap().expect("the desktop too");
    assert_eq!(told(&manager, &terminal.info.id), *far.lock().unwrap());
    drop(pipe);
    manager.kill_all().await;
}

/// The size is two numbers. A client that attaches during a resize gets both of the same size.
#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn nobody_is_told_the_width_of_one_size_and_the_height_of_another() {
    let manager = crate::web::test_pty_manager();
    let (terminal, pipe) = adopted_with(&manager, Arc::new(|_, _| Ok(())), (80, 24)).await;
    let (resizer, id) = (Arc::clone(&manager), terminal.info.id.clone());
    let resizing = tokio::spawn(async move {
        for at in 0..20_000 {
            let (cols, rows) = if at % 2 == 0 { (200, 50) } else { (80, 24) };
            resizer.resize(&id, cols, rows).await.expect("resized");
        }
    });
    while !resizing.is_finished() {
        let size = told(&manager, &terminal.info.id);
        assert!([(200, 50), (80, 24)].contains(&size), "{size:?}");
    }
    resizing.await.unwrap();
    drop(pipe);
    manager.kill_all().await;
}
