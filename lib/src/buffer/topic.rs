use std::marker::PhantomData;

use super::{Interner, Timeline};

pub struct TopicId<D>(u32, PhantomData<fn() -> D>);
impl<D> Clone for TopicId<D> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<D> Copy for TopicId<D> {}
impl<D> PartialEq for TopicId<D> {
    fn eq(&self, other: &Self) -> bool {
        self.0 == other.0
    }
}
impl<D> Eq for TopicId<D> {}
impl<D> std::hash::Hash for TopicId<D> {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.0.hash(state)
    }
}
impl<D> std::fmt::Debug for TopicId<D> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("TopicId").field(&self.0).finish()
    }
}
impl<D> From<TopicId<D>> for u32 {
    fn from(value: TopicId<D>) -> Self {
        value.0
    }
}
impl<D> From<u32> for TopicId<D> {
    fn from(value: u32) -> Self {
        Self(value, Default::default())
    }
}

pub struct TopicStore<D> {
    names: Interner<TopicId<D>>,
    items: Vec<Timeline<D>>,
}

impl<D> Default for TopicStore<D> {
    fn default() -> Self {
        Self {
            names: Default::default(),
            items: Default::default(),
        }
    }
}

impl<D> TopicStore<D> {
    pub fn entry<'a>(&'a mut self, topic: &'a str) -> TopicEntry<'a, D> {
        match self.names.lookup(topic) {
            Some(id) => TopicEntry::Occupied(id, self.get_mut(id)),
            None => TopicEntry::Vacant(VacantTopicEntry(self, topic)),
        }
    }
    pub fn get_or_emplace<'a>(&'a mut self, topic: &'a str) -> &'a mut Timeline<D> {
        match self.entry(topic) {
            TopicEntry::Occupied(_, timeline) => timeline,
            TopicEntry::Vacant(entry) => entry.emplace().1,
        }
    }
    pub fn get(&self, id: TopicId<D>) -> &Timeline<D> {
        &self.items[Into::<u32>::into(id) as usize]
    }
    pub fn get_mut(&mut self, id: TopicId<D>) -> &mut Timeline<D> {
        &mut self.items[Into::<u32>::into(id) as usize]
    }
    pub fn iter(&self) -> impl Iterator<Item = (TopicId<D>, &Timeline<D>)> {
        std::iter::zip(
            (0..self.len()).map(|x| TopicId::from(x as u32)),
            &self.items,
        )
    }
    pub fn iter_mut(&mut self) -> impl Iterator<Item = (TopicId<D>, &mut Timeline<D>)> {
        std::iter::zip(
            (0..self.len()).map(|x| TopicId::from(x as u32)),
            &mut self.items,
        )
    }
    pub fn lookup(&self, topic: &str) -> Option<TopicId<D>> {
        self.names.lookup(topic)
    }
    pub fn name(&self, id: TopicId<D>) -> &str {
        self.names.name(id)
    }
    pub fn len(&self) -> usize {
        self.items.len()
    }
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
}

