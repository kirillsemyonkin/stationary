use std::cell::RefCell;
use std::rc::Rc;

use web_sys::wasm_bindgen::UnwrapThrowExt;

#[must_use]
#[derive(Clone, Default)]
pub struct Deferrer(Rc<RefCell<Option<Vec<Deferrable>>>>);

impl Deferrer {
    pub fn new() -> Self {
        Self(Rc::new(RefCell::new(Some(
            Vec::new(),
        ))))
    }

    pub fn is_valid(&self) -> bool {
        self.0
            .borrow()
            .is_some()
    }

    pub fn defer(&self, d: Deferrable) {
        self.0
            .borrow_mut()
            .as_mut()
            .expect_throw("Tried to `defer` on an invalid `Deferrer`")
            .push(d);
    }

    pub fn forget(self) { std::mem::forget(self); }
}

impl From<Deferrer> for Deferrable {
    fn from(value: Deferrer) -> Self {
        Deferrable::new(move || {
            drop(
                value
                    .0
                    .borrow_mut()
                    .take(),
            )
        })
    }
}

#[must_use]
#[derive(Default)]
pub struct Deferrable(Option<Box<dyn FnOnce()>>);

impl From<()> for Deferrable {
    fn from((): ()) -> Self { Deferrable(None) }
}

impl<T: Into<Deferrable>> From<Option<T>> for Deferrable {
    fn from(value: Option<T>) -> Self {
        match value {
            Some(value) => value.into(),
            None => ().into(),
        }
    }
}

impl Deferrable {
    pub fn new<F>(f: F) -> Self
    where
        F: FnOnce() + 'static, {
        Deferrable(Some(Box::new(f)))
    }

    pub fn forget(self) { std::mem::forget(self); }
}

impl Drop for Deferrable {
    fn drop(&mut self) {
        if let Some(f) = self
            .0
            .take()
        {
            f();
        }
    }
}
