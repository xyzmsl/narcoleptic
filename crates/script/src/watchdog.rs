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

pub const TOO_LONG: &str = "this took too long";

#[derive(Default)]
pub struct Watched {
    call: AtomicU64,
    expired: AtomicU64,
}

impl Watched {
    pub fn is_expired(&self) -> bool {
        let call = self.call.load(SeqCst);
        call % 2 == 1 && self.expired.load(SeqCst) == call
    }
}

pub struct Watchdog {
    watched: Arc<Watched>,
    calm: Box<dyn Fn()>,
}

impl Watchdog {
    pub fn new(alarm: impl Fn() + Send + 'static) -> Self {
        Self::with(Arc::default(), alarm, || {})
    }

    pub fn with_alarm(alarm: impl Fn(&Arc<Watched>) + Send + 'static) -> Self {
        let watched = Arc::new(Watched::default());
        let known = Arc::downgrade(&watched);
        let alarm = move || {
            if let Some(watched) = known.upgrade() {
                alarm(&watched);
            }
        };
        Self::with(watched, alarm, || {})
    }

    pub fn luau(lua: &Lua) -> Self {
        let watched = Arc::new(Watched::default());
        let own: Rc<OnceCell<InterruptHandle>> = Rc::default();
        let (seen, again) = (watched.clone(), own.clone());
        let interrupt = lua.set_interrupt_oneshot(move |_| {
            if !seen.is_expired() {
                return Ok(VmState::Continue);
            }
            if let Some(interrupt) = again.get() {
                interrupt.arm();
            }
            Err(Error::runtime(TOO_LONG))
        });
        let _ = own.set(interrupt.clone());
        let alarm = interrupt.clone();
        let alarm = move || {
            alarm.arm();
        };
        Self::with(watched, alarm, move || interrupt.disarm())
    }

    fn with(
        watched: Arc<Watched>,
        alarm: impl Fn() + Send + 'static,
        calm: impl Fn() + 'static,
    ) -> Self {
        let watching = Arc::downgrade(&watched);
        std::thread::spawn(move || {
            let (mut last, mut looks) = (0, 0);
            loop {
                std::thread::sleep(LOOK);
                let Some(watched) = watching.upgrade() else {
                    return;
                };
                let call = watched.call.load(SeqCst);
                if call % 2 == 0 || call != last {
                    (last, looks) = (call, 0);
                    continue;
                }
                looks += 1;
                if looks >= PATIENCE {
                    watched.expired.store(call, SeqCst);
                    alarm();
                }
            }
        });
        Self {
            watched,
            calm: Box::new(calm),
        }
    }

    pub fn watched(&self) -> Arc<Watched> {
        self.watched.clone()
    }

    pub fn watch<T>(&self, run: impl FnOnce() -> T) -> (T, bool) {
        self.watched.call.fetch_add(1, SeqCst);
        let result = run();
        let expired = self.watched.is_expired();
        self.watched.call.fetch_add(1, SeqCst);
        (self.calm)();
        (result, expired)
    }
}
