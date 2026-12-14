//! Collections that know what has changed since a checkpoint, and give it as lines of text: `AppendVec` holds keyed entries in the order
//! they were added and `AppendMap` a map. `lazy::LazyAppendVec` and `lazy::LazyAppendMap` keep one in a file that is only appended to.

use super::*;

/// Keyed entries in the order they were added, with a checkpoint: `changes` gives what was added or dropped since, a line each (`+key<TAB>value` adds an entry, `-key` drops every entry below that key, each part as JSON).
pub struct AppendVec<K,V> {entries: Vec<(K,V)>, from: usize, below: Option<K>}
/// A map with a checkpoint: `changes` gives what was set or removed since, a line each (`+key<TAB>value` sets a key, `-key` removes it, each part as JSON); the copy it compares against is kept and refilled, so a checkpoint allocates nothing once it has grown, but it and `changes` each cost the whole map.
pub struct AppendMap<K,V> {now: HashMap<K,V>, before: HashMap<K,V>}
/// A list with gaps in it that is saved without them: only what is there is written, and what is read back has no gaps.
#[derive(Debug, Clone)]
#[repr(transparent)]
pub struct Filled<T>(Vec<Option<T>>);

mod filled {

    use super::*;

    impl<T> Filled<T> {

        /// The one in place `i`, if that place is filled.
        pub fn get(&self, i: usize) -> Option<&T> {return self.0.get(i)?.as_ref();}

        pub fn get_mut(&mut self, i: usize) -> Option<&mut T> {return self.0.get_mut(i)?.as_mut();}

        /// Those that are there, in order.
        pub fn iter(&self) -> impl Iterator<Item = &T> {return self.0.iter().flatten();}

        /// How many are there: the places, gaps and all, are `Deref`'s to count.
        pub fn len(&self) -> usize {return self.iter().count();}

    }

    impl<T> Default for Filled<T> {fn default() -> Self {return Self(Vec::new());}}
    impl<T> From<Vec<Option<T>>> for Filled<T> {fn from(places: Vec<Option<T>>) -> Self {return Self(places);}}
    impl<T> FromIterator<Option<T>> for Filled<T> {fn from_iter<I: IntoIterator<Item = Option<T>>>(places: I) -> Self {return Self(places.into_iter().collect());}}

    impl<T> std::ops::Deref for Filled<T> {type Target = [Option<T>]; fn deref(&self) -> &Self::Target {return &self.0;}}
    impl<T> std::ops::DerefMut for Filled<T> {fn deref_mut(&mut self) -> &mut Self::Target {return self.0.as_mut_slice();}}

    impl<T: Serialize> Serialize for Filled<T> {fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok,S::Error> {return serializer.collect_seq(self.iter());}}

    impl<'de,T: Deserialize<'de>> Deserialize<'de> for Filled<T> {

        fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self,D::Error> {return Result::Ok(Self(Vec::<T>::deserialize(deserializer)?.into_iter().map(Some).collect()));}

    }

    #[cfg(test)]
    mod tests {

        use super::*;

        #[test]
        fn a_filled_list_is_saved_without_its_gaps() {

            let mut list: Filled<u32> = vec![Some(1), None, Some(3), None].into();

            assert_eq!((list.len(), (*list).len(), list.get(0), list.get(1), list.get(9), list.iter().copied().collect::<Vec<_>>()), (2, 4, Some(&1), None, None, vec![1, 3]));

            list[1] = Some(2);
            *list.get_mut(0).unwrap() = 10;

            let saved = serde_json::to_string(&list).unwrap();
            let back: Filled<u32> = serde_json::from_str(&saved).unwrap();

            assert_eq!((saved.as_str(), back.len(), (*back).len(), back.get(2)), ("[10,2,3]", 3, 3, Some(&3)));
            assert_eq!(([None, Some('a')].into_iter().collect::<Filled<char>>().len(), Filled::<u8>::default().len()), (1, 0));

        }

    }

}

mod append {

    use super::*;

    /// A line that is neither, or whose JSON does not read, is skipped (test `a_line_that_does_not_read_is_skipped`).
    enum Line<K,V> {Add(K,V), Drop(K)}

