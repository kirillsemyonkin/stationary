use web_sys::MutationObserverInit;
use web_sys::MutationRecord;
use web_sys::Node;
use web_sys::js_sys::Array;
use web_sys::wasm_bindgen::JsCast;
use web_sys::wasm_bindgen::UnwrapThrowExt;
use web_sys::wasm_bindgen::prelude::Closure;

use crate::Deferrable;
use crate::Signal;

#[derive(Clone)]
struct Impl(Node);

impl Signal for Impl {
    type Item = MutationRecord;

    fn observe(&self, mut callback: impl FnMut(&MutationRecord) + 'static) -> Deferrable {
        let callback = Closure::wrap(Box::new({
            move |mutations: Array| {
                for mutation in mutations
                    .values()
                    .into_iter()
                {
                    callback(
                        mutation
                            .unwrap_throw()
                            .dyn_ref()
                            .unwrap_throw(),
                    )
                }
            }
        })
            as Box<dyn FnMut(Array)>);

        let observer = web_sys::MutationObserver::new(
            callback
                .as_ref()
                .unchecked_ref(),
        )
        .unwrap_throw();
        let options = MutationObserverInit::new();
        options.set_child_list(true);
        options.set_subtree(true);
        options.set_attributes(true);
        observer
            .observe_with_options(&self.0, &options)
            .unwrap_throw();

        Deferrable::new(move || {
            observer.disconnect();
            drop(callback);
        })
    }
}

pub trait MutationsExt: AsRef<Node> {
    fn mutations(&self) -> impl Signal<Item = MutationRecord> {
        Impl(
            self.as_ref()
                .clone(),
        )
    }
}

impl<T: AsRef<Node>> MutationsExt for T {
}
