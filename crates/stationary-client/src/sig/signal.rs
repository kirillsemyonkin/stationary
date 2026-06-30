use std::cell::RefCell;
use std::rc::Rc;

use crate::Deferrable;
use crate::Deferrer;
use crate::FilterMapFn;
use crate::MapMultiFn;
use crate::ObserveFn;
use crate::sig::schedule_task;

pub trait Signal: Clone + 'static {
    type Item;

    fn observe(&self, callback: impl FnMut(&Self::Item) + 'static) -> Deferrable;

    fn observe_defer(&self, deferrer: &mut Deferrer, callback: impl FnMut(&Self::Item) + 'static) {
        deferrer.defer(self.observe(callback));
    }

    fn map_multi<U: 'static>(
        &self,
        f: impl FnMut(&Self::Item, &mut dyn FnMut(U)) + 'static,
    ) -> MapMulti<Self, U> {
        MapMulti {
            parent: self.clone(),
            f: f.into(),
        }
    }

    fn map<U: 'static>(&self, mut f: impl FnMut(&Self::Item) -> U + 'static) -> MapMulti<Self, U> {
        self.map_multi(move |item, callback| callback(f(item)))
    }

    fn filter(
        &self,
        mut predicate: impl FnMut(&Self::Item) -> bool + 'static,
    ) -> impl Signal<Item = Self::Item>
    where
        Self::Item: Clone, {
        self.map_multi(move |item, callback| {
            if predicate(item) {
                callback(item.clone());
            }
        })
    }

    fn filter_map<U: 'static>(
        &self,
        mut f: impl FnMut(&Self::Item) -> Option<U> + 'static,
    ) -> impl Signal<Item = U> {
        self.map_multi(move |item, callback| {
            if let Some(item) = f(item) {
                callback(item);
            }
        })
    }

    fn switch_map<S: Signal>(
        &self,
        f: impl FnMut(&Self::Item) -> S + 'static,
    ) -> impl Signal<Item = S::Item> {
        SwitchMap {
            parent: self.clone(),
            f: f.into(),
        }
    }
}

//
// MapMulti
//

pub struct MapMulti<Parent: Signal, U> {
    parent: Parent,
    f: MapMultiFn<Parent::Item, U>,
}

impl<Parent: Signal, U> Clone for MapMulti<Parent, U> {
    fn clone(&self) -> Self {
        Self {
            parent: self
                .parent
                .clone(),
            f: self
                .f
                .clone(),
        }
    }
}

impl<Parent: Signal, U: 'static> Signal for MapMulti<Parent, U> {
    type Item = U;

    fn observe(&self, callback: impl FnMut(&Self::Item) + 'static) -> Deferrable {
        let callback = ObserveFn::new(callback);
        let f = self
            .f
            .clone();
        self.parent
            .observe(move |t| {
                f.call(t, &mut |u| {
                    let callback = callback.clone();
                    schedule_task(move || callback.call(&u))
                })
            })
    }
}

//
// SwitchMap
//

pub struct SwitchMap<Parent: Signal, S: Signal> {
    parent: Parent,
    f: FilterMapFn<Parent::Item, S>,
}

impl<Parent: Signal, S: Signal> Clone for SwitchMap<Parent, S> {
    fn clone(&self) -> Self {
        Self {
            parent: self
                .parent
                .clone(),
            f: self
                .f
                .clone(),
        }
    }
}

impl<Parent: Signal, S: Signal> Signal for SwitchMap<Parent, S> {
    type Item = S::Item;

    fn observe(&self, callback: impl FnMut(&Self::Item) + 'static) -> Deferrable {
        let callback = ObserveFn::new(callback);
        let f = self
            .f
            .clone();
        let deferrer = Deferrer::new();
        let curr_observe = Rc::new(RefCell::new(
            Default::default(),
        ));
        let outer = self
            .parent
            .observe({
                let curr_observe = curr_observe.clone();
                move |t| {
                    let s = f.call(t);
                    let callback = callback.clone();
                    drop(curr_observe.take());
                    let new_observe = s.observe(move |u| callback.call(u));
                    *curr_observe.borrow_mut() = new_observe;
                }
            });
        deferrer.defer(outer);
        deferrer.defer(Deferrable::new(move || {
            drop(curr_observe.take())
        }));
        deferrer.into()
    }
}
