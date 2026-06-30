use std::borrow::Cow;
use std::marker::PhantomData;

use gloo_events::EventListener;
use gloo_events::EventListenerOptions;
use web_sys::Event;
use web_sys::EventTarget;
use web_sys::wasm_bindgen::JsCast;

use crate::Deferrable;
use crate::Signal;

pub trait EventType: Clone + 'static {
    fn name(&self) -> Cow<'static, str>;

    type Event: AsRef<Event> + JsCast;
}

#[macro_export]
macro_rules! event_type {
    ($ident:ident, $name:expr, $event_type:ty) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub struct $ident;

        impl EventType for $ident {
            fn name(&self) -> Cow<'static, str> { $name.into() }

            type Event = $event_type;
        }
    };
}

event_type!(
    Click,
    "click",
    web_sys::MouseEvent
);

#[derive(Clone)]
pub struct Raw(Cow<'static, str>);

impl Raw {
    pub fn new(name: &str) -> Self {
        Self(
            name.to_owned()
                .into(),
        )
    }
}

impl EventType for Raw {
    fn name(&self) -> Cow<'static, str> {
        self.0
            .to_string()
            .into()
    }

    type Event = Event;
}

pub struct Of<E: AsRef<Event> + JsCast = Event>(
    Cow<'static, str>,
    PhantomData<E>,
);

impl<E: AsRef<Event> + JsCast> Clone for Of<E> {
    fn clone(&self) -> Self {
        Self(
            self.0
                .clone(),
            PhantomData,
        )
    }
}

impl<E: AsRef<Event> + JsCast> Of<E> {
    pub fn new(name: &str) -> Self {
        Self(
            name.to_owned()
                .into(),
            PhantomData,
        )
    }
}

pub fn event<E: AsRef<Event> + JsCast + 'static>(name: &str) -> Of<E> { Of::new(name) }

impl<E: AsRef<Event> + JsCast + 'static> EventType for Of<E> {
    fn name(&self) -> Cow<'static, str> {
        self.0
            .to_string()
            .into()
    }

    type Event = E;
}

//
// Signal
//

#[derive(Clone)]
struct EventHandle<E: EventType> {
    event: E,
    target: EventTarget,
}

impl<E: EventType> Signal for EventHandle<E> {
    type Item = E::Event;

    fn observe(&self, mut callback: impl FnMut(&Self::Item) + 'static) -> Deferrable {
        let listener = EventListener::new_with_options(
            &self.target,
            self.event
                .name()
                .to_string(),
            EventListenerOptions::enable_prevent_default(),
            move |e| {
                if let Some(e) = e.dyn_ref::<E::Event>() {
                    callback(e);
                }
            },
        );
        Deferrable::new(move || drop(listener))
    }
}

pub trait EventTargetExt: AsRef<EventTarget> {
    fn event<E: EventType>(&self, event: E) -> impl Signal<Item = E::Event> {
        EventHandle {
            event,
            target: self
                .as_ref()
                .clone(),
        }
    }
}

impl<T: AsRef<EventTarget>> EventTargetExt for T {
}
