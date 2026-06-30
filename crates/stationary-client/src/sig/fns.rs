use std::cell::RefCell;
use std::hash::Hash;
use std::rc::Rc;

use web_sys::Element;

use crate::Deferrable;

macro_rules! fn_type {
    ($name:ident<$($generics:ident),* $(,)?>, ($($params:tt)*), ($($args:tt)*), $ret:ty, $($fn:tt)*) => {
        pub struct $name<$($generics),*>(Rc<RefCell<dyn $($fn)*>>);

        impl<$($generics),*> $name<$($generics),*> {
            pub fn new(f: impl $($fn)* + 'static) -> Self {
                Self(Rc::new(RefCell::new(f)))
            }

            #[doc(hidden)]
            pub fn call(&self, $($params)*) -> $ret {
                self.0.borrow_mut()($($args)*)
            }
        }

        impl<$($generics,)* F: $($fn)* + 'static> From<F> for $name<$($generics),*> {
            fn from(f: F) -> Self {
                Self::new(f)
            }
        }

        impl<$($generics),*> Clone for $name<$($generics),*> {
            fn clone(&self) -> Self {
                Self(self.0.clone())
            }
        }

        impl<$($generics),*> PartialEq for $name<$($generics),*> {
            fn eq(&self, other: &Self) -> bool {
                std::ptr::eq(&self.0, &other.0)
            }
        }

        impl<$($generics),*> Eq for $name<$($generics),*> {}

        impl<$($generics),*> Hash for $name<$($generics),*> {
            fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
                std::ptr::hash(&self.0, state)
            }
        }
    };
}

fn_type!(ObserveFn<T>, (a: &T), (a), (), FnMut(&T));
fn_type!(FilterMapFn<T, R>, (a: &T), (a), R, FnMut(&T) -> R);
fn_type!(MapMultiFn<T, R>, (a: &T, b: &mut dyn FnMut(R)), (a, b), (), FnMut(&T, &mut dyn FnMut(R)));
fn_type!(UpdateFn<T, D>, (a: &T, b: &D), (a, b), T, FnMut(&T, &D) -> T);
fn_type!(Behavior<>, (a: &Element), (a), Option<Deferrable>, FnMut(&Element) -> Option<Deferrable>);
