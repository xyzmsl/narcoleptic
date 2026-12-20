use std::{
    cell::OnceCell,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering::SeqCst},
    },
    time::Duration,
};

use mlua::{Error, InterruptHandle, Lua, VmState};

const LOOK: Duration = Duration::from_millis(20);
const PATIENCE: u32 = 5;

#[derive(Default)]
struct Shared {
    call: AtomicU64,
    expired: AtomicU64,
}

impl Shared {
    fn is_expired(&self) -> bool {
        let call = self.call.load(SeqCst);
        call % 2 == 1 && self.expired.load(SeqCst) == call
    }
}

pub struct Watchdog {
    shared: Arc<Shared>,
    interrupt: InterruptHandle,
}

impl Watchdog {
    pub fn new(lua: &Lua) -> Self {
        let shared = Arc::new(Shared::default());
        let own: Rc<OnceCell<InterruptHandle>> = Rc::default();
        let (seen, again) = (shared.clone(), own.clone());
        let interrupt = lua.set_interrupt_oneshot(move |_| {
            if !seen.is_expired() {
                return Ok(VmState::Continue);
            }
            if let Some(interrupt) = again.get() {
                interrupt.arm();
            }
            Err(Error::runtime("this took too long"))
        });
        let _ = own.set(interrupt.clone());

        let (watched, alarm) = (Arc::downgrade(&shared), interrupt.clone());
        std::thread::spawn(move || {
            let (mut last, mut looks) = (0, 0);
            loop {
                std::thread::sleep(LOOK);
                let Some(shared) = watched.upgrade() else {
                    return;
                };
                let call = shared.call.load(SeqCst);
                if call % 2 == 0 || call != last {
                    (last, looks) = (call, 0);
                    continue;
                }
                looks += 1;
                if looks >= PATIENCE {
                    shared.expired.store(call, SeqCst);
                    alarm.arm();
                }
            }
        });
        Self { shared, interrupt }
    }

    pub fn watch<T>(&self, run: impl FnOnce() -> T) -> (T, bool) {
        self.shared.call.fetch_add(1, SeqCst);
        let result = run();
        let expired = self.shared.is_expired();
        self.shared.call.fetch_add(1, SeqCst);
        self.interrupt.disarm();
        (result, expired)
    }
}
