const MAX_LABEL: usize = 100;

#[derive(Debug)]
struct Tab<T> {
    value: T,
    /// What the shell calls itself.
    title: String,
    /// What the user calls it.
    name: Option<String>,
}

#[derive(Debug)]
pub struct Tabs<T> {
    tabs: Vec<Tab<T>>,
    current: usize,
}

impl<T> Default for Tabs<T> {
    fn default() -> Self {
        Self { tabs: vec![], current: 0 }
    }
}

impl<T> Tabs<T> {
    pub fn len(&self) -> usize {
        self.tabs.len()
    }

    pub fn is_empty(&self) -> bool {
        self.tabs.is_empty()
    }

    pub fn current(&self) -> usize {
        self.current
    }

    pub fn current_mut(&mut self) -> Option<&mut T> {
        self.tabs.get_mut(self.current).map(|t| &mut t.value)
    }

    pub fn iter_mut(&mut self) -> impl Iterator<Item = &mut T> {
        self.tabs.iter_mut().map(|t| &mut t.value)
    }

    pub fn open(&mut self, value: T) {
        self.tabs.push(Tab { value, title: String::new(), name: None });
        self.current = self.tabs.len() - 1;
    }

    /// Panics if there is no such tab.
    pub fn close(&mut self, index: usize) -> T {
        let tab = self.tabs.remove(index);
        if index < self.current || self.current == self.tabs.len() {
            self.current = self.current.saturating_sub(1);
        }
        tab.value
    }

    pub fn select(&mut self, index: usize) {
        if index < self.tabs.len() {
            self.current = index;
        }
    }

    pub fn next(&mut self) {
        self.select((self.current + 1) % self.tabs.len().max(1));
    }

    pub fn previous(&mut self) {
        self.select(self.current.checked_sub(1).unwrap_or(self.tabs.len().saturating_sub(1)));
    }

    /// Moves the current tab, stopping at the ends.
    pub fn move_by(&mut self, distance: isize) {
        let last = self.tabs.len().saturating_sub(1);
        self.move_to(self.current, self.current.saturating_add_signed(distance).min(last));
    }

    pub fn move_to(&mut self, from: usize, to: usize) {
        if from.max(to) < self.tabs.len() {
            let tab = self.tabs.remove(from);
            self.tabs.insert(to, tab);
            self.current = to;
        }
    }

    /// Names a tab; an empty name goes back to the shell's title.
    pub fn rename(&mut self, index: usize, name: &str) {
        if let Some(tab) = self.tabs.get_mut(index) {
            tab.name = Some(name.trim()).filter(|n| !n.is_empty()).map(Into::into);
        }
    }

    pub fn set_title(&mut self, index: usize, title: &str) {
        if let Some(tab) = self.tabs.get_mut(index)
            && tab.title != title
        {
            tab.title = title.into();
        }
    }

    pub fn label(&self, index: usize) -> String {
        let tab = self.tabs.get(index);
        let label = tab.map_or("", |t| t.name.as_deref().unwrap_or(&t.title));
        if label.is_empty() {
            "Terminal".into()
        } else if label.chars().count() > MAX_LABEL {
            label.chars().take(MAX_LABEL - 3).chain("...".chars()).collect()
        } else {
            label.into()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tabs(names: &str) -> Tabs<char> {
        let mut tabs = Tabs::default();
        names.chars().for_each(|c| tabs.open(c));
        tabs
    }

    fn order(tabs: &mut Tabs<char>) -> String {
        tabs.iter_mut().map(|c| *c).collect()
    }

    #[test]
    fn a_new_tab_becomes_current() {
        let mut t = tabs("abc");
        assert_eq!((t.len(), t.current()), (3, 2));
        assert_eq!(t.current_mut(), Some(&mut 'c'));
    }

    #[test]
    fn next_and_previous_wrap() {
        let mut t = tabs("abc");
        t.next();
        assert_eq!(t.current(), 0);
        t.previous();
        assert_eq!(t.current(), 2);
        Tabs::<char>::default().next();
        Tabs::<char>::default().previous();
    }

    #[test]
    fn selecting_a_missing_tab_does_nothing() {
        let mut t = tabs("abc");
        t.select(1);
        t.select(7);
        assert_eq!(t.current(), 1);
    }

    #[test]
    fn moving_stops_at_the_ends_and_follows_the_tab() {
        let mut t = tabs("abc");
        t.move_by(1);
        assert_eq!((order(&mut t).as_str(), t.current()), ("abc", 2));
        t.move_by(-1);
        assert_eq!((order(&mut t).as_str(), t.current()), ("acb", 1));
        t.move_by(-5);
        assert_eq!((order(&mut t).as_str(), t.current()), ("cab", 0));
    }

    #[test]
    fn dragging_a_tab_makes_it_current() {
        let mut t = tabs("abcd");
        t.move_to(0, 2);
        assert_eq!((order(&mut t).as_str(), t.current()), ("bcad", 2));
        t.move_to(9, 0);
        assert_eq!(order(&mut t), "bcad");
    }

    #[test]
    fn closing_the_current_tab_selects_its_neighbor() {
        let mut t = tabs("abc");
        t.select(1);
        assert_eq!(t.close(1), 'b');
        assert_eq!(t.current_mut(), Some(&mut 'c'));
        t.close(1);
        assert_eq!(t.current_mut(), Some(&mut 'a'));
        t.close(0);
        assert_eq!(t.current_mut(), None);
    }

    #[test]
    fn closing_an_earlier_tab_keeps_the_current_one() {
        let mut t = tabs("abc");
        t.close(0);
        assert_eq!(t.current_mut(), Some(&mut 'c'));
    }

    #[test]
    fn labels_follow_the_shell_until_renamed() {
        let mut t = tabs("a");
        assert_eq!(t.label(0), "Terminal");
        t.set_title(0, "bash");
        assert_eq!(t.label(0), "bash");
        t.rename(0, "  build ");
        t.set_title(0, "vim");
        assert_eq!(t.label(0), "build");
        t.rename(0, " ");
        assert_eq!(t.label(0), "vim");
    }

    #[test]
    fn long_labels_are_shortened() {
        let mut t = tabs("a");
        t.set_title(0, &"é".repeat(100));
        assert_eq!(t.label(0), "é".repeat(100));
        t.set_title(0, &"é".repeat(101));
        assert_eq!(t.label(0), "é".repeat(97) + "...");
    }
}
