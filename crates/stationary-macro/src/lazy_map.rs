use std::collections::HashMap;
use std::hash::BuildHasherDefault;
use std::hash::DefaultHasher;
use std::hash::Hash;
use std::mem::transmute;
use std::sync::Mutex;

pub struct LazyMap<K: Eq + Hash, V> {
    map: Mutex<HashMap<K, Box<V>, BuildHasherDefault<DefaultHasher>>>,
}

impl<K: Eq + Hash, V> LazyMap<K, V> {
    pub const fn new() -> Self {
        Self {
            map: Mutex::new(HashMap::with_hasher(
                BuildHasherDefault::new(),
            )),
        }
    }

    pub fn get_or_insert_with<F>(&self, key: K, f: F) -> &V
    where
        F: FnOnce(&K) -> V, {
        let mut map = self
            .map
            .lock()
            .unwrap();
        unsafe {
            transmute(
                &**map
                    .entry(key)
                    .or_insert_with_key(|key| Box::new(f(key))),
            )
        }
    }
}
