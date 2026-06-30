use std::rc::Rc;

use web_sys::Node;
use web_sys::wasm_bindgen::UnwrapThrowExt;

use crate::Deferrable;
use crate::Emitter;
use crate::MutationsExt;
use crate::Signal;

#[derive(Clone)]
struct Impl(Node);

impl Signal for Impl {
    type Item = Rc<str>;

    fn observe(&self, mut callback: impl FnMut(&Self::Item) + 'static) -> Deferrable {
        let this = self
            .0
            .clone();
        this.clone()
            .mutations()
            .observe(move |mutation| {
                if mutation.type_() == "characterData" {
                    callback(
                        &this
                            .text_content()
                            .unwrap_throw()
                            .into(),
                    );
                }
            })
    }
}

impl Emitter for Impl {
    type Item = Rc<str>;

    fn emit(&self, item: Self::Item) {
        self.0
            .set_text_content(Some(&item));
    }
}

pub trait NodeTextExt: AsRef<Node> {
    fn text(&self) -> impl Signal<Item = Rc<str>> + Emitter<Item = Rc<str>> {
        Impl(
            self.as_ref()
                .clone(),
        )
    }
}

impl<T: AsRef<Node>> NodeTextExt for T {
}