    fn lines<K: Json,V: Json>(text: &str) -> impl Iterator<Item = Line<K,V>> + '_ {

        return text.lines().filter_map(|line| match line.as_bytes().first()? {

            b'+' => {let (key, value) = line[1..].split_once('\t')?; Some(Line::Add(serde_json::from_str(key).ok()?, serde_json::from_str(value).ok()?))},

            b'-' => Some(Line::Drop(serde_json::from_str(&line[1..]).ok()?)),

            _ => None,

        });

    }

    // Written straight into the text being built: `format!` over two `to_string`s made three strings for every line.
    fn added<K: Serialize,V: Serialize>(text: &mut Vec<u8>, key: &K, value: &V) -> Attempt<()> {

        text.push(b'+');
        serde_json::to_writer(&mut *text, key)?;
        text.push(b'\t');
        serde_json::to_writer(&mut *text, value)?;
        text.push(b'\n');

        return Ok(());

    }

    fn dropped<K: Serialize>(text: &mut Vec<u8>, key: &K) -> Attempt<()> {

        text.push(b'-');
        serde_json::to_writer(&mut *text, key)?;
        text.push(b'\n');

        return Ok(());

    }

    mod vec {

        use super::*;

        impl<K: Json + PartialOrd,V: Json> AppendVec<K,V> {

            /// The entries a text of lines leaves standing, with nothing counted as new.
            pub fn read(text: &str) -> Attempt<Self> {

                let mut entries: Vec<(K,V)> = vec![];

                for line in lines::<K,V>(text) {

                    match line {

                        Line::Add(key, value) => entries.push((key, value)),

                        Line::Drop(below) => entries.retain(|(key, _)| !(*key < below)),

                    }

                }

                return Ok(Self {from: entries.len(), entries, below: None});

            }

            /// Every entry that stands, a line each.
            pub fn write(&self) -> Attempt<String> {

                let mut text = Vec::new();

                for (key, value) in &self.entries {added(&mut text, key, value)?;}

                return Ok(String::from_utf8(text)?);

            }

            /// What turns the entries at the last checkpoint into those that stand: the drop first, then every entry added since.
            pub fn changes(&self) -> Attempt<String> {

                let mut text = Vec::new();

                if let Some(key) = &self.below {dropped(&mut text, key)?;}

                for (key, value) in &self.entries[self.from..] {added(&mut text, key, value)?;}

                return Ok(String::from_utf8(text)?);

            }

            pub fn push(&mut self, key: K, value: V) {self.entries.push((key, value));}

            /// Drops every entry whose key is below `key`, those added since the checkpoint among them.
            pub fn drop_below(&mut self, key: K) {

                let (from, len, mut at, mut gone) = (self.from, self.entries.len(), 0, 0);

                self.entries.retain(|(held, _)| {

                    let stays = !(*held < key);

                    if !stays && at < from {gone += 1;}

                    at += 1;

                    return stays;

                });

                if self.entries.len() == len {return;}

                self.from -= gone;

                // only a drop that took an entry from before the checkpoint needs a line; of several, the highest key covers the others
                if gone > 0 && self.below.as_ref().is_none_or(|below| *below < key) {self.below = Some(key);}

            }

            /// From here on, `changes` counts from the entries as they stand now.
            pub(crate) fn checkpoint(&mut self) {self.from = self.entries.len(); self.below = None;}

        }

        impl<K,V> std::ops::Deref for AppendVec<K,V> {type Target = [(K,V)]; fn deref(&self) -> &Self::Target {return &self.entries;}}

        impl<K,V> Default for AppendVec<K,V> {fn default() -> Self {return Self {entries: Vec::new(), from: 0, below: None};}}

    }

    mod map {

        use super::*;

        impl<K: Json + Hashable + Clone,V: Json + PartialEq + Clone> AppendMap<K,V> {

            /// The map a text of lines leaves standing, with nothing counted as new.
            pub fn read(text: &str) -> Attempt<Self> {

                let mut now: HashMap<K,V> = HashMap::new();

                for line in lines::<K,V>(text) {

                    match line {

                        Line::Add(key, value) => {now.insert(key, value);},

                        Line::Drop(key) => {now.remove(&key);},

                    }

                }

                return Ok(Self {before: now.clone(), now});

            }

            /// Every key that stands, a line each.
            pub fn write(&self) -> Attempt<String> {

                let mut text = Vec::new();

                for (key, value) in &self.now {added(&mut text, key, value)?;}

                return Ok(String::from_utf8(text)?);

            }

            /// What turns the map at the last checkpoint into the one that stands: the keys gone, then every key set or changed.
            pub fn changes(&self) -> Attempt<String> {

                let mut text = Vec::new();

                for key in self.before.keys().filter(|key| !self.now.contains_key(*key)) {dropped(&mut text, key)?;}

                for (key, value) in self.now.iter().filter(|(key, value)| self.before.get(*key) != Some(*value)) {added(&mut text, key, value)?;}

                return Ok(String::from_utf8(text)?);

            }

            /// From here on, `changes` compares with the map as it stands now.
            pub(crate) fn checkpoint(&mut self) {self.before.clone_from(&self.now);}

        }

        impl<K,V> std::ops::Deref for AppendMap<K,V> {type Target = HashMap<K,V>; fn deref(&self) -> &Self::Target {return &self.now;}}
        impl<K,V> std::ops::DerefMut for AppendMap<K,V> {fn deref_mut(&mut self) -> &mut Self::Target {return &mut self.now;}}

        impl<K,V> Default for AppendMap<K,V> {fn default() -> Self {return Self {now: HashMap::new(), before: HashMap::new()};}}

    }

    #[cfg(test)]
    mod tests {

        use super::*;

        #[test]
        fn an_append_vec_gives_only_what_changed_since_its_checkpoint() {

            let mut list: AppendVec<u64,String> = AppendVec::read("+1\t\"a\"\n+2\t\"b\"\n-2\n+3\t\"c\"\n").unwrap();

            assert_eq!((list.len(), list.changes().unwrap()), (2, String::new()), "a read leaves nothing new");

            list.push(4, "d".into());
            list.drop_below(3);
            list.push(5, "e".into());

            assert_eq!(list.changes().unwrap(), "-3\n+4\t\"d\"\n+5\t\"e\"\n");
            assert_eq!(list.write().unwrap(), "+3\t\"c\"\n+4\t\"d\"\n+5\t\"e\"\n");

            list.checkpoint();
            list.drop_below(1);

            assert_eq!(list.changes().unwrap(), "", "a drop that drops nothing is no change");

            list.push(1, "gone at once".into());
            list.drop_below(2);

            assert_eq!(list.changes().unwrap(), "", "nor is one that only takes what was added since the checkpoint");

        }

        #[test]
        fn an_append_map_gives_the_difference_since_its_checkpoint() {

            let first = "+\"a\"\t1\n+\"b\"\t2\n";
            let mut map: AppendMap<String,u32> = AppendMap::read(first).unwrap();

            assert_eq!(map.changes().unwrap(), "", "a read leaves nothing new");

            map.remove("a");
            *map.get_mut("b").unwrap() = 20;
            map.insert("c".into(), 3);

            let changes = map.changes().unwrap();
            let mut lines: Vec<&str> = changes.lines().collect();

            lines.sort();

            assert_eq!(lines, ["+\"b\"\t20", "+\"c\"\t3", "-\"a\""]);

            // the first text and the changes, read together, give the map that stands
            assert_eq!(*AppendMap::<String,u32>::read(&format!("{first}{changes}")).unwrap(), *map);

            map.checkpoint();

            assert_eq!(map.changes().unwrap(), "");

        }

        #[test]
        fn a_line_that_does_not_read_is_skipped() {

            let list: AppendVec<u64,String> = AppendVec::read("+1\t\"first\"\n+2\t\"cut sho\nnot a line\n-x\n+3\t\"second\"\n").unwrap();

            assert_eq!(list.iter().map(|(key, _)| *key).collect::<Vec<_>>(), [1, 3]);

        }

    }

}
