//! Copy of the map support of the canonical runtime (`crates/guest-rust/src/rt/mod.rs`).

pub type Map<K, V> = std::collections::BTreeMap<K, V>;

/// Trait abstracting the map operations needed by generated WIT bindings.
///
/// Generated code delegates to these methods rather than calling inherent
/// methods on a concrete type, so users can swap in their own map
/// implementation via the `map_type` bindgen option.
///
/// The type must also implement `IntoIterator` (both owned and by-reference)
/// so that generated lowering code can iterate over entries.
pub trait WitMap<K, V>: Sized {
    fn wit_map_new(capacity: usize) -> Self;
    fn wit_map_push(&mut self, key: K, value: V);
    fn wit_map_len(&self) -> usize;
}

impl<K: Ord, V> WitMap<K, V> for std::collections::BTreeMap<K, V> {
    fn wit_map_new(_capacity: usize) -> Self {
        std::collections::BTreeMap::new()
    }
    fn wit_map_push(&mut self, key: K, value: V) {
        self.insert(key, value);
    }
    fn wit_map_len(&self) -> usize {
        self.len()
    }
}

impl<K: core::hash::Hash + Eq, V> WitMap<K, V> for std::collections::HashMap<K, V> {
    fn wit_map_new(capacity: usize) -> Self {
        std::collections::HashMap::with_capacity(capacity)
    }
    fn wit_map_push(&mut self, key: K, value: V) {
        self.insert(key, value);
    }
    fn wit_map_len(&self) -> usize {
        self.len()
    }
}
