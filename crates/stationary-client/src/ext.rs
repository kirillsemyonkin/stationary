use web_sys::Element;
use web_sys::Node;
use web_sys::wasm_bindgen::JsCast;

pub trait JsCastExt: JsCast {
    fn as_node(&self) -> Option<&Node> { self.dyn_ref() }

    fn into_node(self) -> Option<Node> {
        self.dyn_into()
            .ok()
    }

    fn as_element(&self) -> Option<&Element> { self.dyn_ref() }

    fn into_element(self) -> Option<Element> {
        self.dyn_into()
            .ok()
    }
}

impl<C: JsCast> JsCastExt for C {
}

pub trait NodeExt: AsRef<Node> {
    fn remove(&self) {
        let this = self.as_ref();
        if let Some(parent) = this.parent_node() {
            _ = parent.remove_child(this);
        }
    }
}

impl<C: AsRef<Node>> NodeExt for C {
}
