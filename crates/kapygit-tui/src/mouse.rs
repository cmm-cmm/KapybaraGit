//! Mouse hit areas. Views register rectangles with the [`Hit`] they stand for; the application
//! receives the hit and performs it (Rust closures cannot capture the app state the way the
//! TypeScript callbacks did, so the action is data instead).

/// What a click or wheel event on an area does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Hit {
    /// Behave as if this key was pressed (`Enter`, `Esc`, `up`, a letter…).
    Key(String),
    /// Select row `index` of `list`; a double click on the selected row also presses Enter.
    Row { list: &'static str, index: usize },
    /// Scroll `list` by the wheel delta.
    Scroll { list: &'static str },
    /// Wheel moves the menu selection up or down.
    ScrollKeys,
    /// Activate item `index` of the open menu.
    MenuItem(usize),
    /// A view-specific target named by the view, with an index.
    Target { name: &'static str, index: usize },
    /// Swallows the event (a modal's backdrop): nothing happens.
    Absorb,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Button {
    #[default]
    Left,
    Right,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MouseEvent {
    pub x: usize,
    pub y: usize,
    /// Wheel: negative up, positive down; zero for a click.
    pub scroll: i32,
    pub double: bool,
    pub button: Button,
}

#[derive(Clone, Debug)]
struct Area {
    x: usize,
    y: usize,
    width: usize,
    height: usize,
    click: Option<Hit>,
    scroll: Option<Hit>,
}

/// Coordinates are zero-based terminal cells. [`MouseMap::at`] returns a view with an offset
/// that adds to the same list of areas.
#[derive(Debug, Default)]
pub struct MouseMap {
    areas: Vec<Area>,
}

pub struct Origin<'a> {
    map: &'a mut MouseMap,
    x: usize,
    y: usize,
}

impl MouseMap {
    pub fn new() -> MouseMap {
        MouseMap::default()
    }
    pub fn clear(&mut self) {
        self.areas.clear();
    }
    pub fn at(&mut self, x: usize, y: usize) -> Origin<'_> {
        Origin { map: self, x, y }
    }
    pub fn add(&mut self, x: usize, y: usize, width: usize, height: usize, click: Option<Hit>, scroll: Option<Hit>) {
        if width > 0 && height > 0 {
            self.areas.push(Area { x, y, width, height, click, scroll });
        }
    }
    /// The hit for `event`: a right click always means Esc; otherwise the last matching area wins.
    pub fn hit(&self, event: &MouseEvent) -> Option<Hit> {
        if event.button == Button::Right {
            return Some(Hit::Key("Esc".into()));
        }
        self.areas
            .iter()
            .rev()
            .find(|area| {
                event.x >= area.x
                    && event.x < area.x + area.width
                    && event.y >= area.y
                    && event.y < area.y + area.height
                    && if event.scroll != 0 { area.scroll.is_some() } else { area.click.is_some() }
            })
            .and_then(|area| if event.scroll != 0 { area.scroll.clone() } else { area.click.clone() })
    }
}

impl Origin<'_> {
    pub fn at(&mut self, x: usize, y: usize) -> Origin<'_> {
        Origin { x: self.x + x, y: self.y + y, map: self.map }
    }
    pub fn add(&mut self, x: usize, y: usize, width: usize, height: usize, click: Option<Hit>, scroll: Option<Hit>) {
        self.map.add(self.x + x, self.y + y, width, height, click, scroll);
    }
}

/// Something views can register areas on: the map itself or an offset view of it.
pub trait Areas {
    fn add_area(&mut self, x: usize, y: usize, width: usize, height: usize, click: Option<Hit>, scroll: Option<Hit>);
}
impl Areas for MouseMap {
    fn add_area(&mut self, x: usize, y: usize, width: usize, height: usize, click: Option<Hit>, scroll: Option<Hit>) {
        self.add(x, y, width, height, click, scroll);
    }
}
impl Areas for Origin<'_> {
    fn add_area(&mut self, x: usize, y: usize, width: usize, height: usize, click: Option<Hit>, scroll: Option<Hit>) {
        self.add(x, y, width, height, click, scroll);
    }
}

/// Areas registered through `inner`, moved by `(x, y)`: `mouse?.at(x, y)` for any [`Areas`].
pub struct Shifted<'a, 'b> {
    pub inner: &'a mut (dyn Areas + 'b),
    pub x: usize,
    pub y: usize,
}
impl Areas for Shifted<'_, '_> {
    fn add_area(&mut self, x: usize, y: usize, width: usize, height: usize, click: Option<Hit>, scroll: Option<Hit>) {
        self.inner.add_area(self.x + x, self.y + y, width, height, click, scroll);
    }
}
/// `mouse.at(x, y)` for an optional [`Areas`].
pub fn shift<'a, 'b>(mouse: Option<&'a mut (dyn Areas + 'b)>, x: usize, y: usize) -> Option<Shifted<'a, 'b>> {
    mouse.map(|inner| Shifted { inner, x, y })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn nested_areas_use_screen_cells_and_the_last_match_wins() {
        let mut map = MouseMap::new();
        map.add(0, 0, 10, 10, Some(Hit::Key("a".into())), Some(Hit::ScrollKeys));
        map.at(2, 3).at(1, 1).add(0, 0, 2, 1, Some(Hit::Key("b".into())), None);
        assert_eq!(map.hit(&MouseEvent { x: 3, y: 4, ..MouseEvent::default() }), Some(Hit::Key("b".into())));
        assert_eq!(map.hit(&MouseEvent { x: 5, y: 4, ..MouseEvent::default() }), Some(Hit::Key("a".into())));
        assert_eq!(map.hit(&MouseEvent { x: 3, y: 4, scroll: 1, ..MouseEvent::default() }), Some(Hit::ScrollKeys));
        assert_eq!(map.hit(&MouseEvent { x: 50, y: 50, button: Button::Right, ..MouseEvent::default() }), Some(Hit::Key("Esc".into())));
        assert_eq!(map.hit(&MouseEvent { x: 50, y: 50, ..MouseEvent::default() }), None);
    }
}
