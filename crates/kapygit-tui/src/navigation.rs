//! Screen history that keeps the real screen states (cursors included) instead of rebuilding
//! parents, ported from `src/navigation.ts`. `revision` lets late results detect that the user
//! has moved on.

#[derive(Clone, Debug)]
pub struct Navigation<T> {
    entries: Vec<T>,
    pub revision: u64,
}

impl<T> Default for Navigation<T> {
    fn default() -> Self {
        Navigation { entries: Vec::new(), revision: 0 }
    }
}

impl<T> Navigation<T> {
    pub fn current(&self) -> Option<&T> {
        self.entries.last()
    }
    pub fn current_mut(&mut self) -> Option<&mut T> {
        self.entries.last_mut()
    }
    pub fn depth(&self) -> usize {
        self.entries.len()
    }
    pub fn push(&mut self, value: T) {
        self.entries.push(value);
        self.revision += 1;
    }
    pub fn replace(&mut self, value: T) {
        match self.entries.last_mut() {
            Some(last) => *last = value,
            None => self.entries.push(value),
        }
        self.revision += 1;
    }
    pub fn back(&mut self) -> Option<&T> {
        if self.entries.len() > 1 {
            self.entries.pop();
        }
        self.revision += 1;
        self.current()
    }
    pub fn reset(&mut self, value: Option<T>) {
        self.entries = value.into_iter().collect();
        self.revision += 1;
    }
    pub fn accepts(&self, revision: u64) -> bool {
        revision == self.revision
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn back_keeps_the_root_and_bumps_the_revision() {
        let mut nav = Navigation::default();
        nav.push(1);
        nav.push(2);
        let revision = nav.revision;
        assert_eq!(nav.back(), Some(&1));
        assert_eq!(nav.back(), Some(&1));
        assert!(!nav.accepts(revision));
        nav.replace(5);
        assert_eq!((nav.current(), nav.depth()), (Some(&5), 1));
        nav.reset(None);
        assert_eq!(nav.current(), None);
    }
}