pub enum TopicEntry<'a, D> {
    Occupied(TopicId<D>, &'a mut Timeline<D>),
    Vacant(VacantTopicEntry<'a, D>),
}

pub struct VacantTopicEntry<'a, D>(&'a mut TopicStore<D>, &'a str);
impl<'a, D> VacantTopicEntry<'a, D> {
    pub fn emplace(self) -> (TopicId<D>, &'a mut Timeline<D>) {
        let (store, topic) = (self.0, self.1);
        debug_assert_eq!(store.names.len(), store.items.len());
        let id = store.names.intern(topic);
        debug_assert_eq!(Into::<u32>::into(id) as usize, store.items.len());
        (id, store.items.push_mut(Default::default()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::buffer::{Duration, Timestamp};

    fn id<T>(n: u32) -> TopicId<T> {
        n.into()
    }

    fn at(secs: i64) -> Timestamp {
        Timestamp::UNIX_EPOCH + Duration::from_secs(secs)
    }

    fn timeline<T>(samples: &[(i64, T)]) -> Timeline<T>
    where
        T: Clone,
    {
        samples.iter().map(|(s, v)| (at(*s), v.clone())).collect()
    }

    fn values<T>(tl: &Timeline<T>) -> Vec<T>
    where
        T: Clone,
    {
        tl.query_range_from_end(..)
            .rev()
            .map(|(_, v)| v.clone())
            .collect()
    }

    fn emplace<T>(store: &mut TopicStore<T>, topic: &str, samples: &[(i64, T)]) -> TopicId<T>
    where
        T: Clone,
    {
        match store.entry(topic) {
            TopicEntry::Vacant(e) => {
                let (id, tl) = e.emplace();
                *tl = timeline(samples);
                id
            }
            TopicEntry::Occupied(id, _) => panic!("{topic} already present as {id:?}"),
        }
    }

    #[test]
    fn empty() {
        let mut store = TopicStore::<i32>::default();
        assert_eq!(store.len(), 0);
        assert!(store.is_empty());
        assert_eq!(store.lookup("/a"), None);
        assert_eq!(store.iter().count(), 0);
        assert_eq!(store.iter_mut().count(), 0);
    }

    #[test]
    fn unknown_topic_is_vacant_and_nothing_changes_until_emplace() {
        let mut store = TopicStore::<i32>::default();
        assert!(matches!(store.entry("/a"), TopicEntry::Vacant(_)));
        assert_eq!(store.len(), 0);
        assert_eq!(store.lookup("/a"), None);
    }

    #[test]
    fn dropped_vacant_does_not_misalign_ids() {
        let mut store = TopicStore::default();
        let _ = store.entry("/rejected");
        let b = emplace(&mut store, "/b", &[(0, 2)]);
        let rejected = emplace(&mut store, "/rejected", &[(0, 1)]);

        assert_eq!(b, id(0));
        assert_eq!(rejected, id(1));
        assert_eq!(values(store.get(b)), [2]);
        assert_eq!(values(store.get(rejected)), [1]);
    }

    #[test]
    fn emplace_assigns_sequential_ids_and_names_round_trip() {
        let mut store = TopicStore::<i32>::default();
        let names = ["/lidar", "/mesh", "/markers"];
        let ids = names.map(|n| emplace(&mut store, n, &[]));
        assert_eq!(ids, [id(0), id(1), id(2)]);
        assert_eq!(store.len(), 3);
        for (id, name) in ids.into_iter().zip(names) {
            assert_eq!(store.name(id), name);
            assert_eq!(store.lookup(name), Some(id));
        }
    }

    #[test]
    fn emplace_returns_reference_to_stored_empty_timeline() {
        let mut store = TopicStore::default();
        let (id, tl) = match store.entry("/a") {
            TopicEntry::Vacant(e) => e.emplace(),
            TopicEntry::Occupied(..) => unreachable!(),
        };
        assert!(values(tl).is_empty());
        tl.insert(at(0), 1);
        tl.insert(at(1), 2);
        assert_eq!(values(store.get(id)), [1, 2]);
    }

    #[test]
    fn known_topic_is_occupied_with_same_id_and_data() {
        let mut store = TopicStore::default();
        let id = emplace(&mut store, "/a", &[(0, "x")]);
        match store.entry("/a") {
            TopicEntry::Occupied(occupied_id, tl) => {
                assert_eq!(occupied_id, id);
                assert_eq!(values(tl), ["x"]);
            }
            TopicEntry::Vacant(_) => panic!("expected Occupied"),
        }
        assert_eq!(store.len(), 1);
    }

    #[test]
    fn mutation_through_occupied_and_get_mut_is_visible() {
        let mut store = TopicStore::default();
        let id = emplace(&mut store, "/a", &[(0, 1)]);

        let TopicEntry::Occupied(_, tl) = store.entry("/a") else {
            panic!("expected Occupied");
        };
        tl.insert(at(1), 2);
        store.get_mut(id).insert(at(2), 3);

        assert_eq!(values(store.get(id)), [1, 2, 3]);
    }

    #[test]
    fn replacing_timeline_through_occupied_keeps_id() {
        let mut store = TopicStore::default();
        let id = emplace(&mut store, "/a", &[(0, 1), (1, 2)]);
        let other = emplace(&mut store, "/other", &[(0, 9)]);

        // app-side policy: a snapshot resets the topic's data
        let TopicEntry::Occupied(_, tl) = store.entry("/a") else {
            panic!("expected Occupied");
        };
        *tl = timeline(&[(5, 7)]);

        assert_eq!(store.lookup("/a"), Some(id));
        assert_eq!(store.len(), 2);
        assert_eq!(values(store.get(id)), [7]);
        assert_eq!(values(store.get(other)), [9]);
    }

    #[test]
    fn iter_and_iter_mut_yield_arrival_order() {
        let mut store = TopicStore::default();
        emplace(&mut store, "/c", &[(0, 3)]);
        emplace(&mut store, "/a", &[(0, 1)]);
        emplace(&mut store, "/b", &[(0, 2)]);

        let seen: Vec<_> = store
            .iter()
            .map(|(id, tl)| (id, store.name(id), values(tl)))
            .collect();
        assert_eq!(
            seen,
            [
                (id(0), "/c", vec![3]),
                (id(1), "/a", vec![1]),
                (id(2), "/b", vec![2]),
            ]
        );

        for (id, tl) in store.iter_mut() {
            tl.insert(at(1), 10 + Into::<u32>::into(id) as i32);
        }
        assert_eq!(values(store.get(id(0))), [3, 10]);
        assert_eq!(values(store.get(id(2))), [2, 12]);
    }

    #[test]
    fn same_name_in_two_stores_is_independent() {
        let mut numbers = TopicStore::default();
        let mut words = TopicStore::default();
        emplace(&mut numbers, "/other", &[(0, 0)]);
        let n = emplace(&mut numbers, "/shared", &[(0, 1)]);
        let w = emplace(&mut words, "/shared", &[(0, "one")]);

        assert_eq!(n, id(1));
        assert_eq!(w, id(0));
        assert_eq!(values(numbers.get(n)), [1]);
        assert_eq!(values(words.get(w)), ["one"]);
        assert_eq!(words.lookup("/other"), None);
    }

    #[test]
    fn eviction_via_iter_mut_with_margin_chosen_per_store() {
        let mut busy = TopicStore::default();
        let mut latched = TopicStore::default();
        let b = emplace(&mut busy, "/busy", &[(0, 0), (50, 50), (100, 100)]);
        let l = emplace(&mut latched, "/map", &[(0, "map")]);

        // app-side policy: latched data keeps its last sample before the window
        let (ts, window) = (at(100), Duration::from_secs(10));
        for (_, tl) in busy.iter_mut() {
            tl.evict_around(ts, window, 0);
        }
        for (_, tl) in latched.iter_mut() {
            tl.evict_around(ts, window, 1);
        }

        assert_eq!(values(busy.get(b)), [100]);
        assert_eq!(values(latched.get(l)), ["map"]);
        assert_eq!(busy.lookup("/busy"), Some(b));
        assert_eq!(latched.lookup("/map"), Some(l));
    }
}
