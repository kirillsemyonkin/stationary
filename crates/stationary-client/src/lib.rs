#![allow(clippy::type_complexity)]

pub use defer::Deferrable;
pub use defer::Deferrer;
pub mod defer;
pub mod ext;
pub use text::*;
pub mod text;
pub use ext::*;
pub use selector::ElementExt;
pub use selector::selector;
pub mod selector;
pub use mutations::*;
pub mod mutations;
pub mod sig;
pub use event::EventTargetExt;
pub use event::event;
pub use sig::*;
pub mod event;

use std::cell::Cell;
use std::cell::LazyCell;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use gloo_utils::document;
use gloo_utils::document_element;
use gloo_utils::history;
use gloo_utils::window;
use wasm_bindgen_futures::spawn_local;
pub use web_sys;
use web_sys::DomParser;
use web_sys::Element;
use web_sys::Node;
use web_sys::js_sys::Reflect;
use web_sys::wasm_bindgen::JsValue;
use web_sys::wasm_bindgen::UnwrapThrowExt;

use crate::selector::JsCastSelectorExt;
use crate::selector::Selector;

#[allow(unused)]
macro_rules! debug_log {
    ($($arg:tt)*) => {
        #[cfg(debug_assertions)]
        ::gloo_console::log!($($arg)*)
    };
}

/// Attach all primary event listeners.
pub fn setup() -> Deferrer {
    let mut deferrer = Deferrer::new();
    document()
        .mutations()
        .observe_defer(&mut deferrer, |mutation| {
            for node in mutation
                .added_nodes()
                .values()
            {
                if let Some(el) = node
                    .unwrap_throw()
                    .as_element()
                {
                    hydrate_one(el);
                }
            }

            for node in mutation
                .removed_nodes()
                .values()
            {
                if let Some(el) = node
                    .unwrap_throw()
                    .as_element()
                {
                    unmount(el);
                }
            }

            // ideally this is not needed, but if e.g. user changes class via devtools, its nice to
            // have the new behaviors hydrated
            if let Some(target) = mutation
                .target()
                .as_ref()
                .and_then(|t| t.as_element())
            {
                hydrate_one(target);
            }
        });
    document()
        .event(event::Click)
        .observe_defer(&mut deferrer, move |e| {
            let Some(a) = e
                .target()
                .and_then(|x| x.try_to(selector::Anchor))
            else {
                return;
            };

            if a.origin()
                != window()
                    .location()
                    .origin()
                    .unwrap_throw()
                || a.target() == "_blank"
                || e.meta_key()
                || e.ctrl_key()
                || e.shift_key()
                || e.alt_key()
            {
                return;
            }

            e.prevent_default();

            history()
                .push_state(&JsValue::null(), &a.href())
                .unwrap_throw();
            navigate();
        });
    document()
        .event(event::Raw::new("popstate"))
        .observe_defer(&mut deferrer, |_| navigate());
    hydrate(&document_element());
    deferrer
}

/// Add some code that will be run for every created element that has the given class name.
pub fn behavior<S: Selector>(
    selector: S,
    mut function: impl FnMut(&mut Deferrer, &S::Node) + 'static,
) where
    S::Node: AsRef<Element>, {
    BEHAVIORS.with_borrow_mut(move |behaviors| {
        behaviors.push((
            Behavior::new({
                let selector = selector.clone();
                move |element: &Element| {
                    element
                        .clone()
                        .try_to(selector.clone())
                        .map(|el| {
                            let mut deferrer = Deferrer::new();
                            function(&mut deferrer, &el);
                            deferrer.into()
                        })
                }
            }),
            Rc::new(RefCell::new({
                let selector = selector.clone();
                move |element: &Element| {
                    element
                        .try_to(selector.clone())
                        .is_some()
                }
            })),
        ))
    });
}

//
// Nonces
//

type StillValid = Rc<RefCell<dyn FnMut(&Element) -> bool>>;

thread_local! {
    static BEHAVIORS: RefCell<Vec<(Behavior, StillValid)>> = RefCell::new(Vec::new());

    static UNMOUNTS: RefCell<HashMap<u64, HashMap<Behavior, (StillValid, Deferrable)>>> = RefCell::new(HashMap::new());
}

pub(crate) fn nonce() -> u64 {
    thread_local! {
        static NONCE: Cell<u64> = const { Cell::new(0) };
    }
    NONCE.with(|nonce| {
        let n = nonce.get();
        nonce.set(n + 1);
        n
    })
}

thread_local! {
    static STATIONARY_NONCE_KEY: LazyCell<JsValue> = LazyCell::new(|| "__stationaryNonce".into());
}

fn get_stationary_nonce(target: &Element) -> Option<u64> {
    Reflect::get(
        target,
        &STATIONARY_NONCE_KEY.with(|v| (*v).clone()),
    )
    .expect("called only for Elements")
    .try_into()
    .ok()
}

fn give_stationary_nonce(target: &Element, nonce: u64) {
    Reflect::set(
        target,
        &STATIONARY_NONCE_KEY.with(|v| (*v).clone()),
        &nonce.into(),
    )
    .expect("called only for Elements");
}

//
// Logic
//

/// Run [`hydrate_missing_behaviors`] recursively, hydrating children first.
fn hydrate(element: &Element) {
    let mut child = element.first_element_child();
    while let Some(ref c) = child {
        hydrate(c);
        child = c.next_element_sibling();
    }

    hydrate_one(element);
}

