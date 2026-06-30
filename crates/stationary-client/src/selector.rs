use std::marker::PhantomData;
use std::rc::Rc;

use web_sys::Element;
use web_sys::Node;
use web_sys::wasm_bindgen::JsCast;
use web_sys::wasm_bindgen::UnwrapThrowExt;

pub trait Selector: Clone + 'static {
    fn selector(&self) -> Rc<str>;

    type Node: AsRef<Node> + JsCast + Clone;
}

#[macro_export]
macro_rules! selector {
    ($ident:ident, $selector:expr, $node:ty) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub struct $ident;

        impl Selector for $ident {
            fn selector(&self) -> Rc<str> { $selector.into() }

            type Node = $node;
        }
    };
}

selector!(
    Anchor,
    "a",
    web_sys::HtmlAnchorElement
);
selector!(
    Button,
    "button",
    web_sys::HtmlButtonElement
);
selector!(
    Span,
    "span",
    web_sys::HtmlSpanElement
);
selector!(
    Div,
    "div",
    web_sys::HtmlDivElement
);

#[derive(Clone)]
pub struct Raw(Rc<str>);

impl Raw {
    pub fn new(name: &str) -> Self { Self(name.into()) }
}

impl Selector for Raw {
    fn selector(&self) -> Rc<str> {
        self.0
            .clone()
    }

    type Node = Node;
}

pub struct Of<E: AsRef<Node> + JsCast + Clone = Node>(Rc<str>, PhantomData<E>);

impl<E: AsRef<Node> + JsCast + Clone + 'static> Clone for Of<E> {
    fn clone(&self) -> Self {
        Self(
            self.0
                .clone(),
            PhantomData,
        )
    }
}

impl<E: AsRef<Node> + JsCast + Clone + 'static> Of<E> {
    pub fn new(name: &str) -> Self { Self(name.into(), PhantomData) }
}

pub fn selector<E: AsRef<Node> + JsCast + Clone + 'static>(name: &str) -> Of<E> { Of::new(name) }

impl<E: AsRef<Node> + JsCast + Clone + 'static> Selector for Of<E> {
    fn selector(&self) -> Rc<str> {
        self.0
            .clone()
    }

    type Node = E;
}

//
// Ext
//

pub trait JsCastSelectorExt: JsCast {
    fn try_to<S: Selector>(&self, selector: S) -> Option<S::Node>
    where
        S::Node: AsRef<Element>, {
        self.as_ref()
            .dyn_ref::<S::Node>()
            .cloned()
            .filter(|s| {
                s.as_ref()
                    .matches(&selector.selector())
                    .unwrap_throw()
            })
    }

    fn to<S: Selector>(&self, selector: S) -> S::Node
    where
        S::Node: AsRef<Element>, {
        self.try_to(selector)
            .unwrap_throw()
    }
}

impl<T: JsCast> JsCastSelectorExt for T {
}

pub trait ElementExt: AsRef<Element> {
    fn find<S: Selector>(&self, selector: S) -> Option<S::Node> {
        self.as_ref()
            .query_selector(&selector.selector())
            .ok()
            .flatten()
            .and_then(|x| {
                x.dyn_into()
                    .ok()
            })
    }

    fn all<S: Selector>(&self, selector: S) -> impl Iterator<Item = S::Node> {
        self.as_ref()
            .query_selector_all(&selector.selector())
            .into_iter()
            .flat_map(|x| x.values())
            .flatten()
            .flat_map(|x| x.dyn_into())
    }

    fn get<S: Selector>(&self, selector: S) -> S::Node {
        self.find(selector)
            .unwrap_throw()
    }
}

impl<T: AsRef<Element>> ElementExt for T {
}
