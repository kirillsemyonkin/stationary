use crate::Deferrable;
use crate::Deferrer;
use crate::Signal;

pub trait Emitter: Clone + 'static {
    type Item;

    fn emit(&self, item: Self::Item);

    fn observe_redirect(&self, signal: impl Signal<Item = Self::Item>) -> Deferrable
    where
        Self::Item: Clone, {
        let this = self.clone();
        signal.observe(move |value| this.emit(value.clone()))
    }

    fn observe_redirect_defer(
        &self,
        deferrer: &mut Deferrer,
        signal: impl Signal<Item = Self::Item>,
    ) where
        Self::Item: Clone, {
        deferrer.defer(self.observe_redirect(signal));
    }
}