/// Remove all behaviors from the given `element`, unmounting its children last.
fn unmount(element: &Element) {
    if let Some(nonce) = get_stationary_nonce(element) {
        UNMOUNTS.with_borrow_mut(|unmounts| drop(unmounts.remove(&nonce)));
    }

    let mut child = element.last_element_child();
    while let Some(ref c) = child {
        unmount(c);
        child = c.previous_element_sibling();
    }
}

/// Diffs nodes of `old` with nodes of `new`. Runs [`hydrate`] and [`unmount`] immediately instead
/// of waiting for mutation observer, so the recursive calls receive correctly mounted children.
fn replace(old: &mut Pointing, new: &mut Pointing) {
    while let Some(new_node) = new.at() {
        if let Some(old_node) = old.at()
            && let Some(old_el) = old_node.as_element()
            && let Some(new_el) = new_node.as_element()
            && old_el.tag_name() == new_el.tag_name()
        {
            unmount(old_el);
            replace(
                &mut Pointing::of_first_child(old_el),
                &mut Pointing::of_first_child(new_el),
            );
            old_el.set_class_name(&new_el.class_name());
            hydrate_one(old_el);
            old.skip();
        } else {
            if let Some(old_node) = old.at()
                && let Some(old_el) = old_node.as_element()
            {
                unmount(old_el);
            }
            old.place(&new_node);
            if let Some(new_el) = new_node.as_element() {
                hydrate(new_el);
            }
        }
        new.skip();
    }
    for old_node in old {
        if let Some(old_el) = old_node.as_element() {
            unmount(old_el);
        }
        old_node.remove();
    }
}

/// Mount all missing behaviors for current class names of an `element` (not its children).
fn hydrate_one(element: &Element) {
    UNMOUNTS.with_borrow_mut(|unmounts| {
        BEHAVIORS.with_borrow_mut(|behaviors| {
            let nonce = get_stationary_nonce(element);
            let mut map = None;
            #[allow(clippy::mutable_key_type)] // Rc's ptr, used as actual key, does not mutate
            let map_ref = match nonce.and_then(|nonce| unmounts.get_mut(&nonce)) {
                Some(map_ref) => map_ref,
                None => {
                    map = Some(Default::default());
                    &mut map
                        .as_mut()
                        .unwrap_throw()
                },
            };

            // 1. filter out existing behaviors from `behaviors`, making the `new_behaviors` vec
            let new_behaviors = behaviors
                .iter()
                .filter(|(new_behavior, _)| !map_ref.contains_key(new_behavior))
                .cloned()
                .collect::<Vec<_>>();

            // 2. remove invalid behaviors from `map_ref`
            map_ref.retain(|_, (still_valid, _)| still_valid.borrow_mut()(element));

            // 3. add missing behaviors
            for (behavior, still_valid) in new_behaviors {
                if let Some(unmount) = behavior.call(element) {
                    map_ref.insert(
                        behavior.clone(),
                        (still_valid, unmount),
                    );
                }
            }

            // 4. remove or add entry based on whether its empty or not
            if map_ref.is_empty()
                && let Some(nonce) = nonce
            {
                unmounts.remove(&nonce);
            } else if let Some(map) = map {
                let nonce = nonce.unwrap_or_else(crate::nonce);
                give_stationary_nonce(element, nonce);
                debug_assert!(
                    unmounts
                        .insert(nonce, map)
                        .is_none(),
                    "element's map is created only if it was not already in the unmounts map"
                );
            }
        });
    });
}

/// Load page by current window location, used by all anchors and history traversal.
fn navigate() {
    spawn_local(async move {
        replace(
            &mut Pointing::of_first_child(&document()),
            &mut Pointing::of_first_child(
                &DomParser::new()
                    .unwrap_throw()
                    .parse_from_string(
                        &gloo_net::http::Request::get(
                            &window()
                                .location()
                                .href()
                                .unwrap_throw(),
                        )
                        .send()
                        .await
                        .unwrap_throw()
                        .text()
                        .await
                        .unwrap_throw(),
                        web_sys::SupportedType::TextHtml,
                    )
                    .unwrap_throw(),
            ),
        );
    });
}

//
// Pointing
//

enum Pointing {
    At(Node),
    AsLastChild(Node),
}

impl Pointing {
    fn of_first_child(parent: &Node) -> Self {
        match parent.first_child() {
            Some(child) => Self::At(child),
            None => Self::AsLastChild(parent.clone()),
        }
    }

    fn at(&self) -> Option<Node> {
        match self {
            Self::At(node) => Some(node.clone()),
            Self::AsLastChild(_) => None,
        }
    }

    fn skip(&mut self) {
        if let Some(node) = self.at() {
            match node.next_sibling() {
                Some(next) => *self = Self::At(next),
                None =>
                    *self = Self::AsLastChild(
                        node.parent_node()
                            .unwrap_throw(),
                    ),
            }
        }
    }

    fn place(&mut self, node: &Node) {
        match self {
            Self::At(which) => {
                let parent = which
                    .parent_node()
                    .unwrap_throw();
                parent
                    .replace_child(which, node)
                    .unwrap_throw();
                *which = node.clone();
                self.skip();
            },
            Self::AsLastChild(parent) =>
                _ = parent
                    .append_child(node)
                    .unwrap_throw(),
        }
    }
}

impl Iterator for Pointing {
    type Item = Node;

    fn next(&mut self) -> Option<Self::Item> {
        let node = self.at()?;
        self.skip();
        Some(node)
    }
}
