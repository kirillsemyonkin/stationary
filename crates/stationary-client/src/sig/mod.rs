pub use fns::*;
mod fns;
pub use signal::*;
mod signal;
pub use emitter::*;
mod emitter;

use std::cell::Cell;
use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;

use gloo_utils::window;
use wasm_bindgen_futures::spawn_local;
use web_sys::wasm_bindgen::JsCast;
use web_sys::wasm_bindgen::prelude::Closure;

use crate::Deferrable;
use crate::Deferrer;
use crate::nonce;

//
// Tasks
//

thread_local! {
    static TASKS: RefCell<Vec<Box<dyn FnOnce()>>> = RefCell::new(vec![]);

    static SCHEDULED: Cell<bool> = const { Cell::new(false) };
}

fn schedule_task(task: impl FnOnce() + 'static) {
    TASKS.with_borrow_mut(|tasks| tasks.push(Box::new(task)));
    if !SCHEDULED.replace(true) {
        let closure = Closure::once(|| {
            while let tasks = TASKS.with_borrow_mut(std::mem::take)
                && !tasks.is_empty()
            {
                for task in tasks {
                    task();
                }
            }
            SCHEDULED.set(false);
        });
        window().queue_microtask(
            closure
                .as_ref()
                .unchecked_ref(),
        );
        closure.forget();
    }
}

//
// Emitting
//

pub struct Emitting<T>(Rc<RefCell<HashSet<ObserveFn<T>>>>);

impl<T> Emitting<T> {
    pub fn new() -> Self { Default::default() }
}

impl<T> Clone for Emitting<T> {
    fn clone(&self) -> Self {
        Self(
            self.0
                .clone(),
        )
    }
}

impl<T> Default for Emitting<T> {
    fn default() -> Self { Self(Default::default()) }
}

impl<T: 'static> Signal for Emitting<T> {
    type Item = T;

    fn observe(&self, callback: impl FnMut(&Self::Item) + 'static) -> Deferrable {
        let callback = ObserveFn::new(callback);
        self.0
            .borrow_mut()
            .insert(callback.clone());
        Deferrable::new({
            let callbacks = self
                .0
                .clone();
            move || {
                _ = callbacks
                    .borrow_mut()
                    .remove(&callback)
            }
        })
    }
}

impl<T: Clone + 'static> Emitter for Emitting<T> {
    type Item = T;

    fn emit(&self, item: Self::Item) {
        let item = Rc::new(item);
        for callback in &*self
            .0
            .borrow()
        {
            let callback = callback.clone();
            let item = item.clone();
            schedule_task(move || callback.call(&item));
        }
    }
}

//
// External
//

#[derive(Clone)]
pub struct External<T: Clone> {
    emitting: Emitting<T>,
    get: Rc<RefCell<dyn FnMut() -> T>>,
    set: Rc<RefCell<dyn FnMut(T)>>,
}

impl<T: Clone> External<T> {
    pub fn new(get: impl FnMut() -> T + 'static, set: impl FnMut(T) + 'static) -> Self {
        Self {
            emitting: Emitting::new(),
            get: Rc::new(RefCell::new(get)),
            set: Rc::new(RefCell::new(set)),
        }
    }
}

impl<T: Clone + 'static> Signal for External<T> {
    type Item = T;

    fn observe(&self, callback: impl FnMut(&Self::Item) + 'static) -> Deferrable {
        let callback = ObserveFn::new(callback);
        schedule_task({
            let callback = callback.clone();
            let get = self
                .get
                .clone();
            move || {
                let observe_value = get.borrow_mut()(); // i might not trust borrow drops if inlined
                callback.call(&observe_value)
            }
        });
        self.emitting
            .observe(move |t| callback.call(t))
    }
}

impl<T: Clone + 'static> Emitter for External<T> {
    type Item = T;

    fn emit(&self, item: Self::Item) {
        self.set
            .borrow_mut()(item.clone());
        self.emitting
            .emit(item);
    }
}

//
// State
//

#[derive(Clone)]
pub struct State<T: Clone>(External<T>);

impl<T: Clone + 'static> State<T> {
    pub fn new(value: T) -> Self {
        let state = Rc::new(RefCell::new(value));
        Self(External::new(
            {
                let state = state.clone();
                move || {
                    state
                        .borrow()
                        .clone()
                }
            },
            move |value| *state.borrow_mut() = value,
        ))
    }
}

impl<T: Clone + 'static> Signal for State<T> {
    type Item = T;

    fn observe(&self, callback: impl FnMut(&Self::Item) + 'static) -> Deferrable {
        self.0
            .observe(callback)
    }
}

impl<T: Clone + 'static> Emitter for State<T> {
    type Item = T;

    fn emit(&self, value: Self::Item) {
        self.0
            .emit(value)
    }
}

//
// Async
//

pub struct Async<T: Clone, F> {
    state: State<Option<T>>,
    f: Rc<RefCell<F>>,
    nonce: Rc<Cell<u64>>,
}

impl<T: Clone, F> Clone for Async<T, F> {
    fn clone(&self) -> Self {
        Self {
            state: self
                .state
                .clone(),
            f: self
                .f
                .clone(),
            nonce: self
                .nonce
                .clone(),
        }
    }
}

impl<T: Clone + 'static, Fut: Future<Output = T> + 'static, F: FnMut() -> Fut + 'static>
    Async<T, F>
{
    pub fn new(f: F) -> Self {
        let res = Self {
            state: State::new(None),
            f: Rc::new(RefCell::new(f)),
            nonce: Default::default(),
        };
        res.reschedule();
        res
    }

    pub fn reschedule(&self) {
        let nonce = nonce();
        self.nonce
            .set(nonce);
        self.state
            .emit(None);
        spawn_local({
            let this = self.clone();
            async move {
                let fut = (this
                    .f
                    .borrow_mut())();
                let value = fut.await;
                if this
                    .nonce
                    .get()
                    == nonce
                {
                    this.state
                        .emit(Some(value));
                }
            }
        });
    }
}

impl<T: Clone + 'static, F: 'static> Signal for Async<T, F> {
    type Item = Option<T>;

    fn observe(&self, callback: impl FnMut(&Self::Item) + 'static) -> Deferrable {
        self.state
            .observe(callback)
    }
}

//
// SignalEmitter
//

pub trait SignalEmitter<T: Clone + 'static>: Signal<Item = T> + Emitter<Item = T> {
    fn observe_update<D: 'static>(
        &self,
        dep: impl Signal<Item = D> + 'static,
        callback: impl FnMut(&T, &D) -> T + 'static,
    ) -> Deferrable {
        let callback = UpdateFn::new(callback);
        self.observe_redirect(self.switch_map(move |t| {
            let callback = callback.clone();
            let t = t.clone();
            dep.map(move |d| callback.call(&t, d))
        }))
    }

    fn observe_update_defer<D: 'static>(
        &self,
        deferrer: &mut Deferrer,
        dep: impl Signal<Item = D> + 'static,
        callback: impl FnMut(&T, &D) -> T + 'static,
    ) {
        deferrer.defer(self.observe_update(dep, callback));
    }
}

impl<T: Clone + 'static, S: Signal<Item = T> + Emitter<Item = T>> SignalEmitter<T> for S {
}
